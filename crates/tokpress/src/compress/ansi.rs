//! ANSI escape-sequence stripping.
//!
//! Only complete, well-formed escape sequences are removed. Malformed input is
//! copied through rather than truncated, because losing the rest of a log is
//! worse than leaving one control sequence behind.

use std::borrow::Cow;

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;

/// Remove ANSI/VT escape sequences from `text`.
pub fn strip(text: &str) -> Cow<'_, str> {
    let bytes = text.as_bytes();
    if !bytes.contains(&ESC) {
        return Cow::Borrowed(text);
    }

    let mut out = String::with_capacity(text.len());
    let mut copied = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != ESC {
            i += 1;
            continue;
        }
        out.push_str(&text[copied..i]);
        match escape_end(bytes, i) {
            Some(end) => {
                i = end;
                copied = end;
            }
            None => {
                // Keep the malformed sequence verbatim and resume searching
                // just after this ESC so later valid sequences still strip.
                copied = i;
                i += 1;
            }
        }
    }
    out.push_str(&text[copied..]);
    Cow::Owned(out)
}

/// If `start` begins a complete escape sequence, return the index one past its
/// end. Return `None` for an incomplete or malformed sequence.
fn escape_end(bytes: &[u8], start: usize) -> Option<usize> {
    debug_assert_eq!(bytes[start], ESC);
    let mut i = start + 1;
    if i >= bytes.len() {
        return None;
    }
    match bytes[i] {
        b'[' => {
            // CSI: parameters and intermediates are 0x20..=0x3f, then one
            // final byte 0x40..=0x7e.
            i += 1;
            loop {
                let byte = *bytes.get(i)?;
                if (0x40..=0x7e).contains(&byte) {
                    return Some(i + 1);
                }
                if !(0x20..=0x3f).contains(&byte) {
                    return None;
                }
                i += 1;
            }
        }
        b']' | b'P' | b'^' | b'_' => {
            // OSC / DCS / PM / APC: terminated by BEL or ST (ESC \).
            i += 1;
            while let Some(&byte) = bytes.get(i) {
                if byte == BEL {
                    return Some(i + 1);
                }
                if byte == ESC {
                    if bytes.get(i + 1) == Some(&b'\\') {
                        return Some(i + 2);
                    }
                    return None;
                }
                i += 1;
            }
            None
        }
        _ => {
            // Two-byte escape such as ESC ( or ESC =. Skip ESC plus one whole
            // character so we never land inside a UTF-8 sequence.
            let ch = text_char_at(bytes, i)?;
            Some(i + ch.len_utf8())
        }
    }
}

fn text_char_at(bytes: &[u8], index: usize) -> Option<char> {
    let text = std::str::from_utf8(&bytes[index..]).ok()?;
    text.chars().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_is_borrowed_unchanged() {
        assert!(matches!(strip("plain text"), Cow::Borrowed(_)));
        assert_eq!(strip("plain text"), "plain text");
    }

    #[test]
    fn strips_colour_codes() {
        assert_eq!(
            strip("\x1b[31merror\x1b[0m: broken \x1b[1;33mwarn\x1b[0m"),
            "error: broken warn"
        );
    }

    #[test]
    fn strips_osc_hyperlink() {
        let input = "\x1b]8;;https://example.com\x07link\x1b]8;;\x07";
        assert_eq!(strip(input), "link");
    }

    #[test]
    fn keeps_text_after_malformed_escape() {
        // ESC followed by a normal character is treated as a 2-byte escape;
        // everything after it still survives.
        assert_eq!(strip("\x1bXstill here"), "still here");
        assert_eq!(strip("before\x1b[31m after"), "before after");
    }

    #[test]
    fn malformed_csi_does_not_swallow_text() {
        // No CSI final byte: the escape stays, but no normal text is lost.
        let out = strip("before\x1b[日本語 after");
        assert!(out.contains("before"), "{out:?}");
        assert!(out.contains("日本語 after"), "{out:?}");
    }

    #[test]
    fn unterminated_osc_does_not_swallow_text() {
        let out = strip("before\x1b]8;;unterminated text");
        assert!(out.contains("before"), "{out:?}");
        assert!(out.contains("unterminated text"), "{out:?}");
    }

    #[test]
    fn handles_multibyte_text() {
        assert_eq!(strip("\x1b[32m日本語\x1b[0m ok"), "日本語 ok");
    }
}
