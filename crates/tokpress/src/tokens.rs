//! Approximate token counting.
//!
//! `tokpress` deliberately does not bundle a model-specific tokenizer: those
//! are large, change often, and would pull a heavy dependency into a tool whose
//! whole point is staying small. Instead we use a deterministic, documented
//! heuristic:
//!
//! * ASCII text costs roughly one token per four characters. This is the
//!   common rule of thumb for English prose and source code.
//! * Every non-ASCII code point counts as one token. CJK text usually costs
//!   1–2 tokens per character, so this side is intentionally pessimistic.
//!
//! The estimate is typically within ±25% on mixed English/code text. It is
//! stable across runs and good enough for comparing before/after sizes; an
//! exact tokenizer can be added later without changing the CLI format.

/// Estimated token count for `text`.
///
/// Empty input costs zero tokens.
pub fn estimate(text: &str) -> usize {
    let mut ascii = 0usize;
    let mut non_ascii = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii += 1;
        } else {
            non_ascii += 1;
        }
    }
    ascii.div_ceil(4) + non_ascii
}

/// Full measurement of a piece of text: estimated tokens plus raw sizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Estimate {
    /// Estimated token count.
    pub tokens: usize,
    /// Number of Unicode scalar values.
    pub chars: usize,
    /// Number of bytes in the UTF-8 encoding.
    pub bytes: usize,
    /// Number of lines (`text.lines().count()`).
    pub lines: usize,
}

/// Measure `text`.
pub fn measure(text: &str) -> Estimate {
    Estimate {
        tokens: estimate(text),
        chars: text.chars().count(),
        bytes: text.len(),
        lines: text.lines().count(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_text_is_zero_tokens() {
        assert_eq!(estimate(""), 0);
        assert_eq!(measure(""), Estimate::default());
    }

    #[test]
    fn ascii_is_roughly_four_chars_per_token() {
        assert_eq!(estimate("abcd"), 1);
        assert_eq!(estimate("abcde"), 2);
        assert_eq!(estimate("hello world"), 3);
    }

    #[test]
    fn non_ascii_counts_per_code_point() {
        // Three CJK characters plus two ASCII characters.
        assert_eq!(estimate("日本語ab"), 4);
    }

    #[test]
    fn measure_reports_sizes() {
        let m = measure("hello\nworld\n");
        assert_eq!(m.bytes, 12);
        assert_eq!(m.chars, 12);
        assert_eq!(m.lines, 2);
        assert_eq!(m.tokens, 3);
    }
}
