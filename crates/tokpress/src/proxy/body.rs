//! Shared request-body compression and measurement helpers.

use serde_json::Value;

use crate::compress::{self, Options};
use crate::tokens;

/// Result of compressing tool output in a request body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BodyCompression {
    /// The new request body (valid JSON, compact serialisation).
    pub(crate) text: String,
    /// Estimated tokens before compression.
    pub(crate) before_tokens: usize,
    /// Estimated tokens after compression.
    pub(crate) after_tokens: usize,
    /// Request body size before compression.
    pub(crate) before_bytes: usize,
    /// Request body size after compression.
    pub(crate) after_bytes: usize,
    /// Number of tool-result text fields that actually shrank.
    pub(crate) tool_outputs: usize,
}

/// Serialise a rewritten request only when at least one tool field shrank and
/// the complete body is smaller in both estimated tokens and bytes.
pub(crate) fn compressed_json(
    original: &str,
    value: &Value,
    tool_outputs: usize,
) -> Option<BodyCompression> {
    if tool_outputs == 0 {
        return None;
    }

    let text = serde_json::to_string(value).ok()?;
    let before_tokens = tokens::estimate(original);
    let after_tokens = tokens::estimate(&text);
    let before_bytes = original.len();
    let after_bytes = text.len();
    if text == original || after_tokens >= before_tokens || after_bytes >= before_bytes {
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

/// Apply the same conservative layer-1 compressor used by the CLI.
pub(crate) fn compress_text(text: &mut String) -> bool {
    let outcome = compress::compress(text, &Options::default());
    if outcome.trimmed {
        *text = outcome.text;
        true
    } else {
        false
    }
}
