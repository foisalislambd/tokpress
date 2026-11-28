//! Shared request-body compression and measurement helpers.

use serde_json::Value;

use crate::compress::{self, Options};
use crate::tokens;

/// Counts of the individual rewrites performed on a request body.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Edits {
    /// Tool-result text fields that actually shrank under layer 1.
    pub(crate) tool_outputs: usize,
    /// Old tool results replaced by a layer-2 prune stub.
    pub(crate) pruned_results: usize,
    /// Repeated file reads replaced by an "already read" reference.
    pub(crate) deduped_reads: usize,
    /// Leading messages/items left untouched by the layer-3 cache boundary.
    pub(crate) protected_messages: usize,
}

impl Edits {
    /// Whether any request content was rewritten.
    pub(crate) fn any(self) -> bool {
        self.tool_outputs > 0 || self.pruned_results > 0 || self.deduped_reads > 0
    }
}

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
    /// Number of old tool results replaced by a prune stub.
    pub(crate) pruned_results: usize,
    /// Number of repeated file reads replaced by a reference.
    pub(crate) deduped_reads: usize,
    /// Number of leading messages/items protected by the cache boundary.
    pub(crate) protected_messages: usize,
}

/// Serialise a rewritten request only when at least one edit was made and the
/// complete body is smaller in both estimated tokens and bytes.
pub(crate) fn compressed_json(
    original: &str,
    value: &Value,
    edits: Edits,
    chars_per_token: usize,
) -> Option<BodyCompression> {
    if !edits.any() {
        return None;
    }

    let text = serde_json::to_string(value).ok()?;
    let before_tokens = tokens::estimate_with(original, chars_per_token);
    let after_tokens = tokens::estimate_with(&text, chars_per_token);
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
        tool_outputs: edits.tool_outputs,
        pruned_results: edits.pruned_results,
        deduped_reads: edits.deduped_reads,
        protected_messages: edits.protected_messages,
    })
}

/// Apply the same conservative layer-1 compressor used by the CLI.
pub(crate) fn compress_text(text: &mut String, chars_per_token: usize) -> bool {
    let outcome = compress::compress(
        text,
        &Options {
            chars_per_token,
            ..Options::default()
        },
    );
    if outcome.trimmed {
        *text = outcome.text;
        true
    } else {
        false
    }
}
