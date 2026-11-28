//! OpenAI-compatible request-body rewriting.
//!
//! Only tool/function output text is compressed. System prompts, user
//! messages, assistant tool calls and every other field are left semantically
//! untouched, so prompt caching and request validity are preserved.

use serde_json::{Map, Value};

use super::body::{compress_text, compressed_json, BodyCompression, Edits};
use super::cache::{self, CacheConfig};
use super::prune::{self, PruneConfig};

/// Which OpenAI-compatible request shape a path uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Endpoint {
    Chat,
    Responses,
    Other,
}

fn endpoint_for(path: &str) -> Endpoint {
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let path = path.trim_end_matches('/');
    if path.ends_with("/chat/completions") {
        Endpoint::Chat
    } else if path.ends_with("/responses") {
        Endpoint::Responses
    } else {
        Endpoint::Other
    }
}

/// Compress tool output text inside an OpenAI-compatible request body.
///
/// Returns `None` when the path is not a supported endpoint, the body is not
/// valid JSON, no tool output shrank, or the rewritten body would not be
/// smaller in both estimated tokens and bytes. Callers must then forward the
/// original bytes unchanged.
#[cfg(test)]
pub fn compress_request_body(path: &str, body: &str) -> Option<BodyCompression> {
    compress_request_body_with_prune(path, body, &PruneConfig::default(), &CacheConfig::default())
}

/// Like [`compress_request_body`], but also applies optional layer-2 pruning,
/// repeated-read deduplication and layer-3 cache-boundary protection.
pub(crate) fn compress_request_body_with_prune(
    path: &str,
    body: &str,
    prune_config: &PruneConfig,
    cache_config: &CacheConfig,
) -> Option<BodyCompression> {
    let endpoint = endpoint_for(path);
    if endpoint == Endpoint::Other {
        return None;
    }

    let mut value: Value = serde_json::from_str(body).ok()?;
    let (protected_messages, deduped_reads, pruned_results) = match endpoint {
        Endpoint::Chat => {
            let protected = cache::chat_boundary(&value, cache_config);
            (
                protected,
                prune::dedup_chat(&mut value, prune_config, protected),
                prune::prune_chat(&mut value, prune_config, protected),
            )
        }
        Endpoint::Responses => {
            let protected = cache::responses_boundary(&value, cache_config);
            (
                protected,
                prune::dedup_responses(&mut value, prune_config, protected),
                prune::prune_responses(&mut value, prune_config, protected),
            )
        }
        Endpoint::Other => (0, 0, 0),
    };
    let chars_per_token = prune_config.chars_per_token;
    let tool_outputs = match endpoint {
        Endpoint::Chat => compress_chat(&mut value, protected_messages, chars_per_token),
        Endpoint::Responses => compress_responses(&mut value, protected_messages, chars_per_token),
        Endpoint::Other => 0,
    };
    let edits = Edits {
        tool_outputs,
        pruned_results,
        deduped_reads,
        protected_messages,
    };
    compressed_json(body, &value, edits, chars_per_token)
}

fn compress_chat(root: &mut Value, protected: usize, chars_per_token: usize) -> usize {
    let Some(messages) = root.get_mut("messages").and_then(Value::as_array_mut) else {
        return 0;
    };
    let mut count = 0;
    for (index, message) in messages.iter_mut().enumerate() {
        if index < protected {
            continue;
        }
        let Some(object) = message.as_object_mut() else {
            continue;
        };
        let role = object.get("role").and_then(Value::as_str).unwrap_or("");
        if role == "tool" || role == "function" {
            if let Some(content) = object.get_mut("content") {
                count += compress_content(content, chars_per_token);
            }
        }
    }
    count
}

/// Responses API items whose `output` is tool output.
const RESPONSES_OUTPUT_TYPES: [&str; 5] = [
    "function_call_output",
    "custom_tool_call_output",
    "local_shell_call_output",
    "computer_call_output",
    "mcp_call_output",
];

fn compress_responses(root: &mut Value, protected: usize, chars_per_token: usize) -> usize {
    let Some(input) = root.get_mut("input").and_then(Value::as_array_mut) else {
        return 0;
    };
    let mut count = 0;
    for (index, item) in input.iter_mut().enumerate() {
        if index < protected {
            continue;
        }
        let Some(object) = item.as_object_mut() else {
            continue;
        };
        let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
        if RESPONSES_OUTPUT_TYPES.contains(&kind) {
            if let Some(output) = object.get_mut("output") {
                count += compress_content(output, chars_per_token);
            }
        }
    }
    count
}

/// Compress a tool `content`/`output` value: a string, an array of text parts,
/// or (for safety) a bare text part object.
fn compress_content(value: &mut Value, chars_per_token: usize) -> usize {
    match value {
        Value::String(text) => compress_text(text, chars_per_token) as usize,
        Value::Array(parts) => parts
            .iter_mut()
            .map(|part| match part {
                Value::String(text) => compress_text(text, chars_per_token) as usize,
                Value::Object(object) => compress_part(object, chars_per_token),
                _ => 0,
            })
            .sum(),
        Value::Object(object) => compress_part(object, chars_per_token),
        _ => 0,
    }
}

fn compress_part(object: &mut Map<String, Value>, chars_per_token: usize) -> usize {
    let is_text = object
        .get("type")
        .and_then(Value::as_str)
        .map(|kind| kind == "text" || kind.ends_with("_text"))
        .unwrap_or(true);
    if !is_text {
        return 0;
    }
    match object.get_mut("text") {
        Some(Value::String(text)) => compress_text(text, chars_per_token) as usize,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CARGO: &str = include_str!("../../tests/fixtures/cargo_test_output.txt");
    const GREP: &str = include_str!("../../tests/fixtures/grep_output.txt");
    const NPM: &str = include_str!("../../tests/fixtures/npm_install_output.txt");
    const TSC: &str = include_str!("../../tests/fixtures/tsc_output.txt");

    fn chat(body: Value) -> Value {
        let text = compress_request_body("/v1/chat/completions", &body.to_string())
            .expect("tool output should shrink");
        serde_json::from_str(&text.text).expect("valid JSON")
    }

    #[test]
    fn compresses_tool_messages_and_keeps_errors() {
        let input = json!({
            "model": "gpt-4o-mini",
            "messages": [
                {"role": "system", "content": "You are a helpful assistant."},
                {"role": "user", "content": "run the tests"},
                {"role": "assistant", "content": null, "tool_calls": [
                    {"id": "call_1", "type": "function", "function": {"name": "shell", "arguments": "{}"}}
                ]},
                {"role": "tool", "tool_call_id": "call_1", "content": CARGO}
            ],
            "stream": false
        });
        let output = chat(input);

        let content = output["messages"][3]["content"]
            .as_str()
            .expect("tool content is a string");
        assert!(content.len() < CARGO.len(), "tool output must shrink");
        assert!(!content.contains("Compiling proc-macro2"));
        assert!(content.contains("error[E0425]"));
        assert!(content.contains("test result: FAILED"));
        assert!(content.contains("src/lib.rs:5:9"));
        assert!(content.contains("attempt to divide by zero"));

        // Everything else is untouched.
        assert_eq!(
            output["messages"][0]["content"],
            "You are a helpful assistant."
        );
        assert_eq!(output["messages"][1]["content"], "run the tests");
        assert_eq!(output["messages"][3]["tool_call_id"], "call_1");
        assert_eq!(
            output["messages"][2]["tool_calls"][0]["function"]["name"],
            "shell"
        );
        assert_eq!(output["stream"], false);
    }

    #[test]
    fn compresses_grep_search_tool_output_and_keeps_error_matches() {
        let input = json!({
            "model": "gpt-4o-mini",
            "messages": [
                {"role": "user", "content": "where is fetch_user used?"},
                {"role": "assistant", "content": null, "tool_calls": [
                    {"id": "call_1", "type": "function", "function": {"name": "grep", "arguments": "{}"}}
                ]},
                {"role": "tool", "tool_call_id": "call_1", "content": GREP}
            ]
        });
        let output = chat(input);

        let content = output["messages"][2]["content"]
            .as_str()
            .expect("tool content is a string");
        assert!(content.len() < GREP.len(), "search output must shrink");
        assert!(content.contains("src/api.rs:"));
        assert!(content.contains("src/client.rs:"));
        assert!(content.contains("7:pub struct Client {"));
        assert!(!content.contains("src/client.rs:7:pub struct Client"));
        assert!(content
            .contains("src/tests/api_test.rs:46:    let error = fetch_user(7).unwrap_err();"));
        assert!(content.contains("grep: src/generated.rs: Permission denied"));
        assert_eq!(output["messages"][2]["tool_call_id"], "call_1");
    }

    #[test]
    fn compresses_npm_install_tool_output_and_keeps_warnings() {
        let input = json!({
            "model": "gpt-4o-mini",
            "messages": [
                {"role": "user", "content": "install dependencies"},
                {"role": "assistant", "content": null, "tool_calls": [
                    {"id": "call_1", "type": "function", "function": {"name": "shell", "arguments": "{}"}}
                ]},
                {"role": "tool", "tool_call_id": "call_1", "content": NPM}
            ]
        });
        let output = chat(input);

        let content = output["messages"][2]["content"]
            .as_str()
            .expect("tool content is a string");
        assert!(content.len() < NPM.len(), "install output must shrink");
        assert!(!content.contains("npm http fetch GET 200"));
        assert!(content.contains(
            "npm warn deprecated inflight@1.0.6: This module is not supported, and leaks memory."
        ));
        assert!(content.contains("npm warn EBADENGINE   package: 'vite@5.4.0',"));
        assert!(content.contains("npm WARN notsup SKIPPING OPTIONAL DEPENDENCY"));
        assert!(content.contains("added 128 packages, and audited 129 packages in 6s"));
        assert_eq!(output["messages"][2]["tool_call_id"], "call_1");
    }

    #[test]
    fn compresses_legacy_function_role_and_text_parts() {
        let input = json!({
            "messages": [
                {"role": "function", "name": "shell", "content": CARGO},
                {"role": "tool", "content": [{"type": "text", "text": CARGO}]}
            ]
        });
        let output = chat(input);
        let function = output["messages"][0]["content"].as_str().unwrap();
        let part = output["messages"][1]["content"][0]["text"]
            .as_str()
            .unwrap();
        assert!(function.contains("error[E0425]"));
        assert!(function.contains("test result: FAILED"));
        assert!(part.contains("src/lib.rs:5:9"));
        assert!(function.len() < CARGO.len());
        assert!(part.len() < CARGO.len());
    }

    #[test]
    fn compresses_responses_function_call_output() {
        let input = json!({
            "model": "gpt-5",
            "input": [
                {"type": "message", "role": "user", "content": "run the tests"},
                {"type": "function_call_output", "call_id": "call_1", "output": CARGO}
            ]
        });
        let body = compress_request_body("/v1/responses", &input.to_string())
            .expect("responses output should shrink");
        let output: Value = serde_json::from_str(&body.text).unwrap();
        let text = output["input"][1]["output"].as_str().unwrap();
        assert!(text.contains("src/lib.rs:5:9"));
        assert!(text.len() < CARGO.len());
        assert_eq!(output["input"][1]["call_id"], "call_1");
        assert_eq!(output["input"][0]["content"], "run the tests");
    }

    #[test]
    fn compresses_responses_text_parts_without_touching_other_parts() {
        let input = json!({
            "input": [{
                "type": "function_call_output",
                "call_id": "call_1",
                "output": [
                    {"type": "output_text", "text": CARGO},
                    {"type": "input_image", "image_url": "https://example.test/result.png"}
                ]
            }]
        });
        let body = compress_request_body("/v1/responses?stream=false", &input.to_string())
            .expect("responses text part should shrink");
        let output: Value = serde_json::from_str(&body.text).unwrap();
        let text = output["input"][0]["output"][0]["text"].as_str().unwrap();
        assert!(text.contains("error[E0425]"));
        assert!(text.contains("test result: FAILED"));
        assert!(text.contains("src/lib.rs:5:9"));
        assert!(text.contains("attempt to divide by zero"));
        assert_eq!(
            output["input"][0]["output"][1]["image_url"],
            "https://example.test/result.png"
        );
        assert_eq!(body.tool_outputs, 1);
    }

    #[test]
    fn compresses_typescript_diagnostics_and_keeps_every_error() {
        let input = json!({
            "model": "gpt-4o-mini",
            "messages": [
                {"role": "user", "content": "run tsc"},
                {"role": "tool", "tool_call_id": "call_1", "content": TSC}
            ]
        });
        let output = chat(input);
        let content = output["messages"][1]["content"].as_str().unwrap();
        assert!(content.len() < TSC.len());
        assert!(content.contains(
            "src/app.ts:12:7 - error TS2322: Type 'string' is not assignable to type 'number'."
        ));
        assert!(content.contains(
            "src/server.ts:14:11 - error TS7006: Parameter 'req' implicitly has an 'any' type."
        ));
        assert!(content.contains("Found 4 errors in 2 files."));
        assert!(!content.contains("const port: number = process.env.PORT;"));
        assert_eq!(output["messages"][0]["content"], "run tsc");
        assert_eq!(output["messages"][1]["tool_call_id"], "call_1");
    }

    #[test]
    fn leaves_non_tool_content_alone() {
        let input = json!({
            "messages": [
                {"role": "user", "content": CARGO},
                {"role": "assistant", "content": CARGO}
            ]
        });
        assert_eq!(
            compress_request_body("/v1/chat/completions", &input.to_string()),
            None
        );
    }

    #[test]
    fn ignores_unsupported_paths_invalid_json_and_tiny_outputs() {
        let body = json!({
            "messages": [{"role": "tool", "content": CARGO}]
        })
        .to_string();
        assert_eq!(compress_request_body("/v1/models", &body), None);
        assert_eq!(compress_request_body("/v1/embeddings", &body), None);
        assert_eq!(
            compress_request_body("/v1/chat/completions", "{not json"),
            None
        );

        let tiny = json!({"messages": [{"role": "tool", "content": "ok"}]}).to_string();
        assert_eq!(compress_request_body("/v1/chat/completions", &tiny), None);
    }

    #[test]
    fn reports_measured_token_savings() {
        let input = json!({
            "messages": [{"role": "tool", "tool_call_id": "c", "content": CARGO}]
        });
        let body = compress_request_body("/v1/chat/completions", &input.to_string()).unwrap();
        assert!(body.after_tokens < body.before_tokens);
        assert!(body.after_bytes < body.before_bytes);
        assert_eq!(body.before_bytes, input.to_string().len());
        assert_eq!(body.after_bytes, body.text.len());
        assert_eq!(body.tool_outputs, 1);
        assert!(body.text.len() < input.to_string().len());
    }

    fn compress_with_cache(
        path: &str,
        input: Value,
        cache: &CacheConfig,
    ) -> Option<(Value, BodyCompression)> {
        let body = input.to_string();
        compress_request_body_with_prune(path, &body, &PruneConfig::default(), cache).map(
            |compressed| {
                let output = serde_json::from_str(&compressed.text).expect("valid JSON");
                (output, compressed)
            },
        )
    }

    fn chat_tool_round(id: &str, result: &str) -> (Value, Value) {
        (
            json!({
                "role": "assistant",
                "content": null,
                "tool_calls": [{
                    "id": id,
                    "type": "function",
                    "function": {"name": "shell", "arguments": "{\"command\":\"cargo test\"}"}
                }]
            }),
            json!({"role": "tool", "tool_call_id": id, "content": result}),
        )
    }

    #[test]
    fn cache_control_protects_marked_openai_content_parts() {
        let input = json!({
            "messages": [
                {"role": "user", "content": "run tests twice"},
                {"role": "tool", "tool_call_id": "old", "content": [{
                    "type": "text", "text": CARGO,
                    "cache_control": {"type": "ephemeral"}
                }]},
                {"role": "tool", "tool_call_id": "new", "content": CARGO}
            ]
        });
        let (output, measurement) =
            compress_with_cache("/v1/chat/completions", input, &CacheConfig::default())
                .expect("later tool result compresses");
        assert_eq!(measurement.protected_messages, 2);
        assert_eq!(output["messages"][1]["content"][0]["text"], CARGO);
        assert_eq!(
            output["messages"][1]["content"][0]["cache_control"]["type"],
            "ephemeral"
        );
        let later = output["messages"][2]["content"].as_str().unwrap();
        assert!(later.len() < CARGO.len());
        assert!(later.contains("error[E0425]"));
        assert!(later.contains("attempt to divide by zero"));
    }

    #[test]
    fn protect_prefix_messages_keeps_early_openai_results_verbatim() {
        let input = json!({
            "messages": [
                {"role": "tool", "tool_call_id": "old", "content": CARGO},
                {"role": "user", "content": "continue"},
                {"role": "tool", "tool_call_id": "new", "content": CARGO}
            ]
        });
        let cache = CacheConfig {
            protect_prefix_messages: 1,
            respect_cache_control: true,
        };
        let (output, measurement) = compress_with_cache("/v1/chat/completions", input, &cache)
            .expect("later result shrinks");
        assert_eq!(measurement.protected_messages, 1);
        assert_eq!(output["messages"][0]["content"], CARGO);
        assert!(output["messages"][2]["content"]
            .as_str()
            .unwrap()
            .contains("error[E0425]"));
    }

    #[test]
    fn chat_message_prefix_is_byte_identical_across_turns() {
        let (call_one, result_one) = chat_tool_round("call_1", CARGO);
        let turn_one = json!({
            "model": "gpt-4o-mini",
            "messages": [
                {"role": "system", "content": "You are terse."},
                {"role": "user", "content": "run the tests"},
                call_one,
                result_one
            ],
            "stream": false
        });
        let turn_one_len = turn_one["messages"].as_array().unwrap().len();

        let (call_two, result_two) = chat_tool_round("call_2", CARGO);
        let mut messages = turn_one["messages"].as_array().unwrap().clone();
        messages.push(json!({"role": "assistant", "content": "retry"}));
        messages.push(json!({"role": "user", "content": "again"}));
        messages.push(call_two);
        messages.push(result_two);
        let turn_two = json!({
            "model": "gpt-4o-mini",
            "messages": messages,
            "stream": false
        });

        let (compressed_one, _) =
            compress_with_cache("/v1/chat/completions", turn_one, &CacheConfig::default())
                .expect("turn one compresses");
        let (compressed_two, _) =
            compress_with_cache("/v1/chat/completions", turn_two, &CacheConfig::default())
                .expect("turn two compresses");

        let prefix_one = serde_json::to_string(&compressed_one["messages"]).unwrap();
        let prefix_two =
            serde_json::to_string(&compressed_two["messages"].as_array().unwrap()[..turn_one_len])
                .unwrap();
        assert_eq!(
            prefix_one, prefix_two,
            "the cached message prefix must be byte-identical between turns"
        );
        assert!(prefix_one.contains("error[E0425]"));
        assert!(prefix_one.contains("test result: FAILED"));

        // Order is never changed.
        let roles: Vec<&str> = compressed_two["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|message| message["role"].as_str().unwrap())
            .collect();
        assert_eq!(
            roles,
            [
                "system",
                "user",
                "assistant",
                "tool",
                "assistant",
                "user",
                "assistant",
                "tool"
            ]
        );
    }

    #[test]
    fn responses_input_prefix_is_byte_identical_across_turns() {
        let turn_one = json!({
            "model": "gpt-5",
            "input": [
                {"type": "message", "role": "system", "content": "You are terse."},
                {"type": "message", "role": "user", "content": "run the tests"},
                {"type": "function_call", "call_id": "call_1", "name": "shell",
                 "arguments": "{\"command\":\"cargo test\"}"},
                {"type": "function_call_output", "call_id": "call_1", "output": CARGO}
            ]
        });
        let turn_one_len = turn_one["input"].as_array().unwrap().len();

        let mut items = turn_one["input"].as_array().unwrap().clone();
        items.push(json!({"type": "message", "role": "assistant", "content": "retry"}));
        items.push(json!({"type": "message", "role": "user", "content": "again"}));
        items.push(
            json!({"type": "function_call", "call_id": "call_2", "name": "shell",
                          "arguments": "{\"command\":\"cargo test\"}"}),
        );
        items.push(json!({"type": "function_call_output", "call_id": "call_2", "output": CARGO}));
        let turn_two = json!({"model": "gpt-5", "input": items});

        let (compressed_one, _) =
            compress_with_cache("/v1/responses", turn_one, &CacheConfig::default())
                .expect("turn one compresses");
        let (compressed_two, _) =
            compress_with_cache("/v1/responses", turn_two, &CacheConfig::default())
                .expect("turn two compresses");

        let prefix_one = serde_json::to_string(&compressed_one["input"]).unwrap();
        let prefix_two =
            serde_json::to_string(&compressed_two["input"].as_array().unwrap()[..turn_one_len])
                .unwrap();
        assert_eq!(
            prefix_one, prefix_two,
            "the cached Responses prefix must be byte-identical between turns"
        );
        assert!(prefix_one.contains("src/lib.rs:5:9"));
        assert!(prefix_one.contains("attempt to divide by zero"));
    }
}
