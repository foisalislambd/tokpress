//! Anthropic Messages API request-body rewriting.
//!
//! Only `tool_result` content is compressed. Message text, system prompts,
//! tool definitions, tool-use inputs, `cache_control` markers and all other
//! fields are left semantically untouched.

use serde_json::Value;

use super::body::{compress_text, compressed_json, BodyCompression, Edits};
use super::prune::{self, PruneConfig};

/// Compress tool-result text inside an Anthropic `/v1/messages` request.
///
/// Returns `None` for unsupported paths, invalid JSON, requests without useful
/// tool-result compression, or rewrites that do not shrink the complete body
/// in both estimated tokens and bytes. Callers then forward the original bytes.
#[cfg(test)]
pub(crate) fn compress_request_body(path: &str, body: &str) -> Option<BodyCompression> {
    compress_request_body_with_prune(path, body, &PruneConfig::default())
}

/// Like [`compress_request_body`], but also applies optional layer-2 pruning
/// and repeated-read deduplication.
pub(crate) fn compress_request_body_with_prune(
    path: &str,
    body: &str,
    prune_config: &PruneConfig,
) -> Option<BodyCompression> {
    if !is_messages_endpoint(path) {
        return None;
    }

    let mut value: Value = serde_json::from_str(body).ok()?;
    let deduped_reads = prune::dedup_anthropic(&mut value, prune_config);
    let pruned_results = prune::prune_anthropic(&mut value, prune_config);
    let tool_outputs = compress_messages(&mut value);
    let edits = Edits {
        tool_outputs,
        pruned_results,
        deduped_reads,
    };
    compressed_json(body, &value, edits)
}

fn is_messages_endpoint(path: &str) -> bool {
    let path = path.split(['?', '#']).next().unwrap_or(path);
    path.trim_end_matches('/').ends_with("/messages")
}

fn compress_messages(root: &mut Value) -> usize {
    let Some(messages) = root.get_mut("messages").and_then(Value::as_array_mut) else {
        return 0;
    };

    let mut count = 0;
    for message in messages.iter_mut() {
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
                count += compress_tool_result_content(content);
            }
        }
    }
    count
}

/// A tool result is either a string or an array of content blocks. Only text
/// blocks are eligible; images, documents and unknown block types stay intact.
fn compress_tool_result_content(content: &mut Value) -> usize {
    match content {
        Value::String(text) => compress_text(text) as usize,
        Value::Array(blocks) => blocks
            .iter_mut()
            .map(|block| match block {
                Value::Object(object)
                    if object.get("type").and_then(Value::as_str) == Some("text") =>
                {
                    match object.get_mut("text") {
                        Some(Value::String(text)) => compress_text(text) as usize,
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
                    "content": CARGO, "cache_control": {"type": "ephemeral"}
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
        assert_eq!(
            output["messages"][2]["content"][0]["cache_control"]["type"],
            "ephemeral"
        );
        assert_eq!(output["stream"], false);
    }

    #[test]
    fn compresses_text_blocks_without_touching_other_content() {
        let input = json!({
            "messages": [
                {"role": "user", "content": [
                    {"type": "text", "text": CARGO},
                    {"type": "tool_result", "tool_use_id": "toolu_2", "content": [
                        {"type": "text", "text": CARGO, "cache_control": {"type": "ephemeral"}},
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
        assert_eq!(result["content"][0]["cache_control"]["type"], "ephemeral");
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
}
