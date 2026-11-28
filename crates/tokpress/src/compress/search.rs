//! Compressor for `grep` / `ripgrep` search results.
//!
//! Search output repeats the same file path on every matching line:
//!
//! ```text
//! src/api.rs:12:use crate::client::Client;
//! src/api.rs:28:pub fn fetch_user(id: u64) -> ApiResult<User> {
//! ```
//!
//! Consecutive matches from the same file are regrouped under one path header,
//! keeping every line number and every byte of match content:
//!
//! ```text
//! src/api.rs:
//! 12:use crate::client::Client;
//! 28:pub fn fetch_user(id: u64) -> ApiResult<User> {
//! ```
//!
//! This is information-preserving: no match is dropped and the path is still
//! present in the output. Lines that carry diagnostics (`error`, `warning`,
//! panic, failure, `file:line` locations, stack frames) are left completely
//! verbatim, so a search for `error` still keeps full `path:line:` strings.
//! A group is only regrouped when the result is smaller in both estimated
//! tokens and bytes; otherwise the original lines are kept.

use super::{util, Options};
use crate::tokens;

/// A parsed `path:line:...` match line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MatchLine<'a> {
    /// The file path before the line number.
    path: &'a str,
    /// The line number and everything after it, e.g. `12:fn main() {`.
    tail: &'a str,
}

/// Compress search results using the selected lossy filters.
pub fn compress_with_options(text: &str, options: &Options) -> String {
    // Regrouping is information-preserving and has no independent lossy
    // switch. The estimator divisor still affects the never-grow check.
    let normalized = util::normalize_carriage_returns(text);
    let lines = util::lines(&normalized);
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut i = 0usize;

    while i < lines.len() {
        let Some(first) = parse_match(&lines[i]) else {
            out.push(lines[i].clone());
            i += 1;
            continue;
        };

        let path = first.path;
        let start = i;
        while i < lines.len() {
            match parse_match(&lines[i]) {
                Some(next) if next.path == path => i += 1,
                _ => break,
            }
        }

        emit_group(&mut out, path, &lines[start..i], options.chars_per_token);
    }

    out.join("\n")
}

/// Heuristic detection of search results.
///
/// A single `path:line:` line is common in ordinary logs, so detection needs
/// several match lines, at least two distinct path-like files, and two
/// consecutive matches from the same file. Diagnostic lines are not counted
/// (they are left verbatim by the compressor anyway).
pub fn looks_like(text: &str) -> bool {
    let mut matches = 0usize;
    let mut paths: Vec<&str> = Vec::new();
    let mut previous: Option<&str> = None;
    let mut consecutive = false;

    for line in text.lines().take(4000) {
        match parse_match(line) {
            Some(parsed) if is_path_like(parsed.path) && !util::must_keep(line) => {
                matches += 1;
                if !paths.contains(&parsed.path) {
                    paths.push(parsed.path);
                }
                if previous == Some(parsed.path) {
                    consecutive = true;
                }
                previous = Some(parsed.path);
            }
            _ => {
                if !line.trim().is_empty() {
                    previous = None;
                }
            }
        }
    }

    matches >= 3 && paths.len() >= 2 && consecutive
}

/// Parse `path:line:content` or `path:line:column:content`.
///
/// Context lines from `grep -C` use `path-line-content`; they are deliberately
/// not parsed here and therefore stay verbatim, acting as group boundaries.
fn parse_match(line: &str) -> Option<MatchLine<'_>> {
    // ISO-8601 timestamps contain the same `HH:MM:SS` colon pattern as a search
    // match (`2026-11-27T12:00:00Z`). They are log data, not file locations:
    // regrouping them would rewrite the timestamp, so leave the whole line be.
    if starts_with_iso_date(line) {
        return None;
    }

    let bytes = line.as_bytes();
    let mut start = 0usize;
    // Do not mistake a Windows drive-letter colon for the path/line separator.
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        start = 2;
    }

    for (offset, ch) in line[start..].char_indices() {
        if ch != ':' {
            continue;
        }
        let colon = start + offset;
        let path = &line[..colon];
        if path.is_empty() || path.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        let rest = &line[colon + 1..];
        let digits = rest
            .find(|ch: char| !ch.is_ascii_digit())
            .unwrap_or(rest.len());
        if digits == 0 {
            continue;
        }
        // A match line has a second `:` after the line number. This also
        // rejects `path-line-content` context lines and timestamps.
        if !rest[digits..].starts_with(':') {
            continue;
        }
        return Some(MatchLine { path, tail: rest });
    }
    None
}

/// Whether `text` begins with a calendar date (`YYYY-MM-DD`) followed by a
/// time separator. Used to keep log timestamps from being parsed as paths.
fn starts_with_iso_date(text: &str) -> bool {
    let b = text.as_bytes();
    if b.len() < 10 {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| b[range].iter().all(u8::is_ascii_digit);
    if !(digits(0..4) && b[4] == b'-' && digits(5..7) && b[7] == b'-' && digits(8..10)) {
        return false;
    }
    match b.get(10) {
        None => true,
        Some(separator) => matches!(separator, b'T' | b' ' | b':'),
    }
}

/// Whether `path` looks like a real file path rather than a timestamp or an
/// arbitrary prefix. Used only for auto-detection; `--kind search` still
/// compresses any parseable match line.
fn is_path_like(path: &str) -> bool {
    !path.is_empty()
        && !path.chars().any(char::is_whitespace)
        && !path.bytes().all(|byte| byte.is_ascii_digit())
        && (path.contains('/') || path.contains('\\') || path.contains('.'))
        && (!path.contains(':') || is_windows_drive_path(path))
}

fn is_windows_drive_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

/// Emit one run of consecutive matches from the same file.
///
/// Diagnostic lines inside the run are emitted verbatim (with their full
/// `path:line:` prefix) and split the run, so error locations are never
/// reformatted. Each ordinary sub-run is regrouped only if that is smaller.
fn emit_group(out: &mut Vec<String>, path: &str, group: &[String], chars_per_token: usize) {
    let mut run_start = 0usize;
    for index in 0..=group.len() {
        let boundary = index == group.len() || util::must_keep(&group[index]);
        if !boundary {
            continue;
        }
        if run_start < index {
            emit_run(out, path, &group[run_start..index], chars_per_token);
        }
        if index < group.len() {
            out.push(group[index].clone());
        }
        run_start = index + 1;
    }
}

fn emit_run(out: &mut Vec<String>, path: &str, run: &[String], chars_per_token: usize) {
    if run.len() < 2 {
        out.extend(run.iter().cloned());
        return;
    }

    let original = run.join("\n");
    let mut candidate_lines = Vec::with_capacity(run.len() + 1);
    candidate_lines.push(format!("{path}:"));
    for line in run {
        match parse_match(line) {
            Some(parsed) => candidate_lines.push(parsed.tail.to_string()),
            None => {
                // Defensive: never reformat a line we cannot parse.
                out.extend(run.iter().cloned());
                return;
            }
        }
    }
    let candidate = candidate_lines.join("\n");

    if tokens::estimate_with(&candidate, chars_per_token)
        < tokens::estimate_with(&original, chars_per_token)
        && candidate.len() < original.len()
    {
        out.extend(candidate_lines);
    } else {
        out.extend(run.iter().cloned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREP: &str = include_str!("../../tests/fixtures/grep_output.txt");

    #[test]
    fn detects_real_search_output() {
        assert!(looks_like(GREP));
        assert!(!looks_like("INFO src/api.rs:12: started\n"));
        assert!(!looks_like(
            "src/api.rs:12: started\nsrc/api.rs:13: ready\n"
        ));
        assert!(!looks_like(
            "2026-11-27T12:00:00Z INFO ready\n2026-11-27T12:00:01Z INFO done\n"
        ));
        assert!(!looks_like("error: src/api.rs:12: broken\n"));
    }

    #[test]
    fn groups_matches_by_file_and_keeps_every_line_number() {
        let out = compress_with_options(GREP, &Options::default());
        assert!(out.contains("src/api.rs:"));
        assert!(out.contains("12:use crate::client::Client;"));
        assert!(out.contains("28:pub fn fetch_user(id: u64) -> ApiResult<User> {"));
        assert!(out.contains("src/client.rs:"));
        assert!(out.contains("7:pub struct Client {"));
        assert!(out.contains("26:}"));
        assert!(out.contains("src/tests/api_test.rs:"));
        assert!(out.contains("53:fn retries_are_bounded() {"));
        assert!(out.contains("56:}"));
        assert!(out.len() < GREP.len());
    }

    #[test]
    fn diagnostic_matches_keep_their_full_path_and_line() {
        let out = compress_with_options(GREP, &Options::default());
        assert!(out.contains("src/tests/api_test.rs:45:fn timeout_surfaces_error() {"));
        assert!(
            out.contains("src/tests/api_test.rs:46:    let error = fetch_user(7).unwrap_err();")
        );
        assert!(out.contains(
            "src/tests/api_test.rs:47:    assert!(error.to_string().contains(\"timeout\"));"
        ));
    }

    #[test]
    fn single_match_files_are_left_verbatim() {
        let input = "src/one.rs:1:first\nsrc/two.rs:2:second\nsrc/two.rs:3:third\n";
        let out = compress_with_options(input, &Options::default());
        assert!(out.contains("src/one.rs:1:first"));
        assert!(out.contains("src/two.rs:"));
        assert!(out.contains("2:second"));
    }

    #[test]
    fn columns_and_windows_paths_are_preserved() {
        let input = "C:\\src\\a.rs:10:5:fn main() {\nC:\\src\\a.rs:11:5:    run();\n";
        let out = compress_with_options(input, &Options::default());
        assert!(out.contains("C:\\src\\a.rs:"));
        assert!(out.contains("10:5:fn main() {"));
        assert!(out.contains("11:5:    run();"));
    }

    #[test]
    fn context_lines_are_not_reformatted() {
        let input =
            "src/a.rs:12:match\nsrc/a.rs-13-context\nsrc/a.rs-14-context\nsrc/a.rs:15:match\n";
        let out = compress_with_options(input, &Options::default());
        assert!(out.contains("src/a.rs-13-context"));
        assert!(out.contains("src/a.rs-14-context"));
    }

    #[test]
    fn unknown_text_is_returned_unchanged() {
        let input = "hello\nworld\n";
        assert_eq!(compress_with_options(input, &Options::default()), input);
    }

    #[test]
    fn timestamps_are_not_parsed_as_paths() {
        let input = "2026-11-27T12:00:00Z ready\n2026-11-27T12:00:01Z done\n";
        assert_eq!(compress_with_options(input, &Options::default()), input);
        let space_separated =
            "2026-11-27 12:00:00,123 INFO ready\n2026-11-27 12:00:01,456 INFO done\n";
        assert_eq!(
            compress_with_options(space_separated, &Options::default()),
            space_separated
        );
    }

    #[test]
    fn date_named_directories_are_still_real_paths() {
        let input = "2026-11-27/reports/a.txt:12:found\n2026-11-27/reports/a.txt:13:kept\n";
        let out = compress_with_options(input, &Options::default());
        assert!(out.contains("2026-11-27/reports/a.txt:"));
        assert!(out.contains("12:found"));
        assert!(out.contains("13:kept"));
    }

    #[test]
    fn every_match_and_non_match_line_is_preserved() {
        assert!(looks_like(GREP));
        let out = compress_with_options(GREP, &Options::default());
        for line in GREP.lines() {
            if let Some(parsed) = parse_match(line) {
                // Regrouping may remove the repeated path, never the line
                // number or any byte of the matched content.
                assert!(out.contains(parsed.tail), "lost match tail: {line}");
            } else {
                assert!(out.contains(line), "lost non-match line: {line}");
            }
        }
        // Diagnostic matches keep their complete original line.
        assert!(
            out.contains("src/tests/api_test.rs:46:    let error = fetch_user(7).unwrap_err();")
        );
        assert!(out.contains("grep: src/generated.rs: Permission denied"));
        assert!(out.contains("Binary file src/assets/logo.png matches"));
    }

    #[test]
    fn source_lines_with_colons_are_preserved() {
        let input =
            "src/a.rs:10:let pair: (u32, u32) = (1, 2);\nsrc/a.rs:11:println!(\"{pair:?}\");\n";
        let out = compress_with_options(input, &Options::default());
        assert!(out.contains("10:let pair: (u32, u32) = (1, 2);"));
        assert!(out.contains("11:println!(\"{pair:?}\");"));
    }

    #[test]
    fn crlf_search_output_is_normalized_before_grouping() {
        let input = "src/a.rs:1:first\r\nsrc/a.rs:2:second\r\n";
        let out = compress_with_options(input, &Options::default());
        assert!(!out.contains('\r'));
        assert!(out.contains("src/a.rs:"));
        assert!(out.contains("1:first"));
        assert!(out.contains("2:second"));
    }

    #[test]
    fn fixture_never_grows_in_tokens_or_bytes() {
        let out = compress_with_options(GREP, &Options::default());
        assert!(tokens::estimate(&out) < tokens::estimate(GREP));
        assert!(out.len() < GREP.len());
        let empty = "";
        assert_eq!(compress_with_options(empty, &Options::default()), empty);
    }
}
