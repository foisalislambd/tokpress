//! Design layer 2: conversation pruning and repeated-read deduplication.
//!
//! Both steps are deliberately opt-in because they discard conversation
//! content. They only ever replace a *whole string* tool-result body (or, for
//! native Gemini, a string value inside `functionResponse.response`); message
//! structure (`role`, `tool_call_id`, `tool_use_id`, `is_error`,
//! `cache_control`, images, documents, ...) is never changed. Results with too
//! much diagnostic content are left completely intact, and every pruned result
//! keeps all of its error, panic, failure and `file:line` lines in the stub.
//!
//! OpenAI chat/responses and Anthropic messages pair tool results with call
//! IDs. Native Gemini has no such IDs, so a `functionResponse` is only linked
//! to a file when its tool name maps to exactly one read path in the whole
//! conversation; an ambiguous name is never deduplicated.
//!
//! Pruning rewrites old messages, which can break a provider prompt cache for
//! the affected prefix. That is why it is off by default; cache-friendly
//! ordering is layer 3.

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::compress;
use crate::tokens;

/// Configuration for layer-2 conversation processing.
///
/// Defaults are safe: nothing is pruned or deduplicated unless explicitly
/// enabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PruneConfig {
    /// Replace old, large tool results with short stubs (default: `false`).
    pub enabled: bool,
    /// Replace repeated identical file reads with a reference to the first
    /// read (default: `false`).
    pub dedup_reads: bool,
    /// How many of the most recent tool results are always kept verbatim.
    pub keep_recent_results: usize,
    /// Minimum byte size of a tool result before pruning is considered.
    pub min_prune_bytes: usize,
    /// Minimum byte size before a repeated file read is deduplicated.
    pub min_dedup_bytes: usize,
    /// If a result has more diagnostic lines than this, it is not pruned at
    /// all. Keeping all diagnostics is more important than saving tokens.
    pub max_kept_lines: usize,
    /// ASCII characters per estimated token used by the never-grow check.
    pub chars_per_token: usize,
}

impl Default for PruneConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            dedup_reads: false,
            keep_recent_results: 2,
            min_prune_bytes: 2048,
            min_dedup_bytes: 256,
            max_kept_lines: 32,
            chars_per_token: tokens::DEFAULT_CHARS_PER_TOKEN,
        }
    }
}

// ---------------------------------------------------------------------------
// OpenAI Chat Completions
// ---------------------------------------------------------------------------

/// Deduplicate repeated file reads in OpenAI chat messages.
///
/// `protected` is the layer-3 cache boundary: reads before it are recorded but
/// never rewritten.
pub(crate) fn dedup_chat(root: &mut Value, config: &PruneConfig, protected: usize) -> usize {
    if !config.dedup_reads {
        return 0;
    }
    let Some(messages) = root.get_mut("messages").and_then(Value::as_array_mut) else {
        return 0;
    };
    let call_paths = chat_call_paths(messages);
    if call_paths.is_empty() {
        return 0;
    }

    let mut seen: HashMap<String, Vec<(usize, String)>> = HashMap::new();
    let mut count = 0;
    for (index, message) in messages.iter_mut().enumerate() {
        let Some(object) = message.as_object_mut() else {
            continue;
        };
        let role = object.get("role").and_then(Value::as_str).unwrap_or("");
        if role != "tool" && role != "function" {
            continue;
        }
        let Some(path) = object
            .get("tool_call_id")
            .and_then(Value::as_str)
            .and_then(|id| call_paths.get(id))
            .cloned()
        else {
            continue;
        };
        let Some(content) = object.get_mut("content") else {
            continue;
        };
        let Some(text) = content.as_str() else {
            continue;
        };
        if !worth_deduplicating(text, config) {
            continue;
        }
        let previous = seen
            .get(&path)
            .and_then(|reads| reads.iter().find(|(_, earlier)| earlier == text))
            .map(|(index, _)| *index);
        if let Some(previous) = previous {
            if index < protected {
                continue;
            }
            let stub = dedup_stub(previous);
            if smaller_than(&stub, text, config.chars_per_token) {
                *content = Value::String(stub);
                count += 1;
            }
        } else {
            seen.entry(path)
                .or_default()
                .push((index + 1, text.to_string()));
        }
    }
    count
}

/// Prune old, large tool results in OpenAI chat messages.
pub(crate) fn prune_chat(root: &mut Value, config: &PruneConfig, protected: usize) -> usize {
    if !config.enabled {
        return 0;
    }
    let Some(messages) = root.get_mut("messages").and_then(Value::as_array_mut) else {
        return 0;
    };
    let indices: Vec<usize> = messages
        .iter()
        .enumerate()
        .filter(|(index, message)| {
            if *index < protected {
                return false;
            }
            let role = message.get("role").and_then(Value::as_str).unwrap_or("");
            role == "tool" || role == "function"
        })
        .map(|(index, _)| index)
        .collect();
    let eligible = old_result_count(&indices, config);
    let mut count = 0;
    for index in indices.into_iter().take(eligible) {
        let Some(content) = messages
            .get_mut(index)
            .and_then(|message| message.get_mut("content"))
        else {
            continue;
        };
        if prune_string_content(content, config) {
            count += 1;
        }
    }
    count
}

fn chat_call_paths(messages: &[Value]) -> HashMap<String, String> {
    let mut paths = HashMap::new();
    for message in messages {
        let Some(calls) = message.get("tool_calls").and_then(Value::as_array) else {
            continue;
        };
        for call in calls {
            let Some(id) = call.get("id").and_then(Value::as_str) else {
                continue;
            };
            let Some(function) = call.get("function") else {
                continue;
            };
            let name = function
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let Some(arguments) = function.get("arguments") else {
                continue;
            };
            if let Some(path) = file_path(arguments) {
                if looks_like_read_tool(name) {
                    paths.insert(id.to_string(), path);
                }
            }
        }
    }
    paths
}

// ---------------------------------------------------------------------------
// OpenAI Responses
// ---------------------------------------------------------------------------

const RESPONSES_OUTPUT_TYPES: [&str; 5] = [
    "function_call_output",
    "custom_tool_call_output",
    "local_shell_call_output",
    "computer_call_output",
    "mcp_call_output",
];

/// Deduplicate repeated file reads in OpenAI Responses input items.
pub(crate) fn dedup_responses(root: &mut Value, config: &PruneConfig, protected: usize) -> usize {
    if !config.dedup_reads {
        return 0;
    }
    let Some(input) = root.get_mut("input").and_then(Value::as_array_mut) else {
        return 0;
    };
    let call_paths = responses_call_paths(input);
    if call_paths.is_empty() {
        return 0;
    }

    let mut seen: HashMap<String, Vec<(usize, String)>> = HashMap::new();
    let mut count = 0;
    for (index, item) in input.iter_mut().enumerate() {
        let Some(object) = item.as_object_mut() else {
            continue;
        };
        let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
        if !RESPONSES_OUTPUT_TYPES.contains(&kind) {
            continue;
        }
        let Some(path) = object
            .get("call_id")
            .and_then(Value::as_str)
            .and_then(|id| call_paths.get(id))
            .cloned()
        else {
            continue;
        };
        let Some(output) = object.get_mut("output") else {
            continue;
        };
        let Some(text) = output.as_str() else {
            continue;
        };
        if !worth_deduplicating(text, config) {
            continue;
        }
        let previous = seen
            .get(&path)
            .and_then(|reads| reads.iter().find(|(_, earlier)| earlier == text))
            .map(|(index, _)| *index);
        if let Some(previous) = previous {
            if index < protected {
                continue;
            }
            let stub = dedup_stub(previous);
            if smaller_than(&stub, text, config.chars_per_token) {
                *output = Value::String(stub);
                count += 1;
            }
        } else {
            seen.entry(path)
                .or_default()
                .push((index + 1, text.to_string()));
        }
    }
    count
}

/// Prune old, large tool outputs in OpenAI Responses input items.
pub(crate) fn prune_responses(root: &mut Value, config: &PruneConfig, protected: usize) -> usize {
    if !config.enabled {
        return 0;
    }
    let Some(input) = root.get_mut("input").and_then(Value::as_array_mut) else {
        return 0;
    };
    let indices: Vec<usize> = input
        .iter()
        .enumerate()
        .filter(|(index, item)| {
            if *index < protected {
                return false;
            }
            item.get("type")
                .and_then(Value::as_str)
                .map(|kind| RESPONSES_OUTPUT_TYPES.contains(&kind))
                .unwrap_or(false)
        })
        .map(|(index, _)| index)
        .collect();
    let eligible = old_result_count(&indices, config);
    let mut count = 0;
    for index in indices.into_iter().take(eligible) {
        let Some(output) = input.get_mut(index).and_then(|item| item.get_mut("output")) else {
            continue;
        };
        if prune_string_content(output, config) {
            count += 1;
        }
    }
    count
}

fn responses_call_paths(input: &[Value]) -> HashMap<String, String> {
    let mut paths = HashMap::new();
    for item in input {
        if item.get("type").and_then(Value::as_str) != Some("function_call") {
            continue;
        }
        let Some(id) = item
            .get("call_id")
            .or_else(|| item.get("id"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        let name = item.get("name").and_then(Value::as_str).unwrap_or_default();
        let Some(arguments) = item.get("arguments") else {
            continue;
        };
        if let Some(path) = file_path(arguments) {
            if looks_like_read_tool(name) {
                paths.insert(id.to_string(), path);
            }
        }
    }
    paths
}

// ---------------------------------------------------------------------------
// Anthropic Messages
// ---------------------------------------------------------------------------

/// Deduplicate repeated file reads in Anthropic `tool_result` blocks.
pub(crate) fn dedup_anthropic(root: &mut Value, config: &PruneConfig, protected: usize) -> usize {
    if !config.dedup_reads {
        return 0;
    }
    let Some(messages) = root.get_mut("messages").and_then(Value::as_array_mut) else {
        return 0;
    };
    let call_paths = anthropic_call_paths(messages);
    if call_paths.is_empty() {
        return 0;
    }

    let mut seen: HashMap<String, Vec<(usize, String)>> = HashMap::new();
    let mut count = 0;
    for (message_index, message) in messages.iter_mut().enumerate() {
        let Some(blocks) = message.get_mut("content").and_then(Value::as_array_mut) else {
            continue;
        };
        for block in blocks {
            let Some(object) = block.as_object_mut() else {
                continue;
            };
            if object.get("type").and_then(Value::as_str) != Some("tool_result") {
                continue;
            }
            if object.get("is_error").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let Some(path) = object
                .get("tool_use_id")
                .and_then(Value::as_str)
                .and_then(|id| call_paths.get(id))
                .cloned()
            else {
                continue;
            };
            let Some(content) = object.get_mut("content") else {
                continue;
            };
            let Some(text) = content.as_str() else {
                continue;
            };
            if !worth_deduplicating(text, config) {
                continue;
            }
            let previous = seen
                .get(&path)
                .and_then(|reads| reads.iter().find(|(_, earlier)| earlier == text))
                .map(|(index, _)| *index);
            if let Some(previous) = previous {
                if message_index < protected {
                    continue;
                }
                let stub = dedup_stub(previous);
                if smaller_than(&stub, text, config.chars_per_token) {
                    *content = Value::String(stub);
                    count += 1;
                }
            } else {
                seen.entry(path)
                    .or_default()
                    .push((message_index + 1, text.to_string()));
            }
        }
    }
    count
}

/// Prune old, large `tool_result` bodies in Anthropic messages.
pub(crate) fn prune_anthropic(root: &mut Value, config: &PruneConfig, protected: usize) -> usize {
    if !config.enabled {
        return 0;
    }
    let Some(messages) = root.get_mut("messages").and_then(Value::as_array_mut) else {
        return 0;
    };
    let mut positions = Vec::new();
    for (message_index, message) in messages.iter().enumerate() {
        if message_index < protected {
            continue;
        }
        let Some(blocks) = message.get("content").and_then(Value::as_array) else {
            continue;
        };
        for (block_index, block) in blocks.iter().enumerate() {
            if block.get("type").and_then(Value::as_str) == Some("tool_result") {
                positions.push((message_index, block_index));
            }
        }
    }
    let eligible = old_result_count(&positions, config);
    let mut count = 0;
    for (message_index, block_index) in positions.into_iter().take(eligible) {
        let Some(content) = messages
            .get_mut(message_index)
            .and_then(|message| message.get_mut("content"))
            .and_then(Value::as_array_mut)
            .and_then(|blocks| blocks.get_mut(block_index))
            .and_then(|block| block.get_mut("content"))
        else {
            continue;
        };
        if prune_string_content(content, config) {
            count += 1;
        }
    }
    count
}

fn anthropic_call_paths(messages: &[Value]) -> HashMap<String, String> {
    let mut paths = HashMap::new();
    for message in messages {
        let Some(blocks) = message.get("content").and_then(Value::as_array) else {
            continue;
        };
        for block in blocks {
            if block.get("type").and_then(Value::as_str) != Some("tool_use") {
                continue;
            }
            let Some(id) = block.get("id").and_then(Value::as_str) else {
                continue;
            };
            let name = block
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let Some(input) = block.get("input") else {
                continue;
            };
            if let Some(path) = file_path(input) {
                if looks_like_read_tool(name) {
                    paths.insert(id.to_string(), path);
                }
            }
        }
    }
    paths
}

// ---------------------------------------------------------------------------
// Native Gemini
// ---------------------------------------------------------------------------

/// Deduplicate repeated file reads in native Gemini `contents`.
///
/// Gemini `functionResponse` parts have no call ID. A response is therefore
/// only linked to a file when its tool name maps to exactly one read path in
/// the conversation; if the same name reads more than one path, that name is
/// skipped instead of guessing. `protected` is the layer-3 cache boundary.
pub(crate) fn dedup_gemini(root: &mut Value, config: &PruneConfig, protected: usize) -> usize {
    if !config.dedup_reads {
        return 0;
    }
    let Some(contents) = root.get_mut("contents").and_then(Value::as_array_mut) else {
        return 0;
    };
    let call_paths = gemini_call_paths(contents);
    if call_paths.is_empty() {
        return 0;
    }

    let mut seen: HashMap<String, Vec<(usize, String)>> = HashMap::new();
    let mut count = 0;
    for (content_index, content) in contents.iter_mut().enumerate() {
        let Some(parts) = content.get_mut("parts").and_then(Value::as_array_mut) else {
            continue;
        };
        for part in parts {
            let Some(function_response) = part.get_mut("functionResponse") else {
                continue;
            };
            if gemini_tool_response_is_error(function_response) {
                continue;
            }
            let Some(name) = function_response
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_ascii_lowercase)
            else {
                continue;
            };
            let Some(path) = call_paths
                .get(&name)
                .and_then(|entry| entry.as_deref())
                .map(str::to_string)
            else {
                continue;
            };
            let Some(response) = function_response.get_mut("response") else {
                continue;
            };
            count +=
                dedup_gemini_strings(response, &path, content_index, &mut seen, config, protected);
        }
    }
    count
}

/// Prune old, large string values in native Gemini `functionResponse.response`.
///
/// Only strings are replaced; object keys, numeric flags such as `exitCode`,
/// array structure, `name` and every other request field stay in place.
pub(crate) fn prune_gemini(root: &mut Value, config: &PruneConfig, protected: usize) -> usize {
    if !config.enabled {
        return 0;
    }
    let Some(contents) = root.get_mut("contents").and_then(Value::as_array_mut) else {
        return 0;
    };
    let mut positions = Vec::new();
    for (content_index, content) in contents.iter().enumerate() {
        if content_index < protected {
            continue;
        }
        let Some(parts) = content.get("parts").and_then(Value::as_array) else {
            continue;
        };
        for (part_index, part) in parts.iter().enumerate() {
            if part.get("functionResponse").is_some() {
                positions.push((content_index, part_index));
            }
        }
    }
    let eligible = old_result_count(&positions, config);
    let mut count = 0;
    for (content_index, part_index) in positions.into_iter().take(eligible) {
        let Some(function_response) = contents
            .get_mut(content_index)
            .and_then(|content| content.get_mut("parts"))
            .and_then(Value::as_array_mut)
            .and_then(|parts| parts.get_mut(part_index))
            .and_then(|part| part.get_mut("functionResponse"))
        else {
            continue;
        };
        if gemini_tool_response_is_error(function_response) {
            continue;
        }
        let Some(response) = function_response.get_mut("response") else {
            continue;
        };
        count += prune_gemini_strings(response, config);
    }
    count
}

/// Map Gemini read-tool names to the single file path they read.
///
/// The value is `None` when a name is used for two different paths, so an
/// ambiguous name can never produce a false "already read above" stub.
fn gemini_call_paths(contents: &[Value]) -> HashMap<String, Option<String>> {
    let mut paths: HashMap<String, Option<String>> = HashMap::new();
    for content in contents {
        let Some(parts) = content.get("parts").and_then(Value::as_array) else {
            continue;
        };
        for part in parts {
            let Some(call) = part.get("functionCall") else {
                continue;
            };
            let Some(name) = call.get("name").and_then(Value::as_str) else {
                continue;
            };
            if !looks_like_read_tool(name) {
                continue;
            }
            let Some(path) = call.get("args").and_then(file_path) else {
                continue;
            };
            let name = name.to_ascii_lowercase();
            match paths.get_mut(&name) {
                None => {
                    paths.insert(name, Some(path));
                }
                Some(existing) => {
                    if existing.as_deref() != Some(path.as_str()) {
                        *existing = None;
                    }
                }
            }
        }
    }
    paths
}

/// Gemini clients signal a failed function call with an `error` field either
/// on the response object or inside its `response` struct. Those results are
/// never deduplicated or pruned: failure info must stay verbatim.
fn gemini_tool_response_is_error(function_response: &Value) -> bool {
    const ERROR_KEYS: [&str; 3] = ["error", "isError", "is_error"];
    if ERROR_KEYS
        .iter()
        .any(|key| function_response.get(*key).is_some())
    {
        return true;
    }
    matches!(
        function_response.get("response"),
        Some(Value::Object(object))
            if object.keys().any(|key| ERROR_KEYS.iter().any(|name| key.eq_ignore_ascii_case(name)))
    )
}

fn prune_gemini_strings(value: &mut Value, config: &PruneConfig) -> usize {
    match value {
        Value::String(text) => match prune_stub(text, config) {
            Some(stub) => {
                *text = stub;
                1
            }
            None => 0,
        },
        Value::Array(items) => items
            .iter_mut()
            .map(|item| prune_gemini_strings(item, config))
            .sum(),
        Value::Object(object) => object
            .values_mut()
            .map(|item| prune_gemini_strings(item, config))
            .sum(),
        _ => 0,
    }
}

fn dedup_gemini_strings(
    value: &mut Value,
    path: &str,
    content_index: usize,
    seen: &mut HashMap<String, Vec<(usize, String)>>,
    config: &PruneConfig,
    protected: usize,
) -> usize {
    match value {
        Value::String(text) => {
            if !worth_deduplicating(text, config) {
                return 0;
            }
            let previous = seen
                .get(path)
                .and_then(|reads| reads.iter().find(|(_, earlier)| earlier == text))
                .map(|(index, _)| *index);
            if let Some(previous) = previous {
                if content_index < protected {
                    return 0;
                }
                let stub = dedup_stub(previous);
                if smaller_than(&stub, text, config.chars_per_token) {
                    *text = stub;
                    return 1;
                }
                0
            } else {
                seen.entry(path.to_string())
                    .or_default()
                    .push((content_index + 1, text.clone()));
                0
            }
        }
        Value::Array(items) => items
            .iter_mut()
            .map(|item| dedup_gemini_strings(item, path, content_index, seen, config, protected))
            .sum(),
        Value::Object(object) => object
            .values_mut()
            .map(|item| dedup_gemini_strings(item, path, content_index, seen, config, protected))
            .sum(),
        _ => 0,
    }
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

/// Number of old results eligible for pruning: everything except the most
/// recent `keep_recent_results` results.
fn old_result_count<T>(results: &[T], config: &PruneConfig) -> usize {
    results
        .len()
        .saturating_sub(config.keep_recent_results.min(results.len()))
}

fn prune_string_content(content: &mut Value, config: &PruneConfig) -> bool {
    let Value::String(text) = content else {
        return false;
    };
    let Some(stub) = prune_stub(text, config) else {
        return false;
    };
    *content = Value::String(stub);
    true
}

/// Lines that must survive a prune.
///
/// Besides lines the layer-1 heuristics already protect, this keeps the line
/// after a panic header: Rust writes the actual panic message on the next line,
/// and that message often contains no error keyword of its own.
fn diagnostic_lines(text: &str) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let mut keep = vec![false; lines.len()];
    for (index, line) in lines.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if compress::must_keep_line(line) {
            keep[index] = true;
        }
        if line.contains("panicked at") && index + 1 < lines.len() {
            keep[index + 1] = true;
        }
    }
    lines
        .into_iter()
        .zip(keep)
        .filter_map(|(line, keep)| keep.then_some(line))
        .collect()
}

/// Build a prune stub, or `None` if the result must stay intact.
fn prune_stub(text: &str, config: &PruneConfig) -> Option<String> {
    if text.len() < config.min_prune_bytes || text.starts_with("[tokpress:") {
        return None;
    }
    let line_count = text.lines().count();
    if line_count < 2 {
        return None;
    }

    // Every diagnostic line is kept. If there are more than the configured
    // maximum, pruning would risk dropping a failure detail, so we keep the
    // whole result instead.
    let diagnostics = diagnostic_lines(text);
    if diagnostics.len() > config.max_kept_lines {
        return None;
    }

    let kind = compress::detect(text).as_str();
    let mut stub = if diagnostics.is_empty() {
        format!("[tokpress: {line_count}-line {kind} output pruned; no diagnostics detected]")
    } else {
        format!(
            "[tokpress: {line_count}-line {kind} output pruned; {} diagnostic line(s) kept below]",
            diagnostics.len()
        )
    };
    for line in diagnostics {
        stub.push('\n');
        stub.push_str(line);
    }

    if smaller_than(&stub, text, config.chars_per_token) {
        Some(stub)
    } else {
        None
    }
}

fn worth_deduplicating(text: &str, config: &PruneConfig) -> bool {
    text.len() >= config.min_dedup_bytes && !text.starts_with("[tokpress:")
}

fn dedup_stub(previous_message: usize) -> String {
    format!(
        "[tokpress: already read above at message {previous_message}; identical file content omitted]"
    )
}

/// Only rewrite when the replacement is smaller in both estimated tokens and
/// bytes, matching the layer-1 never-grow guarantee.
fn smaller_than(candidate: &str, original: &str, chars_per_token: usize) -> bool {
    candidate.len() < original.len()
        && tokens::estimate_with(candidate, chars_per_token)
            < tokens::estimate_with(original, chars_per_token)
}

/// Extract a file path from a tool's JSON arguments or Anthropic `input`.
///
/// Only explicit file-path keys are considered. Shell commands and file
/// contents are ignored, so an arbitrary `command` field can never make a
/// non-read tool look like a file read.
fn file_path(value: &Value) -> Option<String> {
    match value {
        Value::String(raw) => {
            let parsed: Value = serde_json::from_str(raw).ok()?;
            file_path_from_object(parsed.as_object()?)
        }
        Value::Object(object) => file_path_from_object(object),
        _ => None,
    }
}

fn file_path_from_object(object: &Map<String, Value>) -> Option<String> {
    const KEYS: [&str; 6] = [
        "file_path",
        "filepath",
        "filename",
        "path",
        "file",
        "target_file",
    ];
    for key in KEYS {
        if let Some(Value::String(path)) = object.get(key) {
            let path = normalize_path(path);
            if !path.is_empty() {
                return Some(path);
            }
        }
    }
    None
}

fn normalize_path(path: &str) -> String {
    let path = path.trim().replace('\\', "/");
    let path = path.strip_prefix("./").unwrap_or(&path);
    path.trim_end_matches('/').to_string()
}

/// Conservative read-tool detection: a mutating or searching tool must never
/// be deduplicated as if its output were a file content read.
fn looks_like_read_tool(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    if name.is_empty() {
        return false;
    }
    const MUTATING: [&str; 14] = [
        "write", "edit", "create", "append", "patch", "replace", "delete", "remove", "move",
        "copy", "rename", "glob", "list", "search",
    ];
    if MUTATING.iter().any(|word| name.contains(word)) {
        return false;
    }
    const READING: [&str; 8] = [
        "read",
        "view",
        "cat",
        "open",
        "get_file",
        "file_contents",
        "contents",
        "show",
    ];
    READING.iter().any(|word| name.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CARGO: &str = include_str!("../../tests/fixtures/cargo_test_output.txt");
    const READ: &str = include_str!("../../tests/fixtures/repeated_file_read.txt");

    fn enabled() -> PruneConfig {
        PruneConfig {
            enabled: true,
            dedup_reads: true,
            keep_recent_results: 1,
            min_prune_bytes: 256,
            min_dedup_bytes: 64,
            max_kept_lines: 32,
            ..PruneConfig::default()
        }
    }

    fn read_call(id: &str, path: &str) -> Value {
        json!({
            "role": "assistant",
            "content": null,
            "tool_calls": [{
                "id": id,
                "type": "function",
                "function": {
                    "name": "read_file",
                    "arguments": format!("{{\"file_path\":\"{path}\"}}")
                }
            }]
        })
    }

    #[test]
    fn prunes_only_old_large_results_and_keeps_diagnostics() {
        let mut root = json!({
            "messages": [
                {"role": "user", "content": "run the tests twice"},
                {"role": "tool", "tool_call_id": "old", "content": CARGO},
                {"role": "assistant", "content": "the first run failed"},
                {"role": "tool", "tool_call_id": "new", "content": CARGO}
            ]
        });
        let pruned = prune_chat(&mut root, &enabled(), 0);
        assert_eq!(pruned, 1);

        let old = root["messages"][1]["content"].as_str().unwrap();
        assert!(old.starts_with("[tokpress:"));
        assert!(old.contains("output pruned"));
        assert!(old.contains("diagnostic line(s) kept below"));
        assert!(old.contains("error[E0425]"));
        assert!(old.contains("test result: FAILED"));
        assert!(old.contains("src/lib.rs:5:9"));
        assert!(old.contains("attempt to divide by zero"));
        assert!(!old.contains("Compiling proc-macro2"));
        assert_eq!(root["messages"][1]["tool_call_id"], "old");

        // The most recent result is untouched.
        assert_eq!(root["messages"][3]["content"], CARGO);
        assert_eq!(root["messages"][0]["content"], "run the tests twice");
        assert_eq!(root["messages"][2]["content"], "the first run failed");
    }

    #[test]
    fn keeps_results_when_diagnostics_would_be_lost_or_it_would_grow() {
        // More diagnostic lines than the configured maximum: keep everything.
        let many_errors = (0..40)
            .map(|index| format!("error: failure number {index}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut root = json!({
            "messages": [
                {"role": "tool", "content": many_errors},
                {"role": "tool", "content": "recent"}
            ]
        });
        let config = PruneConfig {
            keep_recent_results: 1,
            ..enabled()
        };
        assert_eq!(prune_chat(&mut root, &config, 0), 0);
        assert!(root["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("failure number 39"));

        // A tiny result is left alone even when it is old.
        let mut tiny = json!({
            "messages": [
                {"role": "tool", "content": "ok\n"},
                {"role": "tool", "content": "newer"}
            ]
        });
        assert_eq!(prune_chat(&mut tiny, &enabled(), 0), 0);
        assert_eq!(tiny["messages"][0]["content"], "ok\n");
    }

    #[test]
    fn disabled_pruning_changes_nothing() {
        let mut root = json!({
            "messages": [
                {"role": "tool", "content": CARGO},
                {"role": "tool", "content": CARGO}
            ]
        });
        let before = root.clone();
        assert_eq!(prune_chat(&mut root, &PruneConfig::default(), 0), 0);
        assert_eq!(root, before);
    }

    #[test]
    fn deduplicates_identical_file_reads_and_points_at_first_message() {
        let mut root = json!({
            "messages": [
                {"role": "user", "content": "inspect the file"},
                read_call("call_1", "./src/lib.rs"),
                {"role": "tool", "tool_call_id": "call_1", "content": READ},
                {"role": "assistant", "content": "read it again"},
                read_call("call_2", "src/lib.rs"),
                {"role": "tool", "tool_call_id": "call_2", "content": READ}
            ]
        });
        let deduped = dedup_chat(&mut root, &enabled(), 0);
        assert_eq!(deduped, 1);
        assert_eq!(root["messages"][2]["content"], READ);
        assert_eq!(root["messages"][2]["tool_call_id"], "call_1");
        let second = root["messages"][5]["content"].as_str().unwrap();
        assert!(second.contains("already read above at message 3"));
        assert!(second.contains("identical file content omitted"));
        assert_eq!(root["messages"][5]["tool_call_id"], "call_2");
        assert_eq!(root["messages"][1]["tool_calls"][0]["id"], "call_1");
    }

    #[test]
    fn deduplicates_non_adjacent_reads_and_keeps_changed_content() {
        let mut root = json!({
            "messages": [
                read_call("call_1", "/repo/src/lib.rs"),
                {"role": "tool", "tool_call_id": "call_1", "content": READ},
                read_call("call_2", "/repo/src/lib.rs"),
                {"role": "tool", "tool_call_id": "call_2", "content": "changed contents\n"},
                read_call("call_3", "/repo/src/lib.rs"),
                {"role": "tool", "tool_call_id": "call_3", "content": READ}
            ]
        });
        assert_eq!(dedup_chat(&mut root, &enabled(), 0), 1);
        assert_eq!(root["messages"][3]["content"], "changed contents\n");
        assert!(root["messages"][5]["content"]
            .as_str()
            .unwrap()
            .contains("already read above at message 2"));
    }

    #[test]
    fn deduplicates_only_read_tools_and_only_identical_content() {
        let mut root = json!({
            "messages": [
                {"role": "assistant", "content": null, "tool_calls": [{
                    "id": "write_1", "type": "function",
                    "function": {"name": "write_file", "arguments": "{\"file_path\":\"src/lib.rs\"}"}
                }]},
                {"role": "tool", "tool_call_id": "write_1", "content": READ},
                {"role": "assistant", "content": null, "tool_calls": [{
                    "id": "write_2", "type": "function",
                    "function": {"name": "write_file", "arguments": "{\"file_path\":\"src/lib.rs\"}"}
                }]},
                {"role": "tool", "tool_call_id": "write_2", "content": READ}
            ]
        });
        assert_eq!(dedup_chat(&mut root, &enabled(), 0), 0);
        assert_eq!(root["messages"][3]["content"], READ);

        let mut shell = json!({
            "messages": [
                {"role": "assistant", "content": null, "tool_calls": [{
                    "id": "s1", "type": "function",
                    "function": {"name": "shell", "arguments": "{\"command\":\"cat src/lib.rs\"}"}
                }]},
                {"role": "tool", "tool_call_id": "s1", "content": READ},
                {"role": "assistant", "content": null, "tool_calls": [{
                    "id": "s2", "type": "function",
                    "function": {"name": "shell", "arguments": "{\"command\":\"cat src/lib.rs\"}"}
                }]},
                {"role": "tool", "tool_call_id": "s2", "content": READ}
            ]
        });
        assert_eq!(dedup_chat(&mut shell, &enabled(), 0), 0);
    }

    #[test]
    fn dedup_is_disabled_by_default_and_ignores_error_results() {
        let mut root = json!({
            "messages": [
                read_call("call_1", "src/lib.rs"),
                {"role": "tool", "tool_call_id": "call_1", "content": READ},
                read_call("call_2", "src/lib.rs"),
                {"role": "tool", "tool_call_id": "call_2", "content": READ}
            ]
        });
        let before = root.clone();
        assert_eq!(dedup_chat(&mut root, &PruneConfig::default(), 0), 0);
        assert_eq!(root, before);
    }

    #[test]
    fn prunes_responses_outputs_and_preserves_call_ids() {
        let mut root = json!({
            "input": [
                {"type": "message", "role": "user", "content": "run tests"},
                {"type": "function_call_output", "call_id": "old", "output": CARGO},
                {"type": "message", "role": "assistant", "content": "retry"},
                {"type": "function_call_output", "call_id": "new", "output": CARGO}
            ]
        });
        assert_eq!(prune_responses(&mut root, &enabled(), 0), 1);
        let old = root["input"][1]["output"].as_str().unwrap();
        assert!(old.contains("error[E0425]"));
        assert!(old.contains("test result: FAILED"));
        assert_eq!(root["input"][1]["call_id"], "old");
        assert_eq!(root["input"][3]["output"], CARGO);
    }

    #[test]
    fn dedup_responses_reads_by_function_call_id() {
        let mut root = json!({
            "input": [
                {"type": "function_call", "call_id": "call_1", "name": "read_file",
                 "arguments": "{\"path\":\"src/main.rs\"}"},
                {"type": "function_call_output", "call_id": "call_1", "output": READ},
                {"type": "function_call", "call_id": "call_2", "name": "read_file",
                 "arguments": "{\"path\":\"./src/main.rs\"}"},
                {"type": "function_call_output", "call_id": "call_2", "output": READ}
            ]
        });
        assert_eq!(dedup_responses(&mut root, &enabled(), 0), 1);
        assert!(root["input"][3]["output"]
            .as_str()
            .unwrap()
            .contains("already read above at message 2"));
        assert_eq!(root["input"][3]["call_id"], "call_2");
    }

    #[test]
    fn prunes_anthropic_tool_results_and_keeps_structure_and_errors() {
        let mut root = json!({
            "system": [{"type": "text", "text": "Be terse.", "cache_control": {"type": "ephemeral"}}],
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "run tests"}]},
                {"role": "assistant", "content": [{
                    "type": "tool_use", "id": "toolu_1", "name": "shell",
                    "input": {"command": "cargo test"}
                }]},
                {"role": "user", "content": [{
                    "type": "tool_result", "tool_use_id": "toolu_1", "is_error": true,
                    "content": CARGO, "cache_control": {"type": "ephemeral"}
                }]},
                {"role": "assistant", "content": [{
                    "type": "tool_use", "id": "toolu_2", "name": "shell",
                    "input": {"command": "cargo test"}
                }]},
                {"role": "user", "content": [{
                    "type": "tool_result", "tool_use_id": "toolu_2",
                    "content": CARGO
                }]}
            ]
        });
        assert_eq!(prune_anthropic(&mut root, &enabled(), 0), 1);
        let result = &root["messages"][2]["content"][0];
        let stub = result["content"].as_str().unwrap();
        assert!(stub.contains("error[E0425]"));
        assert!(stub.contains("test result: FAILED"));
        assert!(stub.contains("src/lib.rs:5:9"));
        assert_eq!(result["type"], "tool_result");
        assert_eq!(result["tool_use_id"], "toolu_1");
        assert_eq!(result["is_error"], true);
        assert_eq!(result["cache_control"]["type"], "ephemeral");
        assert_eq!(root["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(root["messages"][4]["content"][0]["content"], CARGO);
    }

    #[test]
    fn dedup_anthropic_reads_and_preserves_non_text_and_error_blocks() {
        let mut root = json!({
            "messages": [
                {"role": "assistant", "content": [{
                    "type": "tool_use", "id": "read_1", "name": "read_file",
                    "input": {"file_path": "src/lib.rs"}
                }]},
                {"role": "user", "content": [{
                    "type": "tool_result", "tool_use_id": "read_1", "content": READ,
                    "cache_control": {"type": "ephemeral"}
                }]},
                {"role": "assistant", "content": [{
                    "type": "tool_use", "id": "read_2", "name": "read_file",
                    "input": {"file_path": "src/lib.rs"}
                }]},
                {"role": "user", "content": [{
                    "type": "tool_result", "tool_use_id": "read_2",
                    "content": [{"type": "text", "text": READ}]
                }]},
                {"role": "assistant", "content": [{
                    "type": "tool_use", "id": "read_3", "name": "read_file",
                    "input": {"file_path": "src/lib.rs"}
                }]},
                {"role": "user", "content": [{
                    "type": "tool_result", "tool_use_id": "read_3", "content": READ
                }]},
                {"role": "assistant", "content": [{
                    "type": "tool_use", "id": "read_4", "name": "read_file",
                    "input": {"file_path": "src/lib.rs"}
                }]},
                {"role": "user", "content": [{
                    "type": "tool_result", "tool_use_id": "read_4", "is_error": true,
                    "content": READ
                }]}
            ]
        });
        // The first read is a plain string; the second is an array and the
        // fourth is an error, so only the third result is deduplicated.
        assert_eq!(dedup_anthropic(&mut root, &enabled(), 0), 1);
        assert_eq!(root["messages"][1]["content"][0]["content"], READ);
        assert_eq!(
            root["messages"][1]["content"][0]["cache_control"]["type"],
            "ephemeral"
        );
        assert_eq!(
            root["messages"][3]["content"][0]["content"][0]["text"],
            READ
        );
        let third = root["messages"][5]["content"][0]["content"]
            .as_str()
            .unwrap();
        assert!(third.contains("already read above at message 2"));
        assert_eq!(root["messages"][5]["content"][0]["tool_use_id"], "read_3");
        assert_eq!(root["messages"][7]["content"][0]["content"], READ);
        assert_eq!(root["messages"][7]["content"][0]["is_error"], true);
    }

    #[test]
    fn pruned_and_deduplicated_output_is_measured_smaller() {
        let body = json!({
            "messages": [
                read_call("call_1", "src/lib.rs"),
                {"role": "tool", "tool_call_id": "call_1", "content": READ},
                read_call("call_2", "src/lib.rs"),
                {"role": "tool", "tool_call_id": "call_2", "content": READ},
                {"role": "tool", "tool_call_id": "old", "content": CARGO},
                {"role": "tool", "tool_call_id": "new", "content": CARGO}
            ]
        });
        let before = body.to_string();
        let mut root = body.clone();
        let deduped = dedup_chat(&mut root, &enabled(), 0);
        let pruned = prune_chat(&mut root, &enabled(), 0);
        let after = root.to_string();
        assert_eq!(deduped, 1);
        assert!(pruned >= 1);
        assert!(tokens::estimate(&after) < tokens::estimate(&before));
        assert!(after.len() < before.len());
    }

    #[test]
    fn cache_boundary_prevents_pruning_and_dedup_rewrites() {
        let mut root = json!({
            "messages": [
                read_call("call_1", "src/lib.rs"),
                {"role": "tool", "tool_call_id": "call_1", "content": READ},
                read_call("call_2", "src/lib.rs"),
                {"role": "tool", "tool_call_id": "call_2", "content": READ},
                {"role": "tool", "tool_call_id": "old", "content": CARGO},
                {"role": "tool", "tool_call_id": "new", "content": CARGO}
            ]
        });
        let before = root.clone();

        // Everything up to and including message 5 is inside the cached
        // prefix, so no result or read may be rewritten.
        assert_eq!(dedup_chat(&mut root, &enabled(), 6), 0);
        assert_eq!(prune_chat(&mut root, &enabled(), 6), 0);
        assert_eq!(root, before);
    }

    #[test]
    fn cache_boundary_still_lets_later_reads_reference_protected_ones() {
        let mut root = json!({
            "messages": [
                read_call("call_1", "src/lib.rs"),
                {"role": "tool", "tool_call_id": "call_1", "content": READ},
                {"role": "assistant", "content": "again"},
                read_call("call_2", "src/lib.rs"),
                {"role": "tool", "tool_call_id": "call_2", "content": READ}
            ]
        });
        // The first read (message 2) is protected; the second (message 5) is
        // not, so it may point back at the protected original.
        assert_eq!(dedup_chat(&mut root, &enabled(), 2), 1);
        assert_eq!(root["messages"][1]["content"], READ);
        assert!(root["messages"][4]["content"]
            .as_str()
            .unwrap()
            .contains("already read above at message 2"));
    }

    #[test]
    fn cache_boundary_applies_to_responses_and_anthropic_shapes() {
        let mut responses = json!({
            "input": [
                {"type": "function_call_output", "call_id": "old", "output": CARGO},
                {"type": "function_call_output", "call_id": "new", "output": CARGO}
            ]
        });
        let before = responses.clone();
        assert_eq!(prune_responses(&mut responses, &enabled(), 2), 0);
        assert_eq!(responses, before);

        let mut anthropic = json!({
            "messages": [
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "old", "content": CARGO}
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "new", "content": CARGO}
                ]}
            ]
        });
        let before = anthropic.clone();
        assert_eq!(prune_anthropic(&mut anthropic, &enabled(), 2), 0);
        assert_eq!(anthropic, before);
    }

    fn gemini_call(name: &str, path: &str) -> Value {
        json!({
            "role": "model",
            "parts": [{"functionCall": {"name": name, "args": {"file_path": path}}}]
        })
    }

    fn gemini_result(name: &str, response: Value) -> Value {
        json!({
            "role": "user",
            "parts": [{"functionResponse": {"name": name, "response": response}}]
        })
    }

    #[test]
    fn prunes_old_gemini_function_responses_and_keeps_diagnostics() {
        let mut root = json!({
            "contents": [
                {"role": "user", "parts": [{"text": "Run the tests."}]},
                gemini_call("shell", "unused"),
                gemini_result("shell", json!({"result": CARGO, "exitCode": 101})),
                gemini_call("shell", "unused"),
                gemini_result("shell", json!({"result": CARGO, "exitCode": 101}))
            ]
        });
        assert_eq!(prune_gemini(&mut root, &enabled(), 0), 1);

        let old = root["contents"][2]["parts"][0]["functionResponse"]["response"]["result"]
            .as_str()
            .expect("pruned result");
        assert!(old.starts_with("[tokpress:"));
        assert!(old.contains("output pruned"));
        assert!(old.contains("diagnostic line(s) kept below"));
        assert!(old.contains("error[E0425]"));
        assert!(old.contains("test tests::test_div_zero ... FAILED"));
        assert!(old.contains("test result: FAILED"));
        assert!(old.contains("src/lib.rs:5:9"));
        assert!(old.contains("attempt to divide by zero"));
        assert!(!old.contains("Compiling proc-macro2"));
        assert_eq!(
            root["contents"][2]["parts"][0]["functionResponse"]["name"],
            "shell"
        );
        assert_eq!(
            root["contents"][2]["parts"][0]["functionResponse"]["response"]["exitCode"],
            101
        );
        // The most recent result and unrelated text stay byte-identical.
        assert_eq!(
            root["contents"][4]["parts"][0]["functionResponse"]["response"]["result"],
            CARGO
        );
        assert_eq!(root["contents"][0]["parts"][0]["text"], "Run the tests.");
    }

    #[test]
    fn gemini_pruning_is_opt_in_and_never_drops_failure_details() {
        let mut root = json!({
            "contents": [
                gemini_result("shell", json!({"result": CARGO})),
                gemini_result("shell", json!({"result": "recent"}))
            ]
        });
        let before = root.clone();
        assert_eq!(prune_gemini(&mut root, &PruneConfig::default(), 0), 0);
        assert_eq!(root, before);

        // An explicit error response stays completely verbatim.
        let mut failed = json!({
            "contents": [
                gemini_result("shell", json!({"error": "boom", "result": CARGO})),
                gemini_result("shell", json!({"result": "recent"}))
            ]
        });
        assert_eq!(prune_gemini(&mut failed, &enabled(), 0), 0);
        assert_eq!(
            failed["contents"][0]["parts"][0]["functionResponse"]["response"]["result"],
            CARGO
        );

        // Too many diagnostics: keeping everything is safer than a stub.
        let many_errors = (0..40)
            .map(|index| format!("error: failure number {index}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut noisy = json!({
            "contents": [
                gemini_result("shell", json!({"result": many_errors})),
                gemini_result("shell", json!({"result": "recent"}))
            ]
        });
        assert_eq!(prune_gemini(&mut noisy, &enabled(), 0), 0);
        assert!(
            noisy["contents"][0]["parts"][0]["functionResponse"]["response"]["result"]
                .as_str()
                .unwrap()
                .contains("failure number 39")
        );
    }

    #[test]
    fn dedups_identical_gemini_reads_and_points_at_the_first_content() {
        let mut root = json!({
            "contents": [
                gemini_call("read_file", "./src/lib.rs"),
                gemini_result("read_file", json!(READ)),
                {"role": "model", "parts": [{"text": "Read it again."}]},
                gemini_call("READ_FILE", "src/lib.rs"),
                gemini_result("read_file", json!(READ))
            ]
        });
        assert_eq!(dedup_gemini(&mut root, &enabled(), 0), 1);
        assert_eq!(
            root["contents"][1]["parts"][0]["functionResponse"]["response"],
            READ
        );
        let second = root["contents"][4]["parts"][0]["functionResponse"]["response"]
            .as_str()
            .expect("dedup stub");
        assert!(second.contains("already read above at message 2"));
        assert!(second.contains("identical file content omitted"));
        assert_eq!(
            root["contents"][4]["parts"][0]["functionResponse"]["name"],
            "read_file"
        );
    }

    #[test]
    fn gemini_dedup_skips_ambiguous_paths_errors_and_changed_content() {
        let mut ambiguous = json!({
            "contents": [
                gemini_call("read_file", "src/lib.rs"),
                gemini_result("read_file", json!(READ)),
                gemini_call("read_file", "src/main.rs"),
                gemini_result("read_file", json!(READ))
            ]
        });
        let before = ambiguous.clone();
        assert_eq!(dedup_gemini(&mut ambiguous, &enabled(), 0), 0);
        assert_eq!(ambiguous, before);

        let mut errors = json!({
            "contents": [
                gemini_call("read_file", "src/lib.rs"),
                gemini_result("read_file", json!({"error": "not found", "result": READ})),
                gemini_call("read_file", "src/lib.rs"),
                gemini_result("read_file", json!({"error": "not found", "result": READ}))
            ]
        });
        let before = errors.clone();
        assert_eq!(dedup_gemini(&mut errors, &enabled(), 0), 0);
        assert_eq!(errors, before);

        let mut changed = json!({
            "contents": [
                gemini_call("read_file", "src/lib.rs"),
                gemini_result("read_file", json!(READ)),
                gemini_call("read_file", "src/lib.rs"),
                gemini_result("read_file", json!("different content\n"))
            ]
        });
        assert_eq!(dedup_gemini(&mut changed, &enabled(), 0), 0);
        assert_eq!(
            changed["contents"][3]["parts"][0]["functionResponse"]["response"],
            "different content\n"
        );

        let mut disabled = json!({
            "contents": [
                gemini_call("read_file", "src/lib.rs"),
                gemini_result("read_file", json!(READ)),
                gemini_call("read_file", "src/lib.rs"),
                gemini_result("read_file", json!(READ))
            ]
        });
        let before = disabled.clone();
        assert_eq!(dedup_gemini(&mut disabled, &PruneConfig::default(), 0), 0);
        assert_eq!(disabled, before);
    }

    #[test]
    fn cache_boundary_protects_gemini_contents_from_prune_but_not_later_dedup() {
        let mut root = json!({
            "contents": [
                gemini_result("shell", json!({"result": CARGO})),
                gemini_result("shell", json!({"result": CARGO})),
                gemini_result("shell", json!({"result": CARGO})),
                gemini_result("shell", json!({"result": CARGO}))
            ]
        });
        // The first two contents are inside the cached prefix and stay intact.
        assert_eq!(prune_gemini(&mut root, &enabled(), 2), 1);
        assert_eq!(
            root["contents"][0]["parts"][0]["functionResponse"]["response"]["result"],
            CARGO
        );
        assert_eq!(
            root["contents"][1]["parts"][0]["functionResponse"]["response"]["result"],
            CARGO
        );
        assert!(
            root["contents"][2]["parts"][0]["functionResponse"]["response"]["result"]
                .as_str()
                .unwrap()
                .starts_with("[tokpress:")
        );
        assert_eq!(
            root["contents"][3]["parts"][0]["functionResponse"]["response"]["result"],
            CARGO
        );

        let mut reads = json!({
            "contents": [
                gemini_call("read_file", "src/lib.rs"),
                gemini_result("read_file", json!(READ)),
                {"role": "model", "parts": [{"text": "again"}]},
                gemini_call("read_file", "src/lib.rs"),
                gemini_result("read_file", json!(READ))
            ]
        });
        assert_eq!(dedup_gemini(&mut reads, &enabled(), 2), 1);
        assert_eq!(
            reads["contents"][1]["parts"][0]["functionResponse"]["response"],
            READ
        );
        assert!(
            reads["contents"][4]["parts"][0]["functionResponse"]["response"]
                .as_str()
                .unwrap()
                .contains("already read above at message 2")
        );
    }
}
