//! Provider-reported usage extraction from LLM responses.
//!
//! The local estimator in [`crate::tokens`] is deliberately model-agnostic. To
//! let `tokpress stats` show how close that estimate is to reality, the proxy
//! passively inspects response bodies for the usage object most providers
//! already return. Inspection never changes the bytes sent to the client and
//! never delays a streamed response.
//!
//! Supported shapes:
//!
//! * OpenAI chat completions: top-level `usage.prompt_tokens`,
//!   `usage.completion_tokens`, `usage.prompt_tokens_details.cached_tokens`.
//! * OpenAI Responses: top-level `usage.input_tokens`,
//!   `usage.output_tokens`, `usage.input_tokens_details.cached_tokens`, and the
//!   same object nested under `response.usage` in streaming events.
//! * Anthropic Messages: top-level `usage`, or `message.usage` in the
//!   `message_start` event, with `input_tokens`, `output_tokens` and
//!   `cache_read_input_tokens`.
//! * Native Gemini `generateContent` / `streamGenerateContent`: top-level
//!   `usageMetadata` with `promptTokenCount`, `candidatesTokenCount` and
//!   `cachedContentTokenCount`.
//!
//! A response without a usage object simply records no usage. Nothing else is
//! interpreted, logged or stored.

use serde_json::Value;

use crate::stats::TokenUsage;

/// Largest single SSE line inspected. Usage objects are tiny; a longer line is
/// ignored instead of growing memory without bound.
const MAX_SSE_LINE_BYTES: usize = 512 * 1024;

/// Largest non-streaming JSON body buffered for inspection. Larger responses
/// stream through untouched and record no usage.
const MAX_JSON_BODY_BYTES: usize = 4 * 1024 * 1024;

/// Whether a request path is a supported generation endpoint.
///
/// Route prefixes such as `/openrouter/v1/chat/completions` are accepted, so
/// only the suffix matters.
pub(crate) fn is_usage_endpoint(path: &str) -> bool {
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let path = path.trim_end_matches('/');
    path.ends_with("/chat/completions")
        || path.ends_with("/responses")
        || path.ends_with("/messages")
        || path.ends_with(":generateContent")
        || path.ends_with(":streamGenerateContent")
}

/// A response-body tap. Feed it the exact bytes sent to the client; call
/// [`ResponseTap::finish`] after the body ends to retrieve any usage.
pub(crate) struct ResponseTap {
    mode: TapMode,
}

enum TapMode {
    /// Not a response shape we inspect.
    Off,
    /// Server-sent events: parse one `data:` line at a time.
    Sse(SseUsage),
    /// A regular JSON response, buffered up to a small cap.
    Json { body: Vec<u8>, overflowed: bool },
}

impl ResponseTap {
    /// Choose an inspection mode from the response `Content-Type`.
    pub(crate) fn for_content_type(content_type: Option<&str>) -> Self {
        let Some(content_type) = content_type else {
            return Self { mode: TapMode::Off };
        };
        let content_type = content_type.to_ascii_lowercase();
        if content_type.contains("text/event-stream") {
            Self {
                mode: TapMode::Sse(SseUsage::default()),
            }
        } else if content_type.contains("application/json") || content_type.contains("+json") {
            Self {
                mode: TapMode::Json {
                    body: Vec::new(),
                    overflowed: false,
                },
            }
        } else {
            Self { mode: TapMode::Off }
        }
    }

    /// A tap that ignores the body.
    pub(crate) fn off() -> Self {
        Self { mode: TapMode::Off }
    }

    /// Inspect the next chunk of body bytes. This must run before the bytes
    /// are written to the client so a client disconnect does not lose usage
    /// that already arrived.
    pub(crate) fn feed(&mut self, bytes: &[u8]) {
        match &mut self.mode {
            TapMode::Off => {}
            TapMode::Sse(sse) => sse.feed(bytes),
            TapMode::Json { body, overflowed } => {
                if *overflowed {
                    return;
                }
                if body.len().saturating_add(bytes.len()) > MAX_JSON_BODY_BYTES {
                    *overflowed = true;
                    body.clear();
                } else {
                    body.extend_from_slice(bytes);
                }
            }
        }
    }

    /// Finish inspection and return provider usage, if the body contained any.
    pub(crate) fn finish(self) -> Option<TokenUsage> {
        match self.mode {
            TapMode::Off => None,
            TapMode::Sse(sse) => sse.finish(),
            TapMode::Json { body, overflowed } => {
                if overflowed {
                    None
                } else {
                    usage_from_json(&body)
                }
            }
        }
    }
}

/// Accumulates usage events from an SSE stream without buffering the stream.
#[derive(Default)]
struct SseUsage {
    line: Vec<u8>,
    line_too_long: bool,
    usage: Option<TokenUsage>,
}

impl SseUsage {
    fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if byte == b'\n' {
                self.finish_line();
                self.line.clear();
                self.line_too_long = false;
            } else if self.line.len() < MAX_SSE_LINE_BYTES {
                self.line.push(byte);
            } else {
                self.line_too_long = true;
            }
        }
    }

    fn finish_line(&mut self) {
        if self.line_too_long {
            return;
        }
        let line = self.line.strip_suffix(b"\r").unwrap_or(&self.line);
        let Some(payload) = line.strip_prefix(b"data:") else {
            return;
        };
        let payload = trim_ascii(payload);
        if payload.is_empty() || payload == b"[DONE]" {
            return;
        }
        if let Some(usage) = usage_from_json(payload) {
            self.usage = Some(match self.usage {
                Some(previous) => previous.merge(usage),
                None => usage,
            });
        }
    }

    fn finish(mut self) -> Option<TokenUsage> {
        // A final event without a trailing newline still counts.
        self.finish_line();
        self.usage
    }
}

fn trim_ascii(mut bytes: &[u8]) -> &[u8] {
    while let Some((first, rest)) = bytes.split_first() {
        if first.is_ascii_whitespace() {
            bytes = rest;
        } else {
            break;
        }
    }
    while let Some((last, rest)) = bytes.split_last() {
        if last.is_ascii_whitespace() {
            bytes = rest;
        } else {
            break;
        }
    }
    bytes
}

/// Parse a complete JSON response and find the first supported usage object.
fn usage_from_json(body: &[u8]) -> Option<TokenUsage> {
    let value: Value = serde_json::from_slice(body).ok()?;
    usage_from_value(&value)
}

fn usage_from_value(value: &Value) -> Option<TokenUsage> {
    // A Gemini `streamGenerateContent` response without `alt=sse` can be a
    // JSON array of chunks. The last chunk with usage wins.
    if let Value::Array(items) = value {
        return items.iter().rev().find_map(usage_from_value);
    }
    let candidates = [
        value.get("usage"),
        value.get("usageMetadata"),
        value
            .get("message")
            .and_then(|message| message.get("usage")),
        value
            .get("response")
            .and_then(|response| response.get("usage")),
    ];
    for candidate in candidates.into_iter().flatten() {
        if let Some(usage) = parse_usage_object(candidate) {
            return Some(usage);
        }
    }
    None
}

fn parse_usage_object(value: &Value) -> Option<TokenUsage> {
    let input = integer(value.get("input_tokens"))
        .or_else(|| integer(value.get("prompt_tokens")))
        .or_else(|| integer(value.get("promptTokenCount")));
    let output = integer(value.get("output_tokens"))
        .or_else(|| integer(value.get("completion_tokens")))
        .or_else(|| integer(value.get("candidatesTokenCount")));
    let cached = integer(value.get("cache_read_input_tokens"))
        .or_else(|| integer(value.get("cached_tokens")))
        .or_else(|| integer(value.get("cachedContentTokenCount")))
        .or_else(|| nested_integer(value, "input_tokens_details", "cached_tokens"))
        .or_else(|| nested_integer(value, "prompt_tokens_details", "cached_tokens"));
    if input.is_none() && output.is_none() && cached.is_none() {
        return None;
    }
    Some(TokenUsage::new(
        input.unwrap_or(0),
        output.unwrap_or(0),
        cached.unwrap_or(0),
    ))
}

fn nested_integer(value: &Value, object: &str, field: &str) -> Option<usize> {
    integer(value.get(object).and_then(|nested| nested.get(field)))
}

fn integer(value: Option<&Value>) -> Option<usize> {
    usize::try_from(value?.as_u64()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_matching_accepts_route_prefixes_and_rejects_other_paths() {
        for path in [
            "/v1/chat/completions",
            "/openrouter/v1/chat/completions?trace=1",
            "/v1/responses",
            "/anthropic/v1/messages/",
            "/v1beta/models/gemini-test:generateContent",
            "/gemini/v1beta/models/gemini-test:streamGenerateContent?alt=sse",
        ] {
            assert!(is_usage_endpoint(path), "{path}");
        }
        for path in [
            "/v1/models",
            "/health",
            "/v1/embeddings",
            "/v1/chat/completions/extra",
        ] {
            assert!(!is_usage_endpoint(path), "{path}");
        }
    }

    #[test]
    fn openai_chat_usage_and_cached_tokens_are_read() {
        let body = br#"{"id":"chatcmpl-1","choices":[],"usage":{"prompt_tokens":120,"completion_tokens":30,"total_tokens":150,"prompt_tokens_details":{"cached_tokens":64}}}"#;
        assert_eq!(usage_from_json(body), Some(TokenUsage::new(120, 30, 64)));
    }

    #[test]
    fn openai_responses_usage_is_read() {
        let body = br#"{"id":"resp_1","usage":{"input_tokens":90,"output_tokens":12,"total_tokens":102,"input_tokens_details":{"cached_tokens":40}}}"#;
        assert_eq!(usage_from_json(body), Some(TokenUsage::new(90, 12, 40)));
    }

    #[test]
    fn anthropic_usage_is_read_at_top_level_and_in_message_start() {
        let response = br#"{"id":"msg_1","type":"message","usage":{"input_tokens":11,"output_tokens":2,"cache_read_input_tokens":5,"cache_creation_input_tokens":3}}"#;
        assert_eq!(usage_from_json(response), Some(TokenUsage::new(11, 2, 5)));

        let event = br#"{"type":"message_start","message":{"id":"msg_1","usage":{"input_tokens":10,"output_tokens":1}}}"#;
        assert_eq!(usage_from_json(event), Some(TokenUsage::new(10, 1, 0)));
    }

    #[test]
    fn streaming_events_merge_across_chunk_boundaries() {
        let mut tap = ResponseTap::for_content_type(Some("text/event-stream; charset=utf-8"));
        tap.feed(b"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\n");
        // Deliberately split a JSON line into two chunks.
        tap.feed(b"event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"out");
        tap.feed(b"put_tokens\":2}}\n\n");
        tap.feed(b"data: [DONE]\n\n");
        assert_eq!(tap.finish(), Some(TokenUsage::new(10, 2, 0)));
    }

    #[test]
    fn final_streaming_event_without_trailing_newline_is_read() {
        let mut tap = ResponseTap::for_content_type(Some("text/event-stream"));
        tap.feed(b"data: {\"usage\":{\"input_tokens\":7,\"output_tokens\":3}}");
        assert_eq!(tap.finish(), Some(TokenUsage::new(7, 3, 0)));
    }

    #[test]
    fn openai_stream_usage_and_response_completed_event_are_read() {
        let mut tap = ResponseTap::for_content_type(Some("text/event-stream"));
        tap.feed(b"data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n");
        tap.feed(
            b"data: {\"choices\":[],\"usage\":{\"prompt_tokens\":50,\"completion_tokens\":8}}\n\n",
        );
        tap.feed(b"data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":70,\"output_tokens\":9}}}\n\n");
        assert_eq!(tap.finish(), Some(TokenUsage::new(70, 9, 0)));
    }

    #[test]
    fn gemini_usage_metadata_is_read() {
        let body = br#"{"candidates":[{"content":{"parts":[{"text":"ok"}]}}],"usageMetadata":{"promptTokenCount":321,"candidatesTokenCount":54,"cachedContentTokenCount":200,"totalTokenCount":375}}"#;
        assert_eq!(usage_from_json(body), Some(TokenUsage::new(321, 54, 200)));
    }

    #[test]
    fn gemini_streaming_usage_metadata_is_merged() {
        let mut tap = ResponseTap::for_content_type(Some("text/event-stream"));
        tap.feed(b"data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"hi\"}]}}]}\n\n");
        // Deliberately split the JSON line across chunks.
        tap.feed(b"data: {\"usageMetadata\":{\"promptTokenCount\":40,\"cand");
        tap.feed(b"idatesTokenCount\":7}}\n\n");
        tap.feed(b"data: {\"usageMetadata\":{\"promptTokenCount\":40,\"candidatesTokenCount\":9,\"cachedContentTokenCount\":12}}\n\n");
        assert_eq!(tap.finish(), Some(TokenUsage::new(40, 9, 12)));
    }

    #[test]
    fn gemini_json_array_stream_is_read_from_the_last_usage_chunk() {
        let body = br#"[{"candidates":[]},{"usageMetadata":{"promptTokenCount":15,"candidatesTokenCount":4}},{"usageMetadata":{"promptTokenCount":15,"candidatesTokenCount":5}}]"#;
        assert_eq!(usage_from_json(body), Some(TokenUsage::new(15, 5, 0)));
    }

    #[test]
    fn missing_or_malformed_usage_yields_none() {
        assert_eq!(usage_from_json(br#"{"choices":[]}"#), None);
        assert_eq!(usage_from_json(br#"{"usage":{}}"#), None);
        assert_eq!(usage_from_json(br#"{"usage":{"total_tokens":3}}"#), None);
        assert_eq!(usage_from_json(b"not json"), None);

        let mut tap = ResponseTap::for_content_type(Some("application/json"));
        tap.feed(br#"{"id":"x"}"#);
        assert_eq!(tap.finish(), None);
    }

    #[test]
    fn non_json_and_oversized_bodies_are_not_buffered() {
        let mut text = ResponseTap::for_content_type(Some("text/plain"));
        text.feed(br#"{"usage":{"input_tokens":1}}"#);
        assert_eq!(text.finish(), None);

        let mut json = ResponseTap::for_content_type(Some("application/json"));
        json.feed(&vec![b' '; MAX_JSON_BODY_BYTES + 1]);
        json.feed(br#"{"usage":{"input_tokens":1}}"#);
        assert_eq!(json.finish(), None);

        let mut sse = ResponseTap::for_content_type(Some("text/event-stream"));
        let mut huge = b"data: ".to_vec();
        huge.extend(std::iter::repeat_n(b'x', MAX_SSE_LINE_BYTES + 1));
        huge.push(b'\n');
        sse.feed(&huge);
        sse.feed(b"data: {\"usage\":{\"input_tokens\":2}}\n");
        assert_eq!(sse.finish(), Some(TokenUsage::new(2, 0, 0)));
    }
}
