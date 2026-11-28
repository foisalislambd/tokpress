//! Anthropic Messages API request-body rewriting.
//!
//! Only `tool_result` content is compressed. Message text, system prompts,
//! tool definitions, tool-use inputs, `cache_control` markers and all other
//! fields are left semantically untouched.

use serde_json::Value;

use super::body::{compress_text, compressed_json, BodyCompression, Edits};
use super::cache::{self, CacheConfig};
use super::prune::{self, PruneConfig};

/// Compress tool-result text inside an Anthropic `/v1/messages` request.
///
/// Returns `None` for unsupported paths, invalid JSON, requests without useful
/// tool-result compression, or rewrites that do not shrink the complete body
/// in both estimated tokens and bytes. Callers then forward the original bytes.
#[cfg(test)]
pub(crate) fn compress_request_body(path: &str, body: &str) -> Option<BodyCompression> {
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
    if !is_messages_endpoint(path) {
        return None;
    }

    let mut value: Value = serde_json::from_str(body).ok()?;
    let protected_messages = cache::anthropic_boundary(&value, cache_config);
    let deduped_reads = prune::dedup_anthropic(&mut value, prune_config, protected_messages);
    let pruned_results = prune::prune_anthropic(&mut value, prune_config, protected_messages);
    let chars_per_token = prune_config.chars_per_token;
    let tool_outputs = compress_messages(&mut value, protected_messages, chars_per_token);
    let edits = Edits {
        tool_outputs,
        pruned_results,
        deduped_reads,
        protected_messages,
    };
    compressed_json(body, &value, edits, chars_per_token)
}

fn is_messages_endpoint(path: &str) -> bool {
    let path = path.split(['?', '#']).next().unwrap_or(path);
    path.trim_end_matches('/').ends_with("/messages")
}

fn compress_messages(root: &mut Value, protected: usize, chars_per_token: usize) -> usize {
    let Some(messages) = root.get_mut("messages").and_then(Value::as_array_mut) else {
        return 0;
    };

    let mut count = 0;
    for (index, message) in messages.iter_mut().enumerate() {
        if index < protected {
            continue;
        }
        let Some(blocks) = message.get_mut("content").and_then(Value::as_array_mut) else {
            continue;
        };
        for block in blocks.iter_mut() {
            let Some(object) = block.as_object_mut() else {
                continue;
            };
            if object.get("type").and_then(Value::as_str) != Some("tool_result") {
                continue;
            }
            if let Some(content) = object.get_mut("content") {
                count += compress_tool_result_content(content, chars_per_token);
            }
        }
    }
    count
}

/// A tool result is either a string or an array of content blocks. Only text
/// blocks are eligible; images, documents and unknown block types stay intact.
fn compress_tool_result_content(content: &mut Value, chars_per_token: usize) -> usize {
    match content {
        Value::String(text) => compress_text(text, chars_per_token) as usize,
        Value::Array(blocks) => blocks
            .iter_mut()
            .map(|block| match block {
                Value::Object(object)
                    if object.get("type").and_then(Value::as_str) == Some("text") =>
                {
                    match object.get_mut("text") {
                        Some(Value::String(text)) => compress_text(text, chars_per_token) as usize,
                        _ => 0,
                    }
                }
                _ => 0,
            })
            .sum(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CARGO: &str = include_str!("../../tests/fixtures/cargo_test_output.txt");

    fn compress(body: Value) -> (Value, BodyCompression) {
        let original = body.to_string();
        let compressed =
            compress_request_body("/v1/messages", &original).expect("tool result should shrink");
        let output = serde_json::from_str(&compressed.text).expect("valid JSON");
        (output, compressed)
    }

    #[test]
    fn compresses_tool_result_strings_and_keeps_failure_details() {
        let input = json!({
            "model": "claude-test",
            "max_tokens": 128,
            "system": [{"type": "text", "text": "Be terse.", "cache_control": {"type": "ephemeral"}}],
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "Run the tests."}]},
                {"role": "assistant", "content": [{
                    "type": "tool_use", "id": "toolu_1", "name": "shell",
                    "input": {"command": "cargo test"}
                }]},
                {"role": "user", "content": [{
                    "type": "tool_result", "tool_use_id": "toolu_1", "is_error": true,
                    "content": CARGO
                }]}
            ],
            "stream": false
        });
        let (output, _) = compress(input);
        let content = output["messages"][2]["content"][0]["content"]
            .as_str()
            .expect("tool result is a string");

        assert!(content.len() < CARGO.len());
        assert!(!content.contains("Compiling proc-macro2"));
        assert!(content.contains("error[E0425]: cannot find value `missing` in this scope"));
        assert!(content.contains("test tests::test_div_zero ... FAILED"));
        assert!(content.contains("test result: FAILED. 5 passed; 1 failed"));
        assert!(content.contains("src/lib.rs:5:9"));
        assert!(content.contains("attempt to divide by zero"));

        assert_eq!(output["model"], "claude-test");
        assert_eq!(output["max_tokens"], 128);
        assert_eq!(output["system"][0]["text"], "Be terse.");
        assert_eq!(output["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(
            output["messages"][0]["content"][0]["text"],
            "Run the tests."
        );
        assert_eq!(output["messages"][1]["content"][0]["id"], "toolu_1");
        assert_eq!(
            output["messages"][1]["content"][0]["input"]["command"],
            "cargo test"
        );
        assert_eq!(
            output["messages"][2]["content"][0]["tool_use_id"],
            "toolu_1"
        );
        assert_eq!(output["messages"][2]["content"][0]["is_error"], true);
        assert_eq!(output["stream"], false);
    }

    #[test]
    fn compresses_text_blocks_without_touching_other_content() {
        let input = json!({
            "system": [{
                "type": "text", "text": "Be terse.",
                "cache_control": {"type": "ephemeral"}
            }],
            "messages": [
                {"role": "user", "content": [
                    {"type": "text", "text": CARGO},
                    {"type": "tool_result", "tool_use_id": "toolu_2", "content": [
                        {"type": "text", "text": CARGO},
                        {"type": "image", "source": {"type": "base64", "data": "ZmFrZQ=="}},
                        {"type": "document", "source": {"type": "text", "data": CARGO}}
                    ]}
                ]},
                {"role": "assistant", "content": [{
                    "type": "tool_use", "id": "toolu_2", "name": "shell",
                    "input": {"command": CARGO}
                }]}
            ]
        });
        let (output, measurement) = compress(input);
        let result = &output["messages"][0]["content"][1];

        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(text.len() < CARGO.len());
        assert!(text.contains("error[E0425]"));
        assert!(text.contains("src/lib.rs:5:9"));
        assert!(text.contains("attempt to divide by zero"));
        assert_eq!(output["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(result["content"][1]["source"]["data"], "ZmFrZQ==");
        assert_eq!(result["content"][2]["source"]["data"], CARGO);
        assert_eq!(output["messages"][0]["content"][0]["text"], CARGO);
        assert_eq!(
            output["messages"][1]["content"][0]["input"]["command"],
            CARGO
        );
        assert_eq!(measurement.tool_outputs, 1);
    }

    #[test]
    fn counts_each_compressed_tool_result_text_field() {
        let input = json!({
            "messages": [{"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "a", "content": CARGO},
                {"type": "tool_result", "tool_use_id": "b", "content": [
                    {"type": "text", "text": CARGO},
                    {"type": "text", "text": CARGO}
                ]}
            ]}]
        });
        let body = input.to_string();
        let compressed = compress_request_body("/v1/messages/?trace=1", &body).unwrap();
        assert_eq!(compressed.tool_outputs, 3);
        assert!(compressed.after_tokens < compressed.before_tokens);
        assert!(compressed.after_bytes < compressed.before_bytes);
        assert_eq!(compressed.before_bytes, body.len());
        assert_eq!(compressed.after_bytes, compressed.text.len());
    }

    #[test]
    fn leaves_non_tool_content_alone() {
        let input = json!({
            "system": CARGO,
            "messages": [
                {"role": "user", "content": CARGO},
                {"role": "user", "content": [{"type": "text", "text": CARGO}]},
                {"role": "assistant", "content": [{
                    "type": "tool_use", "id": "toolu_1", "name": "shell",
                    "input": {"command": CARGO}
                }]}
            ]
        });
        assert_eq!(
            compress_request_body("/v1/messages", &input.to_string()),
            None
        );
    }

    #[test]
    fn ignores_unsupported_paths_invalid_json_and_tiny_results() {
        let body = json!({
            "messages": [{"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "a", "content": CARGO}
            ]}]
        })
        .to_string();
        assert_eq!(compress_request_body("/v1/chat/completions", &body), None);
        assert_eq!(
            compress_request_body("/v1/messages/count_tokens", &body),
            None
        );
        assert_eq!(compress_request_body("/v1/models", &body), None);
        assert_eq!(compress_request_body("/v1/messages", "{not json"), None);

        let tiny = json!({
            "messages": [{"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "a", "content": "ok"}
            ]}]
        })
        .to_string();
        assert_eq!(compress_request_body("/v1/messages", &tiny), None);
    }

    fn compress_with_cache(input: Value, cache: &CacheConfig) -> Option<(Value, BodyCompression)> {
        let body = input.to_string();
        compress_request_body_with_prune("/v1/messages", &body, &PruneConfig::default(), cache).map(
            |compressed| {
                let output = serde_json::from_str(&compressed.text).expect("valid JSON");
                (output, compressed)
            },
        )
    }

    fn tool_round(id: &str, result: &str) -> (Value, Value) {
        (
            json!({"role": "assistant", "content": [{
                "type": "tool_use", "id": id, "name": "shell",
                "input": {"command": "cargo test"}
            }]}),
            json!({"role": "user", "content": [{
                "type": "tool_result", "tool_use_id": id, "content": result
            }]}),
        )
    }

    #[test]
    fn cache_control_protects_marked_results_and_allows_later_compression() {
        let input = json!({
            "system": [{
                "type": "text", "text": "Be terse.",
                "cache_control": {"type": "ephemeral"}
            }],
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "run tests twice"}]},
                {"role": "assistant", "content": [{
                    "type": "tool_use", "id": "old", "name": "shell",
                    "input": {"command": "cargo test"}
                }]},
                {"role": "user", "content": [{
                    "type": "tool_result", "tool_use_id": "old", "content": CARGO,
                    "cache_control": {"type": "ephemeral"}
                }]},
                {"role": "assistant", "content": [{
                    "type": "tool_use", "id": "new", "name": "shell",
                    "input": {"command": "cargo test"}
                }]},
                {"role": "user", "content": [{
                    "type": "tool_result", "tool_use_id": "new", "content": CARGO
                }]}
            ]
        });
        let (output, measurement) =
            compress_with_cache(input, &CacheConfig::default()).expect("later result compresses");

        // The marked prefix is byte-for-byte unchanged, marker included.
        assert_eq!(output["messages"][2]["content"][0]["content"], CARGO);
        assert_eq!(
            output["messages"][2]["content"][0]["cache_control"]["type"],
            "ephemeral"
        );
        assert_eq!(output["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(measurement.protected_messages, 3);

        // The later, uncached result still compresses and keeps diagnostics.
        let later = output["messages"][4]["content"][0]["content"]
            .as_str()
            .expect("later tool result is a string");
        assert!(later.len() < CARGO.len());
        assert!(later.contains("error[E0425]"));
        assert!(later.contains("test result: FAILED"));
        assert!(later.contains("src/lib.rs:5:9"));
        assert!(later.contains("attempt to divide by zero"));
        assert_eq!(output["messages"][4]["content"][0]["tool_use_id"], "new");
    }

    #[test]
    fn protect_prefix_messages_keeps_early_results_verbatim() {
        let input = json!({
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "run tests twice"}]},
                {"role": "assistant", "content": [{
                    "type": "tool_use", "id": "old", "name": "shell",
                    "input": {"command": "cargo test"}
                }]},
                {"role": "user", "content": [{
                    "type": "tool_result", "tool_use_id": "old", "content": CARGO
                }]},
                {"role": "assistant", "content": [{
                    "type": "tool_use", "id": "new", "name": "shell",
                    "input": {"command": "cargo test"}
                }]},
                {"role": "user", "content": [{
                    "type": "tool_result", "tool_use_id": "new", "content": CARGO
                }]}
            ]
        });
        let cache = CacheConfig {
            protect_prefix_messages: 3,
            respect_cache_control: true,
        };
        let (output, measurement) =
            compress_with_cache(input, &cache).expect("later result compresses");
        assert_eq!(measurement.protected_messages, 3);
        assert_eq!(output["messages"][2]["content"][0]["content"], CARGO);
        assert!(output["messages"][4]["content"][0]["content"]
            .as_str()
            .unwrap()
            .contains("error[E0425]"));
    }

    #[test]
    fn cache_control_on_system_and_tools_does_not_block_message_compression() {
        let input = json!({
            "system": [{
                "type": "text", "text": "Be terse.",
                "cache_control": {"type": "ephemeral"}
            }],
            "tools": [{
                "name": "shell",
                "description": "Run a command.",
                "input_schema": {"type": "object"},
                "cache_control": {"type": "ephemeral"}
            }],
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "run tests"}]},
                {"role": "assistant", "content": [{
                    "type": "tool_use", "id": "t", "name": "shell",
                    "input": {"command": "cargo test"}
                }]},
                {"role": "user", "content": [{
                    "type": "tool_result", "tool_use_id": "t", "content": CARGO
                }]}
            ]
        });
        let (output, measurement) =
            compress_with_cache(input, &CacheConfig::default()).expect("result compresses");
        assert_eq!(measurement.protected_messages, 0);
        assert_eq!(output["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(output["tools"][0]["cache_control"]["type"], "ephemeral");
        let result = output["messages"][2]["content"][0]["content"]
            .as_str()
            .unwrap();
        assert!(result.len() < CARGO.len());
        assert!(result.contains("error[E0425]"));
        assert!(result.contains("attempt to divide by zero"));
    }

    #[test]
    fn serialized_message_prefix_is_byte_identical_across_turns() {
        let (call_one, result_one) = tool_round("t1", CARGO);
        let turn_one = json!({
            "model": "claude-test",
            "system": [{"type": "text", "text": "Be terse."}],
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "run tests"}]},
                call_one,
                result_one
            ]
        });
        let turn_one_len = turn_one["messages"].as_array().unwrap().len();

        let (call_two, result_two) = tool_round("t2", CARGO);
        let mut messages = turn_one["messages"].as_array().unwrap().clone();
        messages.push(json!({"role": "assistant", "content": [{"type": "text", "text": "retry"}]}));
        messages.push(json!({"role": "user", "content": [{"type": "text", "text": "again"}]}));
        messages.push(call_two);
        messages.push(result_two);
        let turn_two = json!({
            "model": "claude-test",
            "system": [{"type": "text", "text": "Be terse."}],
            "messages": messages
        });

        let (compressed_one, _) =
            compress_with_cache(turn_one, &CacheConfig::default()).expect("turn one compresses");
        let (compressed_two, _) =
            compress_with_cache(turn_two, &CacheConfig::default()).expect("turn two compresses");

        let prefix_one = serde_json::to_string(&compressed_one["messages"]).unwrap();
        let prefix_two =
            serde_json::to_string(&compressed_two["messages"].as_array().unwrap()[..turn_one_len])
                .unwrap();
        assert_eq!(
            prefix_one, prefix_two,
            "the cached message prefix must be byte-identical between turns"
        );
        assert!(prefix_one.contains("error[E0425]"));
        assert!(prefix_one.contains("src/lib.rs:5:9"));
    }
}
