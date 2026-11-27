//! Compressor for non-Rust test-runner output.
//!
//! Cargo has its own compressor; this one handles the other common shapes we
//! see in tool results: pytest, `go test -v` and Jest/Vitest. Only lines that
//! report progress or a pass are removed, and every removed run leaves a
//! counted marker. Failing test names, error/exception lines, file locations,
//! stack frames and runner summaries are always kept, so a compressed report
//! still explains exactly what broke.
//!
//! Detection is deliberately strict: a single stray `✓` or `PASS` in a log is
//! not enough to select this compressor. Unknown text is left untouched by the
//! caller's never-grow guard.

use super::{stacktrace, util, Options};

#[cfg(test)]
fn compress(text: &str) -> String {
    compress_with_options(text, &Options::default())
}

/// Whether `text` looks like a test report we know how to compress.
pub fn looks_like(text: &str) -> bool {
    let mut pytest_result = false;
    let mut pytest_summary = false;
    let mut go_pass = false;
    let mut go_run = false;
    let mut go_fail = false;
    let mut js_pass = false;
    let mut js_summary = false;

    for line in text.lines() {
        let t = line.trim();
        if has_pytest_result(t) {
            pytest_result = true;
        }
        if is_summary_banner(t) {
            pytest_summary = true;
        }
        if t.starts_with("--- PASS:") || is_go_package_ok(t) || is_go_no_tests(t) {
            go_pass = true;
        }
        if t.starts_with("=== RUN ") {
            go_run = true;
        }
        if t == "FAIL" || t.starts_with("FAIL\t") || t.starts_with("--- FAIL:") {
            go_fail = true;
        }
        if t.starts_with("✓ ") || t.starts_with("✔ ") {
            js_pass = true;
        }
        if t.starts_with("Tests:") || t.starts_with("Test Suites:") {
            js_summary = true;
        }
    }

    (pytest_result && pytest_summary) || (go_pass && (go_run || go_fail)) || (js_pass && js_summary)
}

/// Compress a test report using the selected lossy filters.
pub fn compress_with_options(text: &str, options: &Options) -> String {
    let normalized = util::normalize_carriage_returns(text);
    let mut out: Vec<String> = Vec::with_capacity(normalized.lines().count());
    let mut omitted = 0usize;

    for line in normalized.split('\n') {
        if util::must_keep(line) || must_keep_report_line(line) {
            flush(&mut out, &mut omitted);
            out.push(line.to_string());
            continue;
        }
        if is_noise(line, options.drop_passing_tests) {
            omitted += 1;
            continue;
        }
        flush(&mut out, &mut omitted);
        out.push(line.to_string());
    }
    flush(&mut out, &mut omitted);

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

fn flush(out: &mut Vec<String>, omitted: &mut usize) {
    if *omitted > 0 {
        out.push(util::omitted(*omitted, "passing test line(s)"));
        *omitted = 0;
    }
}

/// Summary rows must survive even when a fully passing run has no error word.
/// `FAIL`, `--- FAIL:` and `✕` lines are protected by the shared error detector,
/// so conversation pruning keeps them with the same rules as layer 1.
fn must_keep_report_line(line: &str) -> bool {
    let t = line.trim();
    t.starts_with("Tests:")
        || t.starts_with("Test Suites:")
        || t.starts_with("Snapshots:")
        || t.starts_with("Time:")
}

fn is_noise(line: &str, drop_passing_tests: bool) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return false;
    }

    // pytest: individual passing results and the session preamble. Result
    // lines that mention FAILED or ERROR are already protected above.
    if drop_passing_tests && t.contains("::") && (t.contains(" PASSED") || t.contains(" SKIPPED")) {
        return true;
    }
    if t.starts_with("platform ")
        || t.starts_with("rootdir:")
        || t.starts_with("plugins:")
        || t.starts_with("collected ")
    {
        return true;
    }
    if t.starts_with("===") && !is_summary_banner(t) {
        return true;
    }

    // go test: verbose RUN markers and individual passing results.
    if t.starts_with("=== RUN ") {
        return true;
    }
    if drop_passing_tests
        && (t.starts_with("--- PASS:") || is_go_package_ok(t) || is_go_no_tests(t))
    {
        return true;
    }
    if drop_passing_tests && t == "PASS" {
        return true;
    }

    // Jest / Vitest: passing test lines and passing suite headers.
    if drop_passing_tests && (t.starts_with("✓ ") || t.starts_with("✔ ") || t.starts_with("PASS "))
    {
        return true;
    }
    false
}

/// A pytest result line, e.g. `tests/test_api.py::test_health PASSED [ 16%]`.
/// The status is followed by percentage padding, so a suffix match is not enough.
fn has_pytest_result(line: &str) -> bool {
    line.contains("::")
        && [" PASSED", " FAILED", " ERROR", " SKIPPED"]
            .iter()
            .any(|status| line.contains(status))
}

/// Pytest's final counts row, e.g. `======= 2 failed, 3 passed in 1.23s =======`.
fn is_summary_banner(text: &str) -> bool {
    if !text.starts_with("===") {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    lower.contains("passed")
        || lower.contains("failed")
        || lower.contains("error")
        || lower.contains("short test summary")
}

/// An `ok  \tpackage\t0.03s` line from `go test`, i.e. a passing package.
fn is_go_package_ok(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("ok  ") else {
        return false;
    };
    rest.split_whitespace()
        .next_back()
        .is_some_and(|last| last.ends_with('s'))
}

/// A `?   \tpackage\t[no test files]` line carries no failure information.
fn is_go_no_tests(text: &str) -> bool {
    text.starts_with("?") && text.contains("[no test files]")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PYTEST: &str = include_str!("../../tests/fixtures/pytest_output.txt");
    const GO: &str = include_str!("../../tests/fixtures/go_test_output.txt");
    const JEST: &str = include_str!("../../tests/fixtures/jest_output.txt");

    #[test]
    fn detects_supported_test_reports() {
        assert!(looks_like(PYTEST));
        assert!(looks_like(GO));
        assert!(looks_like(JEST));
        assert!(!looks_like("INFO listening on 127.0.0.1:8080\n"));
        assert!(!looks_like("a log line with a ✓ checkmark\n"));
        assert!(!looks_like("PASS\n"));
    }

    #[test]
    fn pytest_keeps_failures_errors_and_file_locations() {
        let out = compress(PYTEST);
        assert!(out.contains("FAILED tests/test_api.py::test_timeout"));
        assert!(out.contains("ERROR tests/test_api.py::test_invalid_json"));
        assert!(out.contains("tests/test_api.py:42: in test_timeout"));
        assert!(out.contains("/home/dev/app/client.py:42: in fetch_user"));
        assert!(out.contains("requests.exceptions.ReadTimeout: HTTPConnectionPool"));
        assert!(out.contains("json.decoder.JSONDecodeError: Expecting value"));
        assert!(out.contains("2 failed, 1 error, 3 passed in 1.23s"));
        assert!(out.contains("passing test line(s) omitted"));
        assert!(!out.contains("test_health PASSED"));
        assert!(!out.contains("test_default_port PASSED"));
    }

    #[test]
    fn go_test_keeps_failure_details_and_package_summary() {
        let out = compress(GO);
        assert!(out.contains("--- FAIL: TestServerStart (0.02s)"));
        assert!(out.contains("server_test.go:58: listen tcp 127.0.0.1:8080"));
        assert!(out.contains("--- FAIL: TestRenderTemplate (0.00s)"));
        assert!(out.contains("render_test.go:104: expected \"hello\", got \"\""));
        assert!(out.contains("FAIL\texample.com/app\t0.05s"));
        assert!(out.contains("passing test line(s) omitted"));
        assert!(!out.contains("--- PASS: TestParseConfig"));
        assert!(!out.contains("=== RUN   TestRetryBudget"));
    }

    #[test]
    fn jest_keeps_failing_tests_and_error_details() {
        let out = compress(JEST);
        assert!(out.contains("FAIL  src/api.test.js"));
        assert!(out.contains("✕ surfaces timeout error (18 ms)"));
        assert!(out.contains("Error: connect ETIMEDOUT 10.0.0.4:5432"));
        assert!(out.contains("/home/dev/app/src/api.js:42:15"));
        assert!(out.contains("Expected: 200"));
        assert!(out.contains("Received: 504"));
        assert!(out.contains("Tests:       1 failed, 14 passed, 15 total"));
        assert!(out.contains("passing test line(s) omitted"));
        assert!(!out.contains("✓ loads defaults"));
        assert!(!out.contains("✓ retries once"));
    }

    #[test]
    fn passing_lines_can_be_kept() {
        let options = Options {
            drop_passing_tests: false,
            ..Options::default()
        };
        let pytest = compress_with_options(PYTEST, &options);
        assert!(pytest.contains("test_health PASSED"));
        assert!(pytest.contains("test_default_port PASSED"));
        assert!(pytest.contains("FAILED tests/test_api.py::test_timeout"));

        let go = compress_with_options(GO, &options);
        assert!(go.contains("--- PASS: TestParseConfig"));
        assert!(go.contains("--- FAIL: TestServerStart"));

        let jest = compress_with_options(JEST, &options);
        assert!(jest.contains("✓ loads defaults"));
        assert!(jest.contains("✕ surfaces timeout error"));
    }

    #[test]
    fn every_fixture_shrinks_without_growing() {
        let options = Options::default();
        for fixture in [PYTEST, GO, JEST] {
            let out = compress_with_options(fixture, &options);
            assert!(out.len() < fixture.len());
            assert!(out.contains("passing test line(s) omitted"));
        }
    }

    #[test]
    fn unknown_text_is_returned_unchanged() {
        let input = "hello\nworld\n";
        assert_eq!(compress(input), input);
    }
}
