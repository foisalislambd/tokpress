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
//!
//! The ASCII divisor is configurable (`[estimate] chars_per_token`, env
//! `TOKPRESS_CHARS_PER_TOKEN`, CLI `--chars-per-token`). It defaults to four
//! and is clamped to a conservative range so a typo cannot turn the estimator
//! into nonsense. `tokpress calibrate` can suggest a better divisor from the
//! provider's own usage counts recorded by the proxy.

/// Default number of ASCII characters per estimated token.
pub const DEFAULT_CHARS_PER_TOKEN: usize = 4;

/// Smallest accepted ASCII divisor.
pub const MIN_CHARS_PER_TOKEN: usize = 1;

/// Largest accepted ASCII divisor.
pub const MAX_CHARS_PER_TOKEN: usize = 16;

/// Validate a user-supplied ASCII divisor.
pub fn validate_chars_per_token(value: usize) -> Result<usize, String> {
    if (MIN_CHARS_PER_TOKEN..=MAX_CHARS_PER_TOKEN).contains(&value) {
        Ok(value)
    } else {
        Err(format!(
            "chars/token must be between {MIN_CHARS_PER_TOKEN} and {MAX_CHARS_PER_TOKEN}, got {value}"
        ))
    }
}

/// Parse and validate a user-supplied ASCII divisor.
pub fn parse_chars_per_token(value: &str) -> Result<usize, String> {
    let parsed = value.trim().parse::<usize>().map_err(|_| {
        format!(
            "invalid chars/token `{value}` (expected an integer from {MIN_CHARS_PER_TOKEN} to {MAX_CHARS_PER_TOKEN})"
        )
    })?;
    validate_chars_per_token(parsed)
}

/// Clamp an internal divisor into the supported range.
///
/// Public callers should use [`validate_chars_per_token`]; this exists for
/// values read back from storage where a corrupt line must not panic.
pub fn sanitize_chars_per_token(value: usize) -> usize {
    value.clamp(MIN_CHARS_PER_TOKEN, MAX_CHARS_PER_TOKEN)
}

/// Estimated token count for `text` with the default divisor.
///
/// Empty input costs zero tokens.
pub fn estimate(text: &str) -> usize {
    estimate_with(text, DEFAULT_CHARS_PER_TOKEN)
}

/// Estimated token count for `text` using `chars_per_token` ASCII characters
/// per token.
///
/// A zero divisor is treated as the default so library callers cannot trigger
/// a division by zero. Non-ASCII code points still cost one token each.
pub fn estimate_with(text: &str, chars_per_token: usize) -> usize {
    let divisor = if chars_per_token == 0 {
        DEFAULT_CHARS_PER_TOKEN
    } else {
        chars_per_token
    };
    let mut ascii = 0usize;
    let mut non_ascii = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii += 1;
        } else {
            non_ascii += 1;
        }
    }
    ascii.div_ceil(divisor) + non_ascii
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

/// Measure `text` with the default divisor.
pub fn measure(text: &str) -> Estimate {
    measure_with(text, DEFAULT_CHARS_PER_TOKEN)
}

/// Measure `text` using `chars_per_token` ASCII characters per token.
pub fn measure_with(text: &str, chars_per_token: usize) -> Estimate {
    Estimate {
        tokens: estimate_with(text, chars_per_token),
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

    #[test]
    fn divisor_changes_ascii_cost_but_not_non_ascii() {
        assert_eq!(estimate_with("abcdefgh", 1), 8);
        assert_eq!(estimate_with("abcdefgh", 2), 4);
        assert_eq!(estimate_with("abcdefgh", 4), 2);
        assert_eq!(estimate_with("abcdefgh", 8), 1);
        assert_eq!(estimate_with("abcdefgh", 16), 1);
        // Three CJK characters cost three tokens at every divisor.
        for divisor in [1, 2, 4, 8, 16] {
            assert_eq!(estimate_with("日本語", divisor), 3);
            assert_eq!(
                estimate_with("日本語abcd", divisor),
                3 + 4usize.div_ceil(divisor)
            );
        }
    }

    #[test]
    fn zero_divisor_falls_back_to_the_default_instead_of_panicking() {
        assert_eq!(estimate_with("abcdefgh", 0), 2);
        assert_eq!(measure_with("abcdefgh", 0).tokens, 2);
    }

    #[test]
    fn validation_accepts_the_supported_range_and_rejects_others() {
        for value in MIN_CHARS_PER_TOKEN..=MAX_CHARS_PER_TOKEN {
            assert_eq!(validate_chars_per_token(value), Ok(value));
        }
        assert!(validate_chars_per_token(0)
            .unwrap_err()
            .contains("between 1 and 16"));
        assert!(validate_chars_per_token(17)
            .unwrap_err()
            .contains("between 1 and 16"));
        assert_eq!(parse_chars_per_token(" 8 "), Ok(8));
        assert!(parse_chars_per_token("0").is_err());
        assert!(parse_chars_per_token("abc").is_err());
        assert_eq!(sanitize_chars_per_token(0), MIN_CHARS_PER_TOKEN);
        assert_eq!(sanitize_chars_per_token(99), MAX_CHARS_PER_TOKEN);
    }

    #[test]
    fn measure_with_uses_the_requested_divisor() {
        let m = measure_with("abcdefgh", 2);
        assert_eq!(m.tokens, 4);
        assert_eq!(m.chars, 8);
        assert_eq!(m.bytes, 8);
        assert_eq!(m.lines, 1);
    }
}
