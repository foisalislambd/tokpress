//! Compressor for cargo / rustc build and test output.
//!
//! It removes lines that only describe progress (`Compiling`, `Downloading`,
//! `Updating`, passing `test ... ok` lines, progress bars) and replaces each
//! run with a count so the reader still knows how much was elided. Error and
//! warning lines are never removed, no matter what they look like. Any Rust
//! backtrace that survives is additionally compressed with the stack-trace
//! rules, keeping user frames and their `file:line` locations.

use super::stacktrace;
use super::util;
use super::Options;

#[cfg(test)]
fn compress(text: &str) -> String {
    compress_with_options(text, &Options::default())
}

/// Compress cargo/rustc output using the selected lossy filters.
pub fn compress_with_options(text: &str, options: &Options) -> String {
    let normalized = util::normalize_carriage_returns(text);
    let mut out: Vec<String> = Vec::new();
    let mut omitted = 0usize;

    for line in normalized.split('\n') {
        if is_noise(line, options.drop_passing_tests) {
            omitted += 1;
            continue;
        }
        if omitted > 0 {
            out.push(util::omitted(omitted, "progress line(s)"));
            omitted = 0;
        }
        out.push(line.to_string());
    }
    if omitted > 0 {
        out.push(util::omitted(omitted, "progress line(s)"));
    }

    let out = util::collapse_blank_lines(out);
    let out = if options.collapse_repeats {
        util::collapse_repeats(out, 3)
    } else {
        out
    };
    let joined = out.join("\n");

    if stacktrace::looks_like(&joined) {
        stacktrace::compress_with_options(&joined, options)
    } else {
        joined
    }
}

/// Heuristic detection of cargo/rustc output.
pub fn looks_like(text: &str) -> bool {
    for line in text.lines().take(4000) {
        let t = line.trim_start();
        if t.starts_with("Compiling ")
            || t.starts_with("Checking ")
            || t.starts_with("Finished ")
            || t.starts_with("Running unittests ")
            || t.starts_with("Running tests/")
            || t.starts_with("Doc-tests ")
            || t.starts_with("test result: ")
            || t.contains("error[E")
        {
            return true;
        }
        if t.starts_with("running ") && t.ends_with(" tests") {
            return true;
        }
    }
    false
}

fn is_noise(line: &str, drop_passing_tests: bool) -> bool {
    if util::must_keep(line) {
        return false;
    }
    let t = line.trim_start();
    if t.is_empty() {
        return false;
    }
    const PREFIXES: &[&str] = &[
        "Compiling ",
        "Checking ",
        "Downloading ",
        "Downloaded ",
        "Fetching ",
        "Updating ",
        "Locking ",
        "Unpacking ",
        "Packaging ",
        "Adding ",
        "Removing ",
        "Blocking ",
    ];
    if PREFIXES.iter().any(|prefix| t.starts_with(prefix)) {
        return true;
    }
    // Passing tests. Failing tests end in "... FAILED" and are kept, and the
    // `is_error_like` guard above protects names that mention errors.
    if drop_passing_tests && t.starts_with("test ") && t.ends_with(" ... ok") {
        return true;
    }
    if t.starts_with("Building [") && t.ends_with(']') {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_cargo_output() {
        assert!(looks_like("   Compiling demo v0.1.0"));
        assert!(looks_like("test result: ok. 3 passed; 0 failed"));
        assert!(!looks_like("INFO server started on port 3000"));
    }

    #[test]
    fn drops_progress_but_counts_it() {
        let input = "   Compiling a v1.0.0\n   Compiling b v1.0.0\n   Finished `dev` profile\n";
        let out = compress(input);
        assert!(!out.contains("Compiling a"));
        assert!(!out.contains("Compiling b"));
        assert!(out.contains("2 progress line(s) omitted"));
        assert!(out.contains("Finished `dev` profile"));
    }

    #[test]
    fn keeps_errors_warnings_and_failures() {
        let input = "\
   Compiling demo v0.1.0
warning: unused variable: `x`
 --> src/lib.rs:5:9
error[E0425]: cannot find value `y` in this scope
 --> src/lib.rs:12:5
test tests::works ... ok
test tests::breaks ... FAILED
test result: FAILED. 1 passed; 1 failed
error: test failed, to rerun pass `--lib`
";
        let out = compress(input);
        assert!(out.contains("warning: unused variable"));
        assert!(out.contains("error[E0425]"));
        assert!(out.contains("src/lib.rs:12:5"));
        assert!(out.contains("tests::breaks ... FAILED"));
        assert!(out.contains("test result: FAILED"));
        assert!(out.contains("error: test failed"));
        assert!(!out.contains("tests::works"));
        assert!(!out.contains("Compiling demo"));
    }

    #[test]
    fn passing_tests_can_be_kept() {
        let input =
            "   Compiling demo v1.0.0\ntest tests::works ... ok\ntest tests::breaks ... FAILED\n";
        let out = compress_with_options(
            input,
            &Options {
                drop_passing_tests: false,
                ..Options::default()
            },
        );
        assert!(!out.contains("Compiling demo"));
        assert!(out.contains("test tests::works ... ok"));
        assert!(out.contains("test tests::breaks ... FAILED"));
    }

    #[test]
    fn repeated_cargo_lines_can_be_kept() {
        let input = "note: using cached artifact\nnote: using cached artifact\nnote: using cached artifact\n";
        let out = compress_with_options(
            input,
            &Options {
                collapse_repeats: false,
                ..Options::default()
            },
        );
        assert_eq!(out, input);
    }

    #[test]
    fn a_line_that_looks_like_noise_but_mentions_an_error_survives() {
        let input = "Compiling error-helper v1.0.0\n";
        let out = compress(input);
        assert!(out.contains("Compiling error-helper"));
    }
}
