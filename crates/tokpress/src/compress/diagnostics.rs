//! Compressor for compiler and linter diagnostics.
//!
//! TypeScript (`tsc --pretty`), ESLint's stylish formatter, Ruff and mypy print
//! a diagnostic header followed, for some tools, by a source excerpt. The
//! excerpt is useful on a terminal but repeats the location that is already in
//! the header. This compressor removes only those excerpt lines (and the
//! gutter around them); every diagnostic header, message, note, help line,
//! `file:line` location and summary is kept verbatim.
//!
//! Detection is deliberately narrow: a generic application log that happens to
//! contain the word "error" is never reclassified. A real header plus either
//! source-excerpt lines or a known tool summary is required.

use super::util;
use super::Options;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Block {
    None,
    Tsc,
    Ruff,
    Other,
}

/// Whether `text` looks like compiler/linter diagnostics rather than a generic
/// log. At least one real diagnostic header is required; one header alone is
/// not enough unless the excerpt itself is present.
pub fn looks_like(text: &str) -> bool {
    let mut headers = 0usize;
    let mut excerpts = 0usize;
    let mut summary = false;
    for line in text.lines() {
        if diagnostic_header(line).is_some() {
            headers += 1;
        }
        if is_tsc_context(line) || is_ruff_context(line) {
            excerpts += 1;
        }
        if is_tool_summary(line) {
            summary = true;
        }
    }
    (headers >= 2 && (excerpts > 0 || summary)) || (headers >= 1 && excerpts >= 2)
}

/// Compress a diagnostics report. Only source excerpts are removed, and only
/// when `options.drop_diagnostic_context` is enabled.
pub fn compress_with_options(text: &str, options: &Options) -> String {
    let normalized = util::normalize_carriage_returns(text);
    let mut out: Vec<String> = Vec::new();
    let mut omitted = 0usize;
    let mut block = Block::None;

    for line in normalized.split('\n') {
        if let Some(kind) = diagnostic_header(line) {
            block = kind;
            out.push(line.to_string());
            continue;
        }
        if is_tool_summary(line) {
            block = Block::None;
            out.push(line.to_string());
            continue;
        }
        if line.trim().is_empty() {
            // tsc prints a blank line between the header and its excerpt.
            out.push(String::new());
            continue;
        }

        let droppable = options.drop_diagnostic_context
            && match block {
                Block::Tsc => is_tsc_context(line),
                Block::Ruff => is_ruff_context(line),
                Block::Other | Block::None => false,
            };
        if droppable && !util::is_error_like(line) {
            omitted += 1;
            continue;
        }

        if !droppable {
            block = Block::None;
        }
        out.push(line.to_string());
    }

    if omitted > 0 {
        out.insert(0, util::omitted(omitted, "diagnostic context line(s)"));
    }
    let out = util::collapse_blank_lines(out);
    let out = if options.collapse_repeats {
        util::collapse_repeats(out, 3)
    } else {
        out
    };
    out.join("\n")
}

fn diagnostic_header(line: &str) -> Option<Block> {
    if is_tsc_header(line) {
        Some(Block::Tsc)
    } else if is_ruff_header(line) {
        Some(Block::Ruff)
    } else if is_mypy_header(line) || is_eslint_diagnostic(line) {
        Some(Block::Other)
    } else {
        None
    }
}

fn is_tsc_header(line: &str) -> bool {
    for marker in ["error TS", "warning TS"] {
        if let Some(pos) = line.find(marker) {
            let rest = &line[pos + marker.len()..];
            if rest.starts_with(|ch: char| ch.is_ascii_digit()) {
                return true;
            }
        }
    }
    false
}

/// Ruff's `path:line:column: CODE message` header. `rsplitn` keeps Windows
/// drive letters inside the path intact.
fn is_ruff_header(line: &str) -> bool {
    let mut parts = line.rsplitn(4, ':');
    let Some(message) = parts.next() else {
        return false;
    };
    let Some(column) = parts.next() else {
        return false;
    };
    let Some(number) = parts.next() else {
        return false;
    };
    let Some(path) = parts.next() else {
        return false;
    };
    if path.trim().is_empty() || !all_digits(number) || !all_digits(column) {
        return false;
    }
    let message = message.trim_start();
    let code_len = message
        .bytes()
        .take_while(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
        .count();
    code_len >= 2
        && message[..code_len]
            .bytes()
            .any(|byte| byte.is_ascii_uppercase())
        && message[code_len..].starts_with(char::is_whitespace)
}

/// mypy's `path:line: error: message` (and optional column) headers.
fn is_mypy_header(line: &str) -> bool {
    for marker in [": error: ", ": warning: ", ": note: "] {
        if let Some(pos) = line.find(marker) {
            let location = &line[..pos];
            if location.ends_with(|ch: char| ch.is_ascii_digit()) && location.contains(':') {
                return true;
            }
        }
    }
    false
}

/// ESLint stylish rows: `  12:7  error  message  rule-name`.
fn is_eslint_diagnostic(line: &str) -> bool {
    let trimmed = line.trim_start();
    let Some((number, rest)) = trimmed.split_once(':') else {
        return false;
    };
    if !all_digits(number) {
        return false;
    }
    let column = rest
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if column == 0 {
        return false;
    }
    let rest = rest[column..].trim_start();
    rest.starts_with("error ")
        || rest.starts_with("warning ")
        || rest == "error"
        || rest == "warning"
}

fn is_tool_summary(line: &str) -> bool {
    let lower = line.trim().to_ascii_lowercase();
    (lower.starts_with("found ") && lower.contains("error")) || lower.contains("problems (")
}

/// A TypeScript pretty-printed source line (`12   const port = ...`) or caret
/// underline (`         ~~~~`).
fn is_tsc_context(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed
        .bytes()
        .all(|byte| matches!(byte, b'~' | b'^' | b' '))
    {
        return true;
    }
    let digits = trimmed
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if digits == 0 {
        return false;
    }
    let rest = &trimmed[digits..];
    rest.starts_with(' ') || rest.starts_with('\t')
}

/// Ruff's gutter/source/caret lines (`  |`, `12 | import os`, `   |     ^^`).
fn is_ruff_context(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.is_empty() {
        return false;
    }
    let Some((number, _)) = trimmed.split_once('|') else {
        return false;
    };
    let number = number.trim();
    number.is_empty() || all_digits(number)
}

fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TSC: &str = include_str!("../../tests/fixtures/tsc_output.txt");
    const RUFF: &str = include_str!("../../tests/fixtures/ruff_output.txt");
    const ESLINT: &str = include_str!("../../tests/fixtures/eslint_output.txt");
    const MYPY: &str = include_str!("../../tests/fixtures/mypy_output.txt");

    fn compress(text: &str) -> String {
        compress_with_options(text, &Options::default())
    }

    #[test]
    fn detects_the_four_supported_tools() {
        assert!(looks_like(TSC));
        assert!(looks_like(RUFF));
        assert!(looks_like(ESLINT));
        assert!(looks_like(MYPY));
        assert!(!looks_like(
            "INFO starting server\nINFO listening on 8080\n"
        ));
        assert!(!looks_like("error: one failure\n"));
        assert!(!looks_like(
            "the log mentions error TS2322 but has no diagnostic report\n"
        ));
    }

    #[test]
    fn tsc_excerpts_are_removed_but_every_diagnostic_survives() {
        let out = compress(TSC);
        assert!(out.len() < TSC.len());
        assert!(out.contains("[tokpress: 8 diagnostic context line(s) omitted]"));
        for line in [
            "src/app.ts:12:7 - error TS2322: Type 'string' is not assignable to type 'number'.",
            "src/app.ts:20:15 - error TS2304: Cannot find name 'fetchUser'.",
            "src/server.ts:8:3 - error TS2769: No overload matches this call.",
            "src/server.ts:14:11 - error TS7006: Parameter 'req' implicitly has an 'any' type.",
            "Found 4 errors in 2 files.",
        ] {
            assert!(out.contains(line), "lost diagnostic line: {line}");
        }
        assert!(!out.contains("const port: number = process.env.PORT;"));
        assert!(!out.contains("const user = fetchUser(42);"));
        assert!(!out.contains("function handle(req, res)"));
    }

    #[test]
    fn ruff_excerpts_are_removed_but_messages_help_and_summary_survive() {
        let out = compress(RUFF);
        assert!(out.len() < RUFF.len());
        assert!(out.contains("[tokpress: 14 diagnostic context line(s) omitted]"));
        for line in [
            "src/app.py:1:8: F401 [*] `os` imported but unused",
            "src/app.py:12:5: F841 Local variable `result` is assigned to but never used",
            "src/server.py:7:1: E402 Module level import not at top of file",
            "src/server.py:18:9: B008 Do not perform function call `open` in argument defaults",
            "  = help: Remove unused import: `os`",
            "Found 4 errors.",
            "[*] 2 fixable with the `--fix` option.",
        ] {
            assert!(out.contains(line), "lost diagnostic line: {line}");
        }
        assert!(!out.contains("import os"));
        assert!(!out.contains("result = load_config()"));
        assert!(!out.contains("def load(path=open"));
    }

    #[test]
    fn eslint_and_mypy_reports_are_detected_and_kept_unchanged() {
        for (name, fixture) in [("eslint", ESLINT), ("mypy", MYPY)] {
            let out = compress(fixture);
            assert_eq!(out, fixture, "{name} has no removable source excerpt");
            assert!(looks_like(fixture), "{name} must be detected");
        }
    }

    #[test]
    fn opt_out_keeps_every_source_excerpt() {
        let out = compress_with_options(
            TSC,
            &Options {
                drop_diagnostic_context: false,
                ..Options::default()
            },
        );
        assert_eq!(out, TSC);
    }

    #[test]
    fn error_like_excerpt_lines_are_never_dropped() {
        let input = "\
src/app.ts:4:1 - error TS2304: Cannot find name 'broken'.

4   throw new Error(\"broken\");
    ~~~~~~~~~~~~~~~~~~~~~~~~~~~

Found 1 error in src/app.ts:4
";
        let out = compress(input);
        assert!(out.contains("src/app.ts:4:1 - error TS2304"));
        assert!(out.contains("throw new Error(\"broken\")"));
        assert!(out.contains("Found 1 error in src/app.ts:4"));
        // The caret underline is still safe to remove.
        assert!(!out.contains("~~~"));
    }

    #[test]
    fn a_generic_error_log_is_not_reclassified_by_forced_diagnostics() {
        let input = "INFO starting\nERROR database is down\nWARN retrying\n";
        let out = compress_with_options(
            input,
            &Options {
                kind: super::super::Kind::Diagnostics,
                ..Options::default()
            },
        );
        assert_eq!(out, input);
    }
}
