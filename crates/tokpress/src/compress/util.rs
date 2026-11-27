//! Small shared helpers used by the compressors.
//!
//! Everything here operates on UTF-8 text and never slices in the middle of a
//! character.

use std::borrow::Cow;

/// Normalise terminal carriage returns.
///
/// Terminal progress bars overwrite their own line with `\r`. Keeping only the
/// text after the last `\r` preserves the final state (what the user saw) while
/// dropping every intermediate frame. CRLF line endings are normalised to LF.
pub fn normalize_carriage_returns(text: &str) -> Cow<'_, str> {
    if !text.contains('\r') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let line = line.trim_end_matches('\r');
        let visible = match line.rfind('\r') {
            Some(pos) => &line[pos + 1..],
            None => line,
        };
        out.push_str(visible);
    }
    Cow::Owned(out)
}

/// Collapse runs of blank lines into a single blank line.
pub fn collapse_blank_lines(lines: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(lines.len());
    let mut previous_blank = false;
    for line in lines {
        let blank = line.trim().is_empty();
        if blank && previous_blank {
            continue;
        }
        previous_blank = blank;
        out.push(line);
    }
    out
}

/// Collapse runs of identical consecutive lines.
///
/// The first line is kept verbatim and a marker records how many copies were
/// removed, so the information (including repeated failures) is not lost.
pub fn collapse_repeats(lines: Vec<String>, min_run: usize) -> Vec<String> {
    if lines.len() < min_run {
        return lines;
    }
    let mut out = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        let mut end = i + 1;
        while end < lines.len() && lines[end] == lines[i] {
            end += 1;
        }
        let run = end - i;
        if run >= min_run && !lines[i].trim().is_empty() && !must_keep(&lines[i]) {
            out.push(lines[i].clone());
            out.push(omitted(run - 1, "repeated line(s)"));
        } else {
            out.extend(lines[i..end].iter().cloned());
        }
        i = end;
    }
    out
}

/// Standard marker inserted where content was removed.
pub fn omitted(count: usize, what: &str) -> String {
    format!("[tokpress: {count} {what} omitted]")
}

/// Whether a line carries information that must never be dropped by a
/// heuristic: errors, warnings, panics, failures, source locations, stack
/// frames and rustc diagnostic source/caret lines.
pub fn must_keep(line: &str) -> bool {
    is_error_like(line) || is_diagnostic_line(line) || is_stack_frame_line(line)
}

/// Rustc location and source/caret lines (`--> file:line:col`, `N | source`,
/// and `| ^^^`) are meaningful even when they do not contain an error word.
fn is_diagnostic_line(line: &str) -> bool {
    let t = line.trim_start();
    if t.starts_with("-->") {
        return true;
    }
    let Some((number, _)) = t.split_once('|') else {
        return false;
    };
    let number = number.trim();
    number.is_empty() || number.bytes().all(|byte| byte.is_ascii_digit())
}

/// Rust and Python frame headers and their source-location lines carry user
/// code context even when the frame does not contain an error keyword.
fn is_stack_frame_line(line: &str) -> bool {
    let t = line.trim_start();
    if t.starts_with("at ") || (t.starts_with("File \"") && t.contains("\", line ")) {
        return true;
    }
    let Some((number, symbol)) = t.split_once(':') else {
        return false;
    };
    !number.is_empty()
        && number.bytes().all(|byte| byte.is_ascii_digit())
        && (symbol.is_empty() || symbol.starts_with(' '))
}

/// Whether a line carries information that must never be dropped by a
/// heuristic: errors, warnings, panics, failures and similar signals.
pub fn is_error_like(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let t = lower.trim();
    // Test runners use these uppercase markers instead of the words "error"
    // or "failed". Pruning stubs and every compressor must keep them too.
    if t == "fail"
        || t.starts_with("fail\t")
        || t.starts_with("fail ")
        || t.starts_with("--- fail:")
    {
        return true;
    }
    // npm prints its own diagnostic prefixes, including codes such as
    // `ERESOLVE` that contain none of the generic signals.
    if t.starts_with("npm err!") || t.starts_with("npm error") || t.starts_with("npm warn") {
        return true;
    }
    const SIGNALS: &[&str] = &[
        "error",
        "warn",
        "panic",
        "failed",
        "failure",
        "assert",
        "exception",
        "traceback",
        "fatal",
        "denied",
        "cannot",
        "abort",
        "segfault",
        "overflow",
        "✕",
        "×",
    ];
    SIGNALS.iter().any(|signal| lower.contains(signal))
}

/// Turn text into lines, splitting on `\n`.
///
/// A trailing newline therefore yields a final empty element, which keeps the
/// output byte-compatible with the input when lines are simply re-joined.
pub fn lines(text: &str) -> Vec<String> {
    text.split('\n').map(ToOwned::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn normalises_progress_overwrites() {
        assert_eq!(
            normalize_carriage_returns("10%\r50%\r100%\nnext"),
            "100%\nnext"
        );
        assert_eq!(normalize_carriage_returns("a\r\nb\r\n"), "a\nb\n");
        assert_eq!(normalize_carriage_returns("plain\n"), "plain\n");
    }

    #[test]
    fn collapses_blank_line_runs() {
        assert_eq!(
            collapse_blank_lines(owned(&["a", "", "  ", "b", "", ""])),
            owned(&["a", "", "b", ""])
        );
    }

    #[test]
    fn collapses_repeated_identical_lines() {
        let result = collapse_repeats(owned(&["retry", "retry", "retry", "done"]), 3);
        assert_eq!(result.len(), 3);
        assert_eq!(result[0], "retry");
        assert!(result[1].contains("2 repeated line(s) omitted"));
        assert_eq!(result[2], "done");
    }

    #[test]
    fn short_repeat_runs_are_untouched() {
        let input = owned(&["retry", "retry", "done"]);
        assert_eq!(collapse_repeats(input.clone(), 3), input);
    }

    #[test]
    fn blank_runs_are_not_reported_as_repeats() {
        let input = owned(&["a", "", "", "", "b"]);
        assert_eq!(collapse_repeats(input.clone(), 3), input);
    }

    #[test]
    fn critical_lines_are_not_collapsed() {
        for line in [
            "thread 'main' panicked at src/main.rs:1:1",
            " --> src/main.rs:1:1",
            " 1 | let value = wrong;",
            "   |     ^^^^^",
            "   2: demo::main",
            "             at ./src/main.rs:10:5",
            "  File \"/home/dev/app/main.py\", line 10, in <module>",
            "--- FAIL: TestServerStart (0.02s)",
            "FAIL\texample.com/app\t0.05s",
            "  ✕ surfaces timeout error (18 ms)",
        ] {
            let input = owned(&[line, line, line]);
            assert_eq!(collapse_repeats(input.clone(), 3), input, "{line}");
        }
    }

    #[test]
    fn error_detection_is_case_insensitive() {
        assert!(is_error_like("error: nope"));
        assert!(is_error_like("thread 'main' PANICKED"));
        assert!(is_error_like("test result: FAILED"));
        assert!(is_error_like("FAIL\texample.com/app\t0.05s"));
        assert!(is_error_like("--- FAIL: TestServerStart (0.02s)"));
        assert!(is_error_like("  ✕ surfaces timeout error"));
        assert!(!is_error_like("Compiling serde v1.0.0"));
    }

    #[test]
    fn package_manager_diagnostics_are_protected() {
        for line in [
            "npm ERR! code ERESOLVE",
            "npm error code ERESOLVE",
            "npm WARN optional SKIPPING OPTIONAL DEPENDENCY: fsevents@2.3.3",
            "npm warn deprecated inflight@1.0.6",
            "WARN: peer dependency missing",
            "warning \"vite@5.4.0\" has unmet peer dependency",
        ] {
            assert!(is_error_like(line), "{line}");
        }
        assert!(!is_error_like(
            "npm http fetch GET 200 https://registry.npmjs.org/a"
        ));
    }
}
