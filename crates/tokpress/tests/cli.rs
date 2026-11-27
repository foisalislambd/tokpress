//! End-to-end tests for the `tokpress` binary.
//!
//! Fixtures are realistic outputs written for this project. The central
//! invariant tested throughout: errors, failing test names, panic messages,
//! exception types and `file:line` locations always survive compression.

use std::io::Write;
use std::process::{Command, Output, Stdio};

const CARGO: &str = include_str!("fixtures/cargo_test_output.txt");
const CARGO_EMBEDDED_DIFF: &str = include_str!("fixtures/cargo_test_embedded_diff.txt");
const DIFF: &str = include_str!("fixtures/git_diff.txt");
const RUST_BACKTRACE: &str = include_str!("fixtures/rust_backtrace.txt");
const PYTHON_TRACEBACK: &str = include_str!("fixtures/python_traceback.txt");
const LOG: &str = include_str!("fixtures/repeated_log.txt");
const JSON: &str = include_str!("fixtures/pretty.json");
const INVALID_JSON: &str = include_str!("fixtures/invalid.json");
const ANSI_LOG: &str = include_str!("fixtures/ansi_log.txt");

fn run(args: &[&str], input: &[u8]) -> Output {
    run_with(args, input, &[])
}

fn run_with(args: &[&str], input: &[u8], envs: &[(&str, &str)]) -> Output {
    let mut all = Vec::new();
    let has_config = args
        .iter()
        .any(|arg| *arg == "--config" || *arg == "--no-config" || arg.starts_with("--config="));
    if !has_config {
        all.push("--no-config");
    }
    all.extend(args.iter().copied());
    let mut command = Command::new(env!("CARGO_BIN_EXE_tokpress"));
    command
        .args(all)
        .env("TOKPRESS_RECORD_STATS", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in envs {
        command.env(name, value);
    }
    let mut child = command.spawn().expect("spawn tokpress");
    {
        let mut stdin = child.stdin.take().expect("piped stdin");
        stdin.write_all(input).expect("write stdin");
    }
    child.wait_with_output().expect("wait for tokpress")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn cargo_output_keeps_errors_failures_and_locations() {
    let output = run(&["trim"], CARGO.as_bytes());
    assert!(output.status.success());
    let text = stdout(&output);

    // Errors, warnings, panic text, failing test names, result summary.
    assert!(text.contains("error[E0425]: cannot find value `missing` in this scope"));
    assert!(text.contains("warning: unused variable: `unused`"));
    assert!(text.contains("attempt to divide by zero"));
    assert!(text.contains("tests::test_div_zero"));
    assert!(text.contains("test result: FAILED. 5 passed; 1 failed"));
    assert!(text.contains("error: test failed, to rerun pass `--lib`"));

    // Locations survive.
    assert!(text.contains("src/lib.rs:5:9"));
    assert!(text.contains("src/lib.rs:12:5"));

    // Progress and passing tests are replaced by counted markers.
    assert!(text.contains("progress line(s) omitted"));
    assert!(text.contains("std frame(s) omitted"));
    assert!(!text.contains("Compiling proc-macro2"));
    assert!(!text.contains("test tests::test_add ... ok"));
    assert!(!text.contains("/rustc/"));

    assert!(text.len() < CARGO.len(), "output must be smaller");
}

#[test]
fn cargo_snapshot_diff_keeps_diagnostics_panic_and_user_frames() {
    let output = run(&["trim", "--stats"], CARGO_EMBEDDED_DIFF.as_bytes());
    assert!(output.status.success());
    let text = stdout(&output);
    let stats = String::from_utf8_lossy(&output.stderr);

    assert!(stats.contains("kind=cargo"), "{stats}");
    assert!(text.contains("snapshot mismatch: rendered page did not match expected output"));
    assert!(text.contains("thread 'tests::snapshot_matches' panicked at tests/snapshot.rs:17:9:"));
    assert!(text.contains("snapshot_app::tests::snapshot_matches"));
    assert!(text.contains("./tests/snapshot.rs:17:9"));
    assert!(text.contains("snapshot_app::render::render_page"));
    assert!(text.contains("./src/render.rs:88:21"));
    assert!(text.contains("error[E0308]: mismatched types"));
    assert!(text.contains(" --> src/x.rs:42:13"));
    assert!(text.contains("42 |     let count: u32 = \"many\";"));
    assert!(text.contains("|                      ^^^^^ expected `u32`, found `&str`"));
    assert!(text.contains("tests::snapshot_matches ... FAILED"));
    assert!(text.contains("test result: FAILED. 2 passed; 1 failed"));

    // The embedded snapshot is cargo output, not a standalone diff. Its
    // unchanged context therefore must not be sent through diff elision.
    assert!(text.contains("      <p>line three</p>"));
    assert!(text.contains("      <p>line four</p>"));
    assert!(text.contains("      <p>line five</p>"));
    assert!(!text.contains("diff context line(s) omitted"));
    assert!(text.len() < CARGO_EMBEDDED_DIFF.len());
}

#[test]
fn each_lossy_step_has_an_independent_cli_opt_out() {
    let cargo = run(&["trim", "--no-drop-passing-tests"], CARGO.as_bytes());
    assert!(cargo.status.success());
    let cargo_text = stdout(&cargo);
    assert!(cargo_text.contains("test tests::test_add ... ok"));
    assert!(cargo_text.contains("error[E0425]: cannot find value `missing`"));
    assert!(!cargo_text.contains("Compiling proc-macro2"));

    let diff = run(&["trim", "--no-elide-diff-context"], DIFF.as_bytes());
    assert!(diff.status.success());
    assert_eq!(stdout(&diff), DIFF);
    assert!(stdout(&diff).contains(" pub host: String,"));

    let trace = run(
        &["trim", "--kind", "stacktrace", "--no-drop-std-frames"],
        RUST_BACKTRACE.as_bytes(),
    );
    assert!(trace.status.success());
    let trace_text = stdout(&trace);
    assert!(trace_text.contains("rust_begin_unwind"));
    assert!(trace_text.contains("/rustc/"));
    assert!(trace_text.contains("demo::calculate"));
    assert!(trace_text.contains("attempt to divide by zero"));

    let log = run(&["trim", "--no-collapse-repeats"], LOG.as_bytes());
    assert!(log.status.success());
    assert_eq!(stdout(&log), LOG);
    assert!(!stdout(&log).contains("repeated line(s) omitted"));
}

#[test]
fn diff_keeps_every_change_and_marks_omitted_context() {
    let output = run(&["trim"], DIFF.as_bytes());
    assert!(output.status.success());
    let text = stdout(&output);

    assert!(text.contains("diff --git a/src/config.rs b/src/config.rs"));
    assert!(text.contains("diff --git a/src/main.rs b/src/main.rs"));
    assert!(text.contains("-        toml::from_str(&raw).map_err(ConfigError::Parse)"));
    assert!(
        text.contains("+        let config = toml::from_str(&raw).map_err(ConfigError::Parse)?;")
    );
    assert!(text.contains("+        config.validate()?;"));
    assert!(text.contains("-        if self.port == 0 {"));
    assert!(text.contains("+        if self.port == 0 || self.workers == 0 {"));
    assert!(text.contains("+        eprintln!(\"error: server failed: {error}\");"));
    assert!(text.contains("diff context line(s) omitted"));
    // First and last context lines are kept, the middle is elided.
    assert!(text.contains(" use std::fs;"));
    assert!(text.contains(" let raw = fs::read_to_string(path)"));
    assert!(!text.contains(" pub host: String,"));
    assert!(text.len() < DIFF.len(), "output must be smaller");
}

#[test]
fn stacktrace_keeps_panic_message_and_user_frames() {
    let output = run(&["trim", "--kind", "stacktrace"], RUST_BACKTRACE.as_bytes());
    assert!(output.status.success());
    let text = stdout(&output);

    assert!(text.contains("thread 'main' panicked at src/main.rs:10:5:"));
    assert!(text.contains("attempt to divide by zero"));
    assert!(text.contains("demo::main"));
    assert!(text.contains("./src/main.rs:10:5"));
    assert!(text.contains("demo::calculate"));
    assert!(text.contains("./src/math.rs:44:9"));
    assert!(text.contains("std frame(s) omitted"));
    assert!(!text.contains("/rustc/"));
    assert!(!text.contains("rust_begin_unwind"));
    assert!(text.len() < RUST_BACKTRACE.len(), "output must be smaller");
}

#[test]
fn python_traceback_keeps_user_frames_and_exception() {
    let output = run(&["trim"], PYTHON_TRACEBACK.as_bytes());
    assert!(output.status.success());
    let text = stdout(&output);

    assert!(text.contains("Traceback (most recent call last):"));
    assert!(text.contains("main.py\", line 10"));
    assert!(text.contains("client.py\", line 42"));
    assert!(text.contains("HTTPError: 404 Client Error"));
    assert!(text.contains("stdlib frame(s) omitted"));
    assert!(!text.contains("requests/api.py"));
    assert!(!text.contains("urllib3/connectionpool.py"));
    assert!(
        text.len() < PYTHON_TRACEBACK.len(),
        "output must be smaller"
    );
}

#[test]
fn ansi_and_carriage_return_noise_is_removed_but_errors_survive() {
    let output = run(&["trim"], ANSI_LOG.as_bytes());
    assert!(output.status.success());
    let text = stdout(&output);

    assert!(!text.contains('\u{1b}'), "ANSI escapes must be stripped");
    assert!(text.contains("INFO starting service v1.2.3"));
    assert!(text.contains("WARN cache is cold"));
    assert!(text.contains("ERROR failed to bind 127.0.0.1:8080"));
    assert!(text.contains("address already in use"));
    assert!(text.contains("fatal: aborting"));
    assert!(text.contains("progress line(s) omitted"));
    assert!(!text.contains("45%"));
    assert!(!text.contains("90%"));
    assert!(text.len() < ANSI_LOG.len(), "output must be smaller");
}

#[test]
fn json_is_minified_without_losing_values() {
    let output = run(&["trim", "--kind", "json"], JSON.as_bytes());
    assert!(output.status.success());
    let text = stdout(&output);

    let expected = concat!(
        "{\"error\":{\"code\":500,\"message\":\"database connection failed\",",
        "\"details\":[\"retry budget exhausted\",\"host db.internal:5432\"]},",
        "\"request_id\":\"req-7f3a9c\",\"retry\":false,\"attempts\":3}"
    );
    assert_eq!(text, expected);
}

#[test]
fn invalid_json_is_passed_through_unchanged() {
    let output = run(&["trim", "--kind", "json"], INVALID_JSON.as_bytes());
    assert!(output.status.success());
    assert_eq!(stdout(&output), INVALID_JSON);
}

#[test]
fn repeated_log_lines_are_counted_not_lost() {
    let output = run(&["trim", "--kind", "log"], LOG.as_bytes());
    assert!(output.status.success());
    let text = stdout(&output);

    assert!(text.contains("INFO starting worker pool with 8 workers"));
    assert!(text.contains("[tokpress: 4 repeated line(s) omitted]"));
    assert!(text.contains("[tokpress: 2 repeated line(s) omitted]"));
    assert!(text.contains("ERROR job 42 failed: upstream returned 503 Service Unavailable"));
    assert!(text.contains("WARN falling back to cached response"));
    assert!(text.contains("INFO shutdown complete"));
    assert!(text.len() < LOG.len(), "output must be smaller");
}

#[test]
fn count_prints_estimate_and_json_details() {
    let plain = run(&["count"], b"abcd");
    assert!(plain.status.success());
    assert_eq!(stdout(&plain), "1\n");

    let json = run(&["count", "--json"], b"abcd\n");
    assert!(json.status.success());
    let text = stdout(&json);
    assert!(text.contains("\"tokens\":2"), "{text}");
    assert!(text.contains("\"chars\":5"), "{text}");
    assert!(text.contains("\"bytes\":5"), "{text}");
    assert!(text.contains("\"lines\":1"), "{text}");
}

#[test]
fn unknown_kind_fails_with_usage_hint() {
    let output = run(&["trim", "--kind", "yaml"], b"");
    assert_eq!(output.status.code(), Some(2));
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(err.contains("unknown kind"));
    assert!(err.contains("--help"));
}

#[test]
fn help_and_version_work() {
    let help = run(&["--help"], b"");
    assert!(help.status.success());
    assert!(stdout(&help).contains("USAGE:"));

    let version = run(&["--version"], b"");
    assert!(version.status.success());
    assert!(stdout(&version).contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn trim_never_grows_tiny_input() {
    let output = run(&["trim"], b"hi\n");
    assert!(output.status.success());
    assert_eq!(stdout(&output), "hi\n");
}

#[test]
fn trim_passes_invalid_utf8_through() {
    let input: &[u8] = &[0xff, 0xfe, 0x00, b'o', b'k'];
    let output = run(&["trim"], input);
    assert!(output.status.success());
    assert_eq!(output.stdout, input);
}

#[test]
fn stats_reports_kind_and_savings_on_stderr() {
    let output = run(&["trim", "--stats"], CARGO.as_bytes());
    assert!(output.status.success());
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(err.contains("kind=cargo"), "{err}");
    assert!(err.contains("saved"), "{err}");
    assert!(err.contains("tokens"), "{err}");
    assert!(err.contains("bytes"), "{err}");
}
