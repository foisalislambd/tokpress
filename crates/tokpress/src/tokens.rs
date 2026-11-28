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
//! stable across runs and good enough for comparing before/after sizes.
//! `tokpress count` can optionally delegate to a local exact-tokenizer command
//! (see [`crate::tokenizer`]) without changing the CLI output format; `trim`
//! and the proxy intentionally keep this in-process heuristic.
//!
//! The ASCII divisor is configurable (`[estimate] chars_per_token`, env
//! `TOKPRESS_CHARS_PER_TOKEN`, CLI `--chars-per-token`). It defaults to four
//! and is clamped to a conservative range so a typo cannot turn the estimator
//! into nonsense. `tokpress calibrate` can suggest a better divisor from the
//! provider's own usage counts recorded by the proxy, globally or per
//! provider/model profile (`[estimate.profiles]`, written by
//! `tokpress calibrate --by-profile --apply`).

use std::collections::BTreeMap;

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

/// Largest accepted provider or model label, in bytes.
pub const MAX_PROFILE_LABEL_BYTES: usize = 128;

/// Normalise a provider or model label for storage and profile matching.
///
/// Labels come from route names and request JSON, never from prompts. They are
/// lower-cased and restricted to characters that appear in real provider and
/// model identifiers; anything else is rejected rather than stored. An empty
/// or over-long label is ignored.
pub fn sanitize_profile_label(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_PROFILE_LABEL_BYTES {
        return None;
    }
    if !trimmed.chars().all(|ch| {
        ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/' | ':' | '@' | '+')
    }) {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

/// The grouping label for one provider/model pair.
///
/// `provider/model` when both are known, `provider` alone when the request did
/// not name a model. Entries with no provider are not grouped.
pub fn profile_label(provider: Option<&str>, model: Option<&str>) -> Option<String> {
    let provider = provider.and_then(sanitize_profile_label)?;
    match model.and_then(sanitize_profile_label) {
        Some(model) => Some(format!("{provider}/{model}")),
        None => Some(provider),
    }
}

/// Split a configured profile key into its provider and model patterns.
///
/// Accepted forms are `provider/model` (exact), `provider/*` (provider-wide)
/// and `*/model` (model-wide). Both parts must be non-empty and must not be
/// `*` at the same time. The result is lower-cased.
pub fn parse_profile_key(raw: &str) -> Result<(String, String), String> {
    let key = raw.trim();
    let Some((provider, model)) = key.split_once('/') else {
        return Err(format!(
            "profile key `{raw}` must be `provider/model`, `provider/*` or `*/model`"
        ));
    };
    if provider.is_empty() || model.is_empty() {
        return Err(format!(
            "profile key `{raw}` must have a non-empty provider and model"
        ));
    }
    if provider == "*" && model == "*" {
        return Err(format!("profile key `{raw}` cannot be `*/*`"));
    }
    let valid = |part: &str| {
        part == "*"
            || (part.len() <= MAX_PROFILE_LABEL_BYTES
                && part.chars().all(|ch| {
                    ch.is_ascii_alphanumeric()
                        || matches!(ch, '-' | '_' | '.' | ':' | '@' | '+' | '/')
                }))
    };
    if !valid(provider) || !valid(model) {
        return Err(format!(
            "profile key `{raw}` contains unsupported characters (use letters, digits and - _ . : @ + / *)"
        ));
    }
    Ok((provider.to_ascii_lowercase(), model.to_ascii_lowercase()))
}

/// Divisor to use for a request, honouring configured profiles.
///
/// Precedence is exact `provider/model` > `provider/*` > `*/model` > the
/// global divisor. Values are clamped so a corrupt map cannot panic.
pub fn resolve_profile_divisor(
    profiles: &BTreeMap<String, usize>,
    global: usize,
    provider: Option<&str>,
    model: Option<&str>,
) -> usize {
    let provider = provider.and_then(sanitize_profile_label);
    let model = model.and_then(sanitize_profile_label);
    let lookup = |key: String| profiles.get(&key).copied();
    provider
        .as_deref()
        .zip(model.as_deref())
        .and_then(|(provider, model)| lookup(format!("{provider}/{model}")))
        .or_else(|| {
            provider
                .as_deref()
                .and_then(|provider| lookup(format!("{provider}/*")))
        })
        .or_else(|| {
            model
                .as_deref()
                .and_then(|model| lookup(format!("*/{model}")))
        })
        .unwrap_or(global)
        .clamp(MIN_CHARS_PER_TOKEN, MAX_CHARS_PER_TOKEN)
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

    #[test]
    fn profile_labels_are_sanitized_and_lower_cased() {
        assert_eq!(
            sanitize_profile_label("  OpenAI/GPT-4o  "),
            Some("openai/gpt-4o".to_string())
        );
        assert_eq!(
            sanitize_profile_label("anthropic/claude-3.5-sonnet"),
            Some("anthropic/claude-3.5-sonnet".to_string())
        );
        assert_eq!(
            sanitize_profile_label("api.openai.com"),
            Some("api.openai.com".to_string())
        );
        assert_eq!(sanitize_profile_label("  "), None);
        assert_eq!(sanitize_profile_label("bad label"), None);
        assert_eq!(sanitize_profile_label("key=value"), None);
        assert_eq!(sanitize_profile_label(&"a".repeat(129)), None);

        assert_eq!(
            profile_label(Some("OpenAI"), Some("GPT-4o")),
            Some("openai/gpt-4o".to_string())
        );
        assert_eq!(
            profile_label(Some("openai"), None),
            Some("openai".to_string())
        );
        assert_eq!(profile_label(None, Some("gpt-4o")), None);
    }

    #[test]
    fn profile_keys_accept_exact_provider_and_model_patterns() {
        assert_eq!(
            parse_profile_key("OpenAI/GPT-4o"),
            Ok(("openai".to_string(), "gpt-4o".to_string()))
        );
        assert_eq!(
            parse_profile_key("openrouter/*"),
            Ok(("openrouter".to_string(), "*".to_string()))
        );
        assert_eq!(
            parse_profile_key("*/anthropic/claude-3.5-sonnet"),
            Ok(("*".to_string(), "anthropic/claude-3.5-sonnet".to_string()))
        );
        for bad in [
            "",
            "openai",
            "/gpt-4o",
            "openai/",
            "*/*",
            "bad key/x",
            "openai/gpt 4",
        ] {
            assert!(parse_profile_key(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn profile_resolution_prefers_the_most_specific_match() {
        let mut profiles = BTreeMap::new();
        profiles.insert("openai/gpt-4o".to_string(), 5);
        profiles.insert("openai/*".to_string(), 6);
        profiles.insert("*/gpt-4o-mini".to_string(), 7);
        profiles.insert("*/claude-3".to_string(), 8);
        profiles.insert("anthropic/*".to_string(), 9);

        assert_eq!(
            resolve_profile_divisor(&profiles, 4, Some("openai"), Some("gpt-4o")),
            5
        );
        assert_eq!(
            resolve_profile_divisor(&profiles, 4, Some("openai"), Some("gpt-4o-mini")),
            6
        );
        assert_eq!(
            resolve_profile_divisor(&profiles, 4, Some("other"), Some("gpt-4o-mini")),
            7
        );
        assert_eq!(
            resolve_profile_divisor(&profiles, 4, Some("other"), Some("claude-3")),
            8
        );
        assert_eq!(
            resolve_profile_divisor(&profiles, 4, Some("anthropic"), Some("unknown")),
            9
        );
        assert_eq!(resolve_profile_divisor(&profiles, 4, None, None), 4);
        assert_eq!(
            resolve_profile_divisor(&profiles, 4, Some("bad label"), Some("gpt-4o")),
            4
        );
        // Stored values are clamped instead of trusted blindly.
        profiles.insert("x/y".to_string(), 0);
        assert_eq!(
            resolve_profile_divisor(&profiles, 4, Some("x"), Some("y")),
            MIN_CHARS_PER_TOKEN
        );
    }
}
