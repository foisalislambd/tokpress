//! OpenAI-compatible request-body rewriting.
//!
//! Only tool/function output text is compressed. System prompts, user
//! messages, assistant tool calls and every other field are left semantically
//! untouched, so prompt caching and request validity are preserved.

use serde_json::{Map, Value};

use crate::compress::{self, Options};
use crate::tokens;

/// Result of compressing a request body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodyCompression {
    /// The new request body (valid JSON, compact serialisation).
    pub text: String,
    /// Estimated tokens before compression.
    pub before_tokens: usize,
    /// Estimated tokens after compression.
    pub after_tokens: usize,
    /// Request body size before compression.
    pub before_bytes: usize,
    /// Request body size after compression.
    pub after_bytes: usize,
    /// Number of tool/function text fields that actually shrank.
    pub tool_outputs: usize,
}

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
pub fn compress_request_body(path: &str, body: &str) -> Option<BodyCompression> {
    let endpoint = endpoint_for(path);
    if endpoint == Endpoint::Other {
        return None;
    }

    let mut value: Value = serde_json::from_str(body).ok()?;
    let tool_outputs = match endpoint {
        Endpoint::Chat => compress_chat(&mut value),
        Endpoint::Responses => compress_responses(&mut value),
        Endpoint::Other => 0,
    };
    if tool_outputs == 0 {
        return None;
    }

    let text = serde_json::to_string(&value).ok()?;
    let before_tokens = tokens::estimate(body);
    let after_tokens = tokens::estimate(&text);
    let before_bytes = body.len();
    let after_bytes = text.len();
    if text == body || after_tokens >= before_tokens || after_bytes >= before_bytes {
        return None;
    }
    Some(BodyCompression {
        text,
        before_tokens,
        after_tokens,
        before_bytes,
        after_bytes,
        tool_outputs,
    })
}

fn compress_chat(root: &mut Value) -> usize {
    let Some(messages) = root.get_mut("messages").and_then(Value::as_array_mut) else {
        return 0;
    };
    let mut count = 0;
    for message in messages.iter_mut() {
        let Some(object) = message.as_object_mut() else {
            continue;
        };
        let role = object.get("role").and_then(Value::as_str).unwrap_or("");
        if role == "tool" || role == "function" {
            if let Some(content) = object.get_mut("content") {
                count += compress_content(content);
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

fn compress_responses(root: &mut Value) -> usize {
    let Some(input) = root.get_mut("input").and_then(Value::as_array_mut) else {
        return 0;
    };
    let mut count = 0;
    for item in input.iter_mut() {
        let Some(object) = item.as_object_mut() else {
            continue;
        };
        let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
        if RESPONSES_OUTPUT_TYPES.contains(&kind) {
            if let Some(output) = object.get_mut("output") {
                count += compress_content(output);
            }
        }
    }
    count
}

/// Compress a tool `content`/`output` value: a string, an array of text parts,
/// or (for safety) a bare text part object.
fn compress_content(value: &mut Value) -> usize {
    match value {
        Value::String(text) => compress_text(text) as usize,
        Value::Array(parts) => parts
            .iter_mut()
            .map(|part| match part {
                Value::String(text) => compress_text(text) as usize,
                Value::Object(object) => compress_part(object),
                _ => 0,
            })
            .sum(),
        Value::Object(object) => compress_part(object),
        _ => 0,
    }
}

fn compress_part(object: &mut Map<String, Value>) -> usize {
    let is_text = object
        .get("type")
        .and_then(Value::as_str)
        .map(|kind| kind == "text" || kind.ends_with("_text"))
        .unwrap_or(true);
    if !is_text {
        return 0;
    }
    match object.get_mut("text") {
        Some(Value::String(text)) => compress_text(text) as usize,
        _ => 0,
    }
}

fn compress_text(text: &mut String) -> bool {
    let outcome = compress::compress(text, &Options::default());
    if outcome.trimmed {
        *text = outcome.text;
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CARGO: &str = include_str!("../../tests/fixtures/cargo_test_output.txt");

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
}
