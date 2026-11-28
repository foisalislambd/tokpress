//! End-to-end tests for the `tokpress` binary.
//!
//! Fixtures are realistic outputs written for this project. The central
//! invariant tested throughout: errors, failing test names, panic messages,
//! exception types and `file:line` locations always survive compression.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

const CARGO: &str = include_str!("fixtures/cargo_test_output.txt");
const CARGO_EMBEDDED_DIFF: &str = include_str!("fixtures/cargo_test_embedded_diff.txt");
const DIFF: &str = include_str!("fixtures/git_diff.txt");
const RUST_BACKTRACE: &str = include_str!("fixtures/rust_backtrace.txt");
const PYTHON_TRACEBACK: &str = include_str!("fixtures/python_traceback.txt");
const GO_PANIC: &str = include_str!("fixtures/go_panic_output.txt");
const JAVA_EXCEPTION: &str = include_str!("fixtures/java_exception.txt");
const NODE_STACKTRACE: &str = include_str!("fixtures/nodejs_stacktrace.txt");
const DOTNET_EXCEPTION: &str = include_str!("fixtures/dotnet_exception.txt");
const LOG: &str = include_str!("fixtures/repeated_log.txt");
const JSON: &str = include_str!("fixtures/pretty.json");
const INVALID_JSON: &str = include_str!("fixtures/invalid.json");
const ANSI_LOG: &str = include_str!("fixtures/ansi_log.txt");
const PYTEST: &str = include_str!("fixtures/pytest_output.txt");
const GO_TEST: &str = include_str!("fixtures/go_test_output.txt");
const JEST: &str = include_str!("fixtures/jest_output.txt");
const GREP: &str = include_str!("fixtures/grep_output.txt");
const NPM_INSTALL: &str = include_str!("fixtures/npm_install_output.txt");
const PIP_INSTALL: &str = include_str!("fixtures/pip_install_output.txt");
const DOCKER_BUILD: &str = include_str!("fixtures/docker_build_output.txt");
const DOCKER_PULL: &str = include_str!("fixtures/docker_pull_output.txt");
const GRADLE_BUILD: &str = include_str!("fixtures/gradle_build_output.txt");
const GRADLE_FAILURE: &str = include_str!("fixtures/gradle_build_failure.txt");
const MAVEN_BUILD: &str = include_str!("fixtures/maven_build_output.txt");
const MAVEN_FAILURE: &str = include_str!("fixtures/maven_build_failure.txt");
const SBT_BUILD: &str = include_str!("fixtures/sbt_build_output.txt");
const CMAKE_BUILD: &str = include_str!("fixtures/cmake_build_output.txt");
const CMAKE_FAILURE: &str = include_str!("fixtures/cmake_build_failure.txt");
const NINJA_BUILD: &str = include_str!("fixtures/ninja_build_output.txt");
const MSVC_FAILURE: &str = include_str!("fixtures/msvc_build_failure.txt");
const WEBPACK_BUILD: &str = include_str!("fixtures/webpack_build_success.txt");
const VITE_SUCCESS: &str = include_str!("fixtures/vite_build_success.txt");
const VITE_FAILURE: &str = include_str!("fixtures/vite_build_failure.txt");
const NEXTJS_FAILURE: &str = include_str!("fixtures/nextjs_build_failure.txt");
const ROLLUP_FAILURE: &str = include_str!("fixtures/rollup_build_failure.txt");
const ASTRO_FAILURE: &str = include_str!("fixtures/astro_build_failure.txt");
const NUXT_SUCCESS: &str = include_str!("fixtures/nuxt_build_success.txt");
const PARCEL_FAILURE: &str = include_str!("fixtures/parcel_build_failure.txt");
const BUNDLE_SUCCESS: &str = include_str!("fixtures/bundle_install_output.txt");
const BUNDLE_FAILURE: &str = include_str!("fixtures/bundle_install_failure.txt");
const RSPEC: &str = include_str!("fixtures/rspec_output.txt");
const RUBOCOP: &str = include_str!("fixtures/rubocop_output.txt");
const RAKE_FAILURE: &str = include_str!("fixtures/rake_failure.txt");
const SWIFT_SUCCESS: &str = include_str!("fixtures/swift_build_success.txt");
const SWIFT_FAILURE: &str = include_str!("fixtures/swift_build_failure.txt");
const XCODE_FAILURE: &str = include_str!("fixtures/xcodebuild_failure.txt");
const SWIFT_TEST: &str = include_str!("fixtures/swift_test_failure.txt");
const TERRAFORM_PLAN: &str = include_str!("fixtures/terraform_plan_output.txt");
const TERRAFORM_FAILURE: &str = include_str!("fixtures/terraform_plan_failure.txt");
const TERRAFORM_APPLY: &str = include_str!("fixtures/terraform_apply_output.txt");
const KUBECTL_ROLLOUT: &str = include_str!("fixtures/kubectl_rollout_output.txt");
const KUBECTL_APPLY: &str = include_str!("fixtures/kubectl_apply_failure.txt");
const KUBECTL_DESCRIBE: &str = include_str!("fixtures/kubectl_describe_failure.txt");
const KUBECTL_PORTFORWARD: &str = include_str!("fixtures/kubectl_portforward_output.txt");
const TSC: &str = include_str!("fixtures/tsc_output.txt");
const RUFF: &str = include_str!("fixtures/ruff_output.txt");
const ESLINT: &str = include_str!("fixtures/eslint_output.txt");
const MYPY: &str = include_str!("fixtures/mypy_output.txt");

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
        // A child that rejects its arguments or config exits before reading
        // stdin, so the write races with its exit and may report EPIPE. That
        // is expected for failure-path tests; the assertions check the child's
        // status and diagnostics, not the stdin write.
        if let Err(err) = stdin.write_all(input) {
            assert_eq!(
                err.kind(),
                std::io::ErrorKind::BrokenPipe,
                "write stdin: {err}"
            );
        }
    }
    child.wait_with_output().expect("wait for tokpress")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A clean, test-specific directory. The label keeps parallel tests apart.
fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tokpress-cli-{}-{label}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[cfg(unix)]
fn write_script(dir: &std::path::Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write tokenizer script");
    let mut permissions = fs::metadata(&path)
        .expect("tokenizer script metadata")
        .permissions();
    permissions.set_mode(0o700);
    fs::set_permissions(&path, permissions).expect("chmod tokenizer script");
    path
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
fn go_panic_keeps_message_and_user_frames() {
    let output = run(&["trim", "--stats"], GO_PANIC.as_bytes());
    assert!(output.status.success());
    let text = stdout(&output);
    let stats = stderr(&output);

    assert!(stats.contains("kind=stacktrace"), "{stats}");
    assert!(
        text.contains("panic: runtime error: invalid memory address or nil pointer dereference")
    );
    assert!(text.contains("[signal SIGSEGV: segmentation violation code=0x1"));
    assert!(text.contains("/home/dev/app/internal/server/handler.go:87"));
    assert!(text.contains("/home/dev/app/internal/worker/pool.go:41"));
    assert!(text.contains("/home/dev/app/main.go:18"));
    assert!(text.contains("exit status 2"));
    assert!(text.contains("stdlib frame(s) omitted"));
    assert!(!text.contains("/usr/local/go/src/"));
    assert!(!text.contains("runtime.gopark"));
    assert!(text.len() < GO_PANIC.len(), "output must be smaller");

    let forced = run(&["trim", "--kind", "stacktrace"], GO_PANIC.as_bytes());
    assert!(forced.status.success());
    assert_eq!(stdout(&forced), text);

    let untouched = run(
        &["trim", "--kind", "stacktrace", "--no-drop-std-frames"],
        GO_PANIC.as_bytes(),
    );
    assert!(untouched.status.success());
    assert_eq!(stdout(&untouched), GO_PANIC);
}

#[test]
fn jvm_exception_keeps_causes_and_user_frames() {
    let output = run(&["trim", "--stats"], JAVA_EXCEPTION.as_bytes());
    assert!(output.status.success());
    let text = stdout(&output);
    let stats = stderr(&output);

    assert!(stats.contains("kind=stacktrace"), "{stats}");
    assert!(
        text.contains("Exception in thread \"main\" java.lang.NullPointerException: Cannot invoke")
    );
    assert!(text.contains("com.example.service.UserService.render(UserService.java:42)"));
    assert!(text.contains("Caused by: java.lang.IllegalStateException: cache entry was evicted"));
    assert!(text.contains("com.example.cache.CacheLookup.get(CacheLookup.java:88)"));
    assert!(text.contains("... 12 more"));
    assert!(text.contains("stdlib frame(s) omitted"));
    assert!(!text.contains("java.base/java.lang.reflect.Method"));
    assert!(!text.contains("org.springframework"));
    assert!(text.len() < JAVA_EXCEPTION.len(), "output must be smaller");
}

#[test]
fn node_stacktrace_keeps_error_and_user_frames() {
    let output = run(&["trim"], NODE_STACKTRACE.as_bytes());
    assert!(output.status.success());
    let text = stdout(&output);

    assert!(text.contains("Error: connect ECONNREFUSED 127.0.0.1:5432"));
    assert!(text.contains("at connect (/home/dev/app/src/db.js:42:15)"));
    assert!(text.contains("at Object.<anonymous> (/home/dev/app/src/index.js:10:3)"));
    assert!(text.contains("stdlib frame(s) omitted"));
    assert!(!text.contains("node:internal/"));
    assert!(!text.contains("node:net:"));
    assert!(!text.contains("node_modules/pg-pool"));
    assert!(text.len() < NODE_STACKTRACE.len(), "output must be smaller");
}

#[test]
fn dotnet_exception_keeps_inner_exception_and_user_frames() {
    let output = run(&["trim"], DOTNET_EXCEPTION.as_bytes());
    assert!(output.status.success());
    let text = stdout(&output);

    assert!(text.contains(
        "Unhandled exception. System.InvalidOperationException: Database unreachable after 3 retries"
    ));
    assert!(text.contains(
        "at App.Data.Repository.Connect(String host) in /home/dev/app/src/Repository.cs:line 42"
    ));
    assert!(text.contains("--- End of inner exception stack trace ---"));
    assert!(text.contains("System.Net.Sockets.SocketException (10061): Connection refused"));
    assert!(text.contains("in /home/dev/app/src/Repository.cs:line 40"));
    assert!(text.contains("stdlib frame(s) omitted"));
    assert!(!text.contains("System.Threading.Tasks.Task.Run"));
    assert!(!text.contains("Microsoft.Extensions.Hosting"));
    assert!(
        text.len() < DOTNET_EXCEPTION.len(),
        "output must be smaller"
    );
}

#[test]
fn pytest_report_keeps_failures_errors_and_locations() {
    let output = run(&["trim", "--stats"], PYTEST.as_bytes());
    assert!(output.status.success());
    let text = stdout(&output);
    let stats = stderr(&output);

    assert!(stats.contains("kind=test"), "{stats}");
    assert!(text.contains("FAILED tests/test_api.py::test_timeout"));
    assert!(text.contains("ERROR tests/test_api.py::test_invalid_json"));
    assert!(text.contains("tests/test_api.py:42: in test_timeout"));
    assert!(text.contains("/home/dev/app/client.py:42: in fetch_user"));
    assert!(text.contains("requests.exceptions.ReadTimeout: HTTPConnectionPool"));
    assert!(text.contains("json.decoder.JSONDecodeError: Expecting value"));
    assert!(text.contains("2 failed, 1 error, 3 passed in 1.23s"));
    assert!(text.contains("passing test line(s) omitted"));
    assert!(!text.contains("test_health PASSED"));
    assert!(text.len() < PYTEST.len(), "output must be smaller");
}

#[test]
fn go_test_report_keeps_failure_details_and_package_summary() {
    let output = run(&["trim", "--stats"], GO_TEST.as_bytes());
    assert!(output.status.success());
    let text = stdout(&output);

    assert!(stderr(&output).contains("kind=test"));
    assert!(text.contains("--- FAIL: TestServerStart (0.02s)"));
    assert!(text.contains("server_test.go:58: listen tcp 127.0.0.1:8080"));
    assert!(text.contains("--- FAIL: TestRenderTemplate (0.00s)"));
    assert!(text.contains("render_test.go:104: expected \"hello\", got \"\""));
    assert!(text.contains("FAIL\texample.com/app\t0.05s"));
    assert!(text.contains("passing test line(s) omitted"));
    assert!(!text.contains("--- PASS: TestParseConfig"));
    assert!(!text.contains("=== RUN   TestRetryBudget"));
    assert!(text.len() < GO_TEST.len(), "output must be smaller");
}

#[test]
fn jest_report_keeps_failing_tests_and_error_details() {
    let output = run(&["trim"], JEST.as_bytes());
    assert!(output.status.success());
    let text = stdout(&output);

    assert!(text.contains("FAIL  src/api.test.js"));
    assert!(text.contains("✕ surfaces timeout error (18 ms)"));
    assert!(text.contains("Error: connect ETIMEDOUT 10.0.0.4:5432"));
    assert!(text.contains("/home/dev/app/src/api.js:42:15"));
    assert!(text.contains("Expected: 200"));
    assert!(text.contains("Received: 504"));
    assert!(text.contains("Tests:       1 failed, 14 passed, 15 total"));
    assert!(text.contains("passing test line(s) omitted"));
    assert!(!text.contains("✓ loads defaults"));
    assert!(text.len() < JEST.len(), "output must be smaller");
}

#[test]
fn search_results_are_regrouped_and_keep_error_matches() {
    let output = run(&["trim", "--stats"], GREP.as_bytes());
    assert!(output.status.success());
    let text = stdout(&output);

    assert!(
        stderr(&output).contains("kind=search"),
        "{}",
        stderr(&output)
    );
    // Consecutive matches from one file share a single path header.
    assert!(text.contains("src/api.rs:"));
    assert!(text.contains("12:use crate::client::Client;"));
    assert!(text.contains("28:pub fn fetch_user(id: u64) -> ApiResult<User> {"));
    assert!(text.contains("src/client.rs:"));
    assert!(text.contains("7:pub struct Client {"));
    assert!(!text.contains("src/client.rs:7:pub struct Client"));
    // Diagnostic matches keep their full path and line.
    assert!(text.contains("src/tests/api_test.rs:45:fn timeout_surfaces_error() {"));
    assert!(text.contains("src/tests/api_test.rs:46:    let error = fetch_user(7).unwrap_err();"));
    // Non-match diagnostics and status lines survive verbatim.
    assert!(text.contains("grep: src/generated.rs: Permission denied"));
    assert!(text.contains("Binary file src/assets/logo.png matches"));
    assert!(text.len() < GREP.len(), "output must be smaller");
}

#[test]
fn search_kind_can_be_forced_and_unknown_text_passes_through() {
    let forced = run(&["trim", "--kind", "search"], GREP.as_bytes());
    assert!(forced.status.success());
    let text = stdout(&forced);
    assert!(text.contains("src/api.rs:"));
    assert!(text.contains("12:use crate::client::Client;"));
    assert!(text.contains("src/tests/api_test.rs:46:    let error = fetch_user(7).unwrap_err();"));
    assert!(text.len() < GREP.len());

    let unknown = run(&["trim", "--kind", "search"], b"just a plain line\n");
    assert!(unknown.status.success());
    assert_eq!(stdout(&unknown), "just a plain line\n");

    // A timestamped log must not be mistaken for `path:line:` matches.
    let timestamps = b"2026-11-27T12:00:00Z ready\n2026-11-27T12:00:01Z done\n";
    let log = run(&["trim", "--kind", "search"], timestamps);
    assert!(log.status.success());
    assert_eq!(log.stdout, timestamps);
}

#[test]
fn install_logs_are_compressed_and_keep_warnings_and_summaries() {
    let npm = run(&["trim", "--stats"], NPM_INSTALL.as_bytes());
    assert!(npm.status.success());
    let text = stdout(&npm);
    assert!(stderr(&npm).contains("kind=install"), "{}", stderr(&npm));
    // Registry fetches and spinner frames are removed and counted.
    assert!(!text.contains("npm http fetch GET 200"));
    assert!(!text.contains("idealTree"));
    assert!(text.contains("install progress line(s) omitted"));
    // Warnings, engine mismatches and the audit summary survive verbatim.
    assert!(text.contains(
        "npm warn deprecated inflight@1.0.6: This module is not supported, and leaks memory."
    ));
    assert!(text.contains("npm warn EBADENGINE   package: 'vite@5.4.0',"));
    assert!(text.contains("npm WARN notsup SKIPPING OPTIONAL DEPENDENCY"));
    assert!(text.contains("added 128 packages, and audited 129 packages in 6s"));
    assert!(text.contains("found 0 vulnerabilities"));
    assert!(text.len() < NPM_INSTALL.len(), "output must be smaller");

    let pip = run(&["trim", "--stats"], PIP_INSTALL.as_bytes());
    assert!(pip.status.success());
    let text = stdout(&pip);
    assert!(stderr(&pip).contains("kind=install"), "{}", stderr(&pip));
    assert!(!text.contains("Downloading requests-2.31.0"));
    assert!(!text.contains("Requirement already satisfied"));
    assert!(text.contains("install progress line(s) omitted"));
    assert!(text.contains("Collecting requests==2.31.0"));
    assert!(text.contains("Found existing installation: requests 2.30.0"));
    assert!(text.contains("Successfully installed certifi-2024.2.2"));
    assert!(text.contains("WARNING: Running pip as the 'root' user"));
    assert!(text.len() < PIP_INSTALL.len(), "output must be smaller");
}

#[test]
fn install_kind_can_be_forced_and_unknown_text_passes_through() {
    let forced = run(&["trim", "--kind", "install"], NPM_INSTALL.as_bytes());
    assert!(forced.status.success());
    let text = stdout(&forced);
    assert!(!text.contains("npm http fetch GET 200"));
    assert!(text.contains("npm warn deprecated inflight@1.0.6"));
    assert!(text.len() < NPM_INSTALL.len());

    let unknown = run(&["trim", "--kind", "install"], b"just a plain line\n");
    assert!(unknown.status.success());
    assert_eq!(stdout(&unknown), "just a plain line\n");

    // Without a strong install marker, generic download logs stay with the
    // log compressor and are returned unchanged.
    let generic = b"INFO downloading updates\nINFO downloading models\n";
    let log = run(&["trim"], generic);
    assert!(log.status.success());
    assert_eq!(log.stdout, generic);
}

#[test]
fn container_logs_are_compressed_and_keep_failures_and_digests() {
    let build = run(&["trim", "--stats"], DOCKER_BUILD.as_bytes());
    assert!(build.status.success());
    let text = stdout(&build);
    assert!(
        stderr(&build).contains("kind=container"),
        "{}",
        stderr(&build)
    );
    assert!(!text.contains("[internal] load build definition"));
    assert!(!text.contains("transferring dockerfile"));
    assert!(!text.contains("resolve docker.io"));
    assert!(!text.contains("#4 CACHED"));
    assert!(text.contains("container progress line(s) omitted"));
    assert!(text.contains("#3 [1/6] FROM docker.io/library/node:20-alpine"));
    assert!(text.contains(
        "src/server.ts(42,18): error TS2345: Argument of type 'string' is not assignable to parameter of type 'number'."
    ));
    assert!(text.contains(
        "ERROR: failed to solve: process \"/bin/sh -c npm run build\" did not complete successfully: exit code: 1"
    ));
    assert!(text.len() < DOCKER_BUILD.len(), "output must be smaller");

    let pull = run(&["trim", "--stats"], DOCKER_PULL.as_bytes());
    assert!(pull.status.success());
    let text = stdout(&pull);
    assert!(
        stderr(&pull).contains("kind=container"),
        "{}",
        stderr(&pull)
    );
    assert!(!text.contains("Waiting"));
    assert!(!text.contains("Downloading ["));
    assert!(!text.contains("Pull complete"));
    assert!(text.contains("Digest: sha256:"));
    assert!(text.contains("Status: Downloaded newer image for postgres:latest"));
    assert!(text.len() < DOCKER_PULL.len(), "output must be smaller");
}

#[test]
fn container_kind_can_be_forced_and_unknown_text_passes_through() {
    let forced = run(&["trim", "--kind", "container"], DOCKER_BUILD.as_bytes());
    assert!(forced.status.success());
    let text = stdout(&forced);
    assert!(!text.contains("transferring dockerfile"));
    assert!(text.contains("ERROR: failed to solve:"));

    let unknown = run(&["trim", "--kind", "container"], b"just a plain line\n");
    assert!(unknown.status.success());
    assert_eq!(stdout(&unknown), "just a plain line\n");

    // An application log that mentions Docker is not container build output.
    let app = b"INFO docker socket connected\nINFO serving\n";
    let log = run(&["trim"], app);
    assert!(log.status.success());
    assert_eq!(log.stdout, app);
}

#[test]
fn jvm_build_logs_are_compressed_and_keep_failures_and_locations() {
    let gradle = run(&["trim", "--stats"], GRADLE_FAILURE.as_bytes());
    assert!(gradle.status.success());
    let text = stdout(&gradle);
    assert!(
        stderr(&gradle).contains("kind=build"),
        "{}",
        stderr(&gradle)
    );
    assert!(text.contains("build progress line(s) omitted"));
    assert!(text.contains("BUILD FAILED in 3s"));
    assert!(text.contains("FAILURE: Build failed with an exception."));
    assert!(text.contains("* What went wrong:"));
    assert!(text.contains("Execution failed for task ':app:compileKotlin'."));
    assert!(text.contains("* Try:"));
    assert!(text.contains(
        "e: file:///home/dev/app/src/main/kotlin/com/example/App.kt:12:5 Unresolved reference: missing"
    ));
    assert!(text.contains(
        "e: file:///home/dev/app/src/main/kotlin/com/example/App.kt:24:13 Type mismatch: inferred type is String but Int was expected"
    ));
    assert!(text.contains("> Task :app:compileKotlin FAILED"));
    assert!(!text.contains("> Task :app:processResources"));
    assert!(!text.contains("Reusing configuration cache."));
    assert!(text.len() < GRADLE_FAILURE.len(), "output must be smaller");

    let maven_success = run(&["trim", "--stats"], MAVEN_BUILD.as_bytes());
    assert!(maven_success.status.success());
    let text = stdout(&maven_success);
    assert!(
        stderr(&maven_success).contains("kind=build"),
        "{}",
        stderr(&maven_success)
    );
    assert!(text.contains("[INFO] BUILD SUCCESS"));
    assert!(text.contains("[INFO] Tests run: 4, Failures: 0, Errors: 0, Skipped: 0"));
    assert!(!text.contains("[INFO] Downloading from central:"));
    assert!(!text.contains("[INFO] Compiling 42 source files"));
    assert!(text.len() < MAVEN_BUILD.len(), "output must be smaller");

    let maven = run(&["trim", "--stats"], MAVEN_FAILURE.as_bytes());
    assert!(maven.status.success());
    let text = stdout(&maven);
    assert!(stderr(&maven).contains("kind=build"), "{}", stderr(&maven));
    assert!(text.contains("[INFO] BUILD FAILURE"));
    assert!(text.contains("[ERROR] Failed to execute goal"));
    assert!(text.contains("[ERROR] Tests run: 4, Failures: 1, Errors: 0, Skipped: 0"));
    assert!(text.contains("org.opentest4j.AssertionFailedError: expected: <4> but was: <5>"));
    assert!(text.contains("at com.example.AppTest.addsNumbers(AppTest.java:15)"));
    assert!(!text.contains("[INFO] Downloading from central:"));
    assert!(text.len() < MAVEN_FAILURE.len(), "output must be smaller");

    let sbt = run(&["trim", "--stats"], SBT_BUILD.as_bytes());
    assert!(sbt.status.success());
    let text = stdout(&sbt);
    assert!(stderr(&sbt).contains("kind=build"), "{}", stderr(&sbt));
    assert!(text.contains("[info] - handles missing values *** FAILED ***"));
    assert!(text.contains("java.lang.AssertionError: expected 4 but got 5 (AppSpec.scala:14)"));
    assert!(text.contains("[error] Failed: Total 4, Failed 1, Errors 0, Passed 3"));
    assert!(text.contains("[error] Total time:"));
    assert!(!text.contains("[info] welcome to sbt"));
    assert!(!text.contains("[info] loading settings for project"));
    assert!(!text.contains("[info] - adds numbers"));
    assert!(text.len() < SBT_BUILD.len(), "output must be smaller");
}

#[test]
fn build_kind_can_be_forced_and_unknown_text_passes_through() {
    let forced = run(&["trim", "--kind", "build"], GRADLE_BUILD.as_bytes());
    assert!(forced.status.success());
    let text = stdout(&forced);
    assert!(text.contains("BUILD SUCCESSFUL in 12s"));
    assert!(text.contains("7 actionable tasks: 7 executed"));
    assert!(!text.contains("> Task :app:compileJava"));
    assert!(text.len() < GRADLE_BUILD.len());

    let unknown = run(&["trim", "--kind", "build"], b"just a plain line\n");
    assert!(unknown.status.success());
    assert_eq!(stdout(&unknown), "just a plain line\n");

    // Without a Gradle/Maven/sbt marker, an application log that mentions a
    // build tool or prints `[INFO]` rows is left to the log compressor.
    let generic =
        b"[INFO] Downloading from cache\n[INFO] Downloaded from cache\n[INFO] server started\n";
    let log = run(&["trim"], generic);
    assert!(log.status.success());
    assert_eq!(log.stdout, generic);
}

#[test]
fn native_build_logs_are_compressed_and_keep_diagnostics_and_summaries() {
    for (name, fixture) in [
        ("cmake", CMAKE_BUILD),
        ("cmake-failure", CMAKE_FAILURE),
        ("ninja", NINJA_BUILD),
        ("msvc", MSVC_FAILURE),
    ] {
        let out = run(&["trim", "--stats"], fixture.as_bytes());
        assert!(out.status.success(), "{name}");
        let text = stdout(&out);
        assert!(
            stderr(&out).contains("kind=native"),
            "{name}: {}",
            stderr(&out)
        );
        assert!(
            text.contains("native build progress line(s) omitted"),
            "{name}"
        );
        assert!(text.len() < fixture.len(), "{name} must be smaller");
    }

    let cmake = run(&["trim", "--stats"], CMAKE_BUILD.as_bytes());
    let text = stdout(&cmake);
    assert!(!text.contains("-- The C compiler identification is GNU"));
    assert!(!text.contains("[ 10%] Building C object"));
    assert!(text.contains("-- Found ZLIB:"));
    assert!(text.contains("-- Build files have been written to: /home/dev/app/build"));
    assert!(text.contains("[100%] Built target tests"));
    assert!(text.contains("warning: unused variable 'index' [-Wunused-variable]"));
    assert!(text.contains("/home/dev/app/src/parser.c:44:12:"));

    let failure = run(&["trim", "--stats"], CMAKE_FAILURE.as_bytes());
    let text = stdout(&failure);
    assert!(text.contains("error: 'config' undeclared (first use in this function)"));
    assert!(text.contains("/home/dev/app/src/main.c:12:9:"));
    assert!(text.contains("note: each undeclared identifier is reported only once"));
    assert!(text.contains("undefined reference to `config_load'"));
    assert!(text.contains("collect2: error: ld returned 1 exit status"));
    assert!(text.contains("make: *** [Makefile:91: all] Error 2"));

    let ninja = run(&["trim", "--stats"], NINJA_BUILD.as_bytes());
    let text = stdout(&ninja);
    assert!(!text.contains("The Meson build system"));
    assert!(!text.contains("[1/8] Compiling C object"));
    assert!(text.contains("Build targets in project: 2"));
    assert!(text.contains("warning: variable 'len' set but not used"));
    assert!(text.contains("../src/codec.c:27:9:"));

    let msvc = run(&["trim", "--stats"], MSVC_FAILURE.as_bytes());
    let text = stdout(&msvc);
    assert!(!text.contains("1>Compiling..."));
    assert!(!text.contains("1>  main.cpp"));
    assert!(text.contains("error C2065: 'config': undeclared identifier"));
    assert!(text.contains("C:\\dev\\app\\src\\main.cpp(12,9):"));
    assert!(text.contains("Done building project \"app.vcxproj\" -- FAILED."));
    assert!(text.contains("========== Build: 0 succeeded, 1 failed"));
    assert!(text.contains("Time Elapsed 00:00:02.52"));
}

#[test]
fn native_kind_can_be_forced_and_progress_can_be_kept() {
    let forced = run(&["trim", "--kind", "native"], CMAKE_BUILD.as_bytes());
    assert!(forced.status.success());
    assert!(stdout(&forced).contains("native build progress line(s) omitted"));
    assert!(!stdout(&forced).contains("[ 10%] Building C object"));

    let kept = run(
        &["trim", "--kind", "native", "--no-drop-native-progress"],
        CMAKE_BUILD.as_bytes(),
    );
    assert!(kept.status.success());
    assert_eq!(stdout(&kept), CMAKE_BUILD);

    let env_kept = run_with(
        &["trim", "--kind", "native"],
        CMAKE_BUILD.as_bytes(),
        &[("TOKPRESS_DROP_NATIVE_PROGRESS", "false")],
    );
    assert!(env_kept.status.success());
    assert_eq!(stdout(&env_kept), CMAKE_BUILD);

    // CLI wins over the environment.
    let cli_wins = run_with(
        &["trim", "--kind", "native", "--drop-native-progress"],
        CMAKE_BUILD.as_bytes(),
        &[("TOKPRESS_DROP_NATIVE_PROGRESS", "false")],
    );
    assert!(cli_wins.status.success());
    assert!(stdout(&cli_wins).contains("native build progress line(s) omitted"));

    let unknown = run(&["trim", "--kind", "native"], b"just a plain line\n");
    assert!(unknown.status.success());
    assert_eq!(stdout(&unknown), "just a plain line\n");

    // An application log that merely mentions a native tool stays generic.
    let app = b"INFO compiling with cmake\nINFO ninja finished\nINFO server started\n";
    let log = run(&["trim"], app);
    assert!(log.status.success());
    assert_eq!(log.stdout, app);
}

#[test]
fn native_progress_switch_honours_config_file() {
    let dir = temp_dir("native-config");
    let config = dir.join("config.toml");
    fs::write(
        &config,
        "[trim]\nkind = \"native\"\ndrop_native_progress = false\n",
    )
    .expect("write config");
    let path = config.display().to_string();

    let from_config = run(&["trim", "--config", path.as_str()], CMAKE_BUILD.as_bytes());
    assert!(from_config.status.success());
    assert_eq!(stdout(&from_config), CMAKE_BUILD);

    let cli_wins = run(
        &["trim", "--config", path.as_str(), "--drop-native-progress"],
        CMAKE_BUILD.as_bytes(),
    );
    assert!(cli_wins.status.success());
    assert!(stdout(&cli_wins).contains("native build progress line(s) omitted"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn frontend_build_logs_are_compressed_and_keep_diagnostics_and_summaries() {
    for (name, fixture) in [
        ("webpack", WEBPACK_BUILD),
        ("vite-success", VITE_SUCCESS),
        ("vite-failure", VITE_FAILURE),
        ("nextjs-failure", NEXTJS_FAILURE),
        ("rollup-failure", ROLLUP_FAILURE),
        ("astro-failure", ASTRO_FAILURE),
        ("nuxt-success", NUXT_SUCCESS),
        ("parcel-failure", PARCEL_FAILURE),
    ] {
        let out = run(&["trim", "--stats"], fixture.as_bytes());
        assert!(out.status.success(), "{name}");
        let text = stdout(&out);
        assert!(
            stderr(&out).contains("kind=frontend"),
            "{name}: {}",
            stderr(&out)
        );
        assert!(
            text.contains("frontend build progress line(s) omitted"),
            "{name}"
        );
        assert!(text.len() < fixture.len(), "{name} must be smaller");
    }

    let webpack = run(&["trim", "--stats"], WEBPACK_BUILD.as_bytes());
    let text = stdout(&webpack);
    assert!(!text.contains("Hash: "));
    assert!(!text.contains("Version: webpack 5.91.0"));
    assert!(!text.contains("modules by path ./node_modules/"));
    assert!(text.contains("asset static/js/main.4f2a1c.js"));
    assert!(text.contains("WARNING in ./src/legacy/format.ts 14:9-36"));
    assert!(text.contains(" @ ./src/components/Report.tsx 8:0-52 42:18-30"));
    assert!(text.contains("webpack 5.91.0 compiled with 1 warning in 4210 ms"));

    let vite_success = run(&["trim", "--stats"], VITE_SUCCESS.as_bytes());
    let text = stdout(&vite_success);
    assert!(!text.contains("vite v5.4.8 building for production..."));
    assert!(!text.contains("transforming..."));
    assert!(!text.contains("42 modules transformed"));
    assert!(text.contains("dist/assets/index-9b3d7e.js     142.11 kB"));
    assert!(text.contains("✓ built in 1.42s"));

    let vite = run(&["trim", "--stats"], VITE_FAILURE.as_bytes());
    let text = stdout(&vite);
    assert!(!text.contains("38 modules transformed"));
    assert!(text.contains("[vite:build-import-analysis] Failed to parse source"));
    assert!(text.contains("file: /home/dev/app/src/components/Chart.tsx:12:9"));
    assert!(text.contains("12 |     <svg viewBox=\"0 0 100 100\">"));
    assert!(text.contains("   |          ^"));
    assert!(text.contains("error during build:"));
    assert!(text.contains(
        "Error: Failed to parse source for import analysis because the content contains invalid JS syntax."
    ));

    let nextjs = run(&["trim", "--stats"], NEXTJS_FAILURE.as_bytes());
    let text = stdout(&nextjs);
    assert!(!text.contains("▲ Next.js 14.2.3"));
    assert!(!text.contains("Creating an optimized production build"));
    assert!(!text.contains("Collecting page data"));
    assert!(text.contains("✓ Compiled successfully"));
    assert!(text.contains("✓ Generating static pages (5/5)"));
    assert!(text.contains("Failed to compile."));
    assert!(text.contains("./app/dashboard/page.tsx:12:18"));
    assert!(text.contains("Type error: Property 'name' does not exist on type '{}'."));
    assert!(text.contains("> 12 |   return <h1>{user.name}</h1>;"));
    assert!(text.contains("Next.js build worker exited with code: 1 and signal: null"));

    let rollup = run(&["trim", "--stats"], ROLLUP_FAILURE.as_bytes());
    let text = stdout(&rollup);
    assert!(!text.contains("rollup v4.18.0"));
    assert!(!text.contains("bundles src/main.js"));
    assert!(text.contains("(!) Circular dependency"));
    assert!(text.contains("src/store/user.js -> src/store/index.js -> src/store/user.js"));
    assert!(text.contains("[!] Error: Could not resolve './missing' from src/main.js"));

    let astro = run(&["trim", "--stats"], ASTRO_FAILURE.as_bytes());
    let text = stdout(&astro);
    assert!(text.contains("✘ Failed to generate page /blog/hello"));
    assert!(text.contains("file: /home/dev/app/src/pages/blog/[slug].astro:8:12"));
    assert!(text.contains("Error: Cannot read properties of undefined"));

    let nuxt = run(&["trim", "--stats"], NUXT_SUCCESS.as_bytes());
    let text = stdout(&nuxt);
    assert!(!text.contains("ℹ Building client"));
    assert!(text.contains("✔ Client built in 3214 ms"));
    assert!(text.contains("✨ Build complete!"));

    let parcel = run(&["trim", "--stats"], PARCEL_FAILURE.as_bytes());
    let text = stdout(&parcel);
    assert!(text.contains("@parcel/core: Failed to resolve 'missing-package'"));
    assert!(text.contains("/home/dev/app/src/index.tsx:12:18"));
    assert!(text.contains("Error: Cannot resolve dependency 'missing-package'"));
}

#[test]
fn frontend_kind_and_stats_kind_are_selectable_from_environment() {
    let dir = temp_dir("frontend-env-stats");
    let store = dir.join("stats.jsonl");
    let store_text = store.display().to_string();
    let env = [
        ("TOKPRESS_KIND", "frontend"),
        ("TOKPRESS_STATS_PATH", store_text.as_str()),
    ];

    let out = run_with(
        &["trim", "--stats", "--record"],
        VITE_FAILURE.as_bytes(),
        &env,
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("frontend build progress line(s) omitted"));
    assert!(text.contains("[vite:build-import-analysis] Failed to parse source"));
    assert!(text.contains("file: /home/dev/app/src/components/Chart.tsx:12:9"));
    assert!(stderr(&out).contains("kind=frontend"), "{}", stderr(&out));

    let filtered = run_with(
        &["stats", "--json", "--source", "trim", "--kind", "frontend"],
        b"",
        &env,
    );
    assert!(filtered.status.success(), "{}", stderr(&filtered));
    let value: serde_json::Value =
        serde_json::from_str(stdout(&filtered).trim()).expect("filtered stats JSON");
    assert_eq!(value["requests"], 1);
    assert_eq!(value["by_kind"][0]["kind"], "frontend");
    assert_eq!(value["filters"]["kind"], "frontend");
    assert!(value["saved_tokens"].as_u64().unwrap() > 0);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn frontend_kind_can_be_forced_and_progress_can_be_kept() {
    let forced = run(&["trim", "--kind", "frontend"], WEBPACK_BUILD.as_bytes());
    assert!(forced.status.success());
    assert!(stdout(&forced).contains("frontend build progress line(s) omitted"));
    assert!(!stdout(&forced).contains("modules by path ./node_modules/"));

    let kept = run(
        &["trim", "--kind", "frontend", "--no-drop-frontend-progress"],
        WEBPACK_BUILD.as_bytes(),
    );
    assert!(kept.status.success());
    assert_eq!(stdout(&kept), WEBPACK_BUILD);

    let env_kept = run_with(
        &["trim", "--kind", "frontend"],
        WEBPACK_BUILD.as_bytes(),
        &[("TOKPRESS_DROP_FRONTEND_PROGRESS", "false")],
    );
    assert!(env_kept.status.success());
    assert_eq!(stdout(&env_kept), WEBPACK_BUILD);

    // CLI wins over the environment.
    let cli_wins = run_with(
        &["trim", "--kind", "frontend", "--drop-frontend-progress"],
        WEBPACK_BUILD.as_bytes(),
        &[("TOKPRESS_DROP_FRONTEND_PROGRESS", "false")],
    );
    assert!(cli_wins.status.success());
    assert!(stdout(&cli_wins).contains("frontend build progress line(s) omitted"));

    let unknown = run(&["trim", "--kind", "frontend"], b"just a plain line\n");
    assert!(unknown.status.success());
    assert_eq!(stdout(&unknown), "just a plain line\n");

    // An application log that merely mentions a bundler stays generic.
    let app = b"INFO building frontend with vite\nINFO webpack finished\nINFO server started\n";
    let log = run(&["trim"], app);
    assert!(log.status.success());
    assert_eq!(log.stdout, app);
}

#[test]
fn frontend_progress_switch_honours_config_file() {
    let dir = temp_dir("frontend-config");
    let config = dir.join("config.toml");
    fs::write(
        &config,
        "[trim]\nkind = \"frontend\"\ndrop_frontend_progress = false\n",
    )
    .expect("write config");
    let path = config.display().to_string();

    let from_config = run(
        &["trim", "--config", path.as_str()],
        VITE_SUCCESS.as_bytes(),
    );
    assert!(from_config.status.success());
    assert_eq!(stdout(&from_config), VITE_SUCCESS);

    let cli_wins = run(
        &[
            "trim",
            "--config",
            path.as_str(),
            "--drop-frontend-progress",
        ],
        VITE_SUCCESS.as_bytes(),
    );
    assert!(cli_wins.status.success());
    assert!(stdout(&cli_wins).contains("frontend build progress line(s) omitted"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ruby_tool_logs_are_compressed_and_keep_diagnostics_and_summaries() {
    for (name, fixture) in [
        ("bundle-success", BUNDLE_SUCCESS),
        ("bundle-failure", BUNDLE_FAILURE),
        ("rspec", RSPEC),
        ("rubocop", RUBOCOP),
        ("rake", RAKE_FAILURE),
    ] {
        let out = run(&["trim", "--stats"], fixture.as_bytes());
        assert!(out.status.success(), "{name}");
        let text = stdout(&out);
        assert!(
            stderr(&out).contains("kind=ruby"),
            "{name}: {}",
            stderr(&out)
        );
        assert!(
            text.contains("ruby progress line(s) omitted"),
            "{name}: {text}"
        );
        assert!(text.len() < fixture.len(), "{name} must be smaller");
    }

    let bundle = run(&["trim", "--stats"], BUNDLE_SUCCESS.as_bytes());
    let text = stdout(&bundle);
    assert!(!text.contains("Fetching gem metadata from"));
    assert!(!text.contains("Fetching rake 13.0.6"));
    assert!(!text.contains("Installing rubocop 1.57.2"));
    assert!(text.contains("Bundle complete! 18 Gemfile dependencies, 62 gems now installed."));

    let bundle_failed = run(&["trim", "--stats"], BUNDLE_FAILURE.as_bytes());
    let text = stdout(&bundle_failed);
    assert!(!text.contains("Installing rspec 3.12.0"));
    assert!(text.contains("Bundler could not find compatible versions for gem \"rails\""));
    assert!(text.contains("rails (~> 7.1)"));
    assert!(text.contains("Could not find gem 'rspec (~> 3.99)' in locally installed gems."));
    assert!(text.contains("ERROR: Could not find a valid gem 'rspec' (>= 3.99) in any repository"));

    let rspec = run(&["trim", "--stats"], RSPEC.as_bytes());
    let text = stdout(&rspec);
    assert!(!text.contains("....F"));
    assert!(!text.contains("Finished in 0.42 seconds"));
    assert!(text.contains("Failures:"));
    assert!(text.contains("1) User#validate rejects a blank email"));
    assert!(text.contains("Failure/Error: expect(user).not_to be_valid"));
    assert!(
        text.contains("# ./spec/models/user_spec.rb:42:in `block (3 levels) in <top (required)>'")
    );
    assert!(text.contains("# ./app/models/user.rb:18:in `valid?'"));
    assert!(text.contains("48 examples, 2 failures"));
    assert!(text.contains("Failed examples:"));
    assert!(
        text.contains("rspec ./spec/models/user_spec.rb:38 # User#validate rejects a blank email")
    );
    assert!(text.contains("rspec ./spec/requests/sessions_spec.rb:81"));

    let rubocop = run(&["trim", "--stats"], RUBOCOP.as_bytes());
    let text = stdout(&rubocop);
    assert!(!text.contains("Inspecting 42 files"));
    assert!(text.contains("Offenses:"));
    assert!(text.contains("app/models/user.rb:12:5: C: [Correctable] Style/RedundantReturn"));
    assert!(text.contains("  return user"));
    assert!(text.contains("  ^^^^^^^^^^^"));
    assert!(text.contains("spec/models/user_spec.rb:42:11: W: Lint/UselessAssignment"));
    assert!(text.contains("42 files inspected, 2 offenses detected, 0 offenses corrected"));

    let rake = run(&["trim", "--stats"], RAKE_FAILURE.as_bytes());
    let text = stdout(&rake);
    assert!(!text.contains("** Invoke db:migrate"));
    assert!(text.contains("rake aborted!"));
    assert!(text.contains("NameError: undefined local variable or method `database_url'"));
    assert!(text.contains("/home/dev/app/Rakefile:12:in `block in <top (required)>'"));
    assert!(text.contains("Tasks: TOP => db:migrate => db:load_config"));
}

#[test]
fn ruby_kind_and_stats_kind_are_selectable_from_environment() {
    let dir = temp_dir("ruby-env-stats");
    let store = dir.join("stats.jsonl");
    let store_text = store.display().to_string();
    let env = [
        ("TOKPRESS_KIND", "ruby"),
        ("TOKPRESS_STATS_PATH", store_text.as_str()),
    ];

    let out = run_with(&["trim", "--stats", "--record"], RSPEC.as_bytes(), &env);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("ruby progress line(s) omitted"));
    assert!(text.contains("1) User#validate rejects a blank email"));
    assert!(text.contains("# ./spec/models/user_spec.rb:42:in"));
    assert!(stderr(&out).contains("kind=ruby"), "{}", stderr(&out));

    let filtered = run_with(
        &["stats", "--json", "--source", "trim", "--kind", "ruby"],
        b"",
        &env,
    );
    assert!(filtered.status.success(), "{}", stderr(&filtered));
    let value: serde_json::Value =
        serde_json::from_str(stdout(&filtered).trim()).expect("filtered stats JSON");
    assert_eq!(value["requests"], 1);
    assert_eq!(value["by_kind"][0]["kind"], "ruby");
    assert_eq!(value["filters"]["kind"], "ruby");
    assert!(value["saved_tokens"].as_u64().unwrap() > 0);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ruby_kind_can_be_forced_and_progress_can_be_kept() {
    let forced = run(&["trim", "--kind", "ruby"], RUBOCOP.as_bytes());
    assert!(forced.status.success());
    assert!(stdout(&forced).contains("ruby progress line(s) omitted"));
    assert!(!stdout(&forced).contains("Inspecting 42 files"));

    let kept = run(
        &["trim", "--kind", "ruby", "--no-drop-ruby-progress"],
        RUBOCOP.as_bytes(),
    );
    assert!(kept.status.success());
    assert_eq!(stdout(&kept), RUBOCOP);

    let env_kept = run_with(
        &["trim", "--kind", "ruby"],
        RUBOCOP.as_bytes(),
        &[("TOKPRESS_DROP_RUBY_PROGRESS", "false")],
    );
    assert!(env_kept.status.success());
    assert_eq!(stdout(&env_kept), RUBOCOP);

    // CLI wins over the environment.
    let cli_wins = run_with(
        &["trim", "--kind", "ruby", "--drop-ruby-progress"],
        RUBOCOP.as_bytes(),
        &[("TOKPRESS_DROP_RUBY_PROGRESS", "false")],
    );
    assert!(cli_wins.status.success());
    assert!(stdout(&cli_wins).contains("ruby progress line(s) omitted"));

    let unknown = run(&["trim", "--kind", "ruby"], b"just a plain line\n");
    assert!(unknown.status.success());
    assert_eq!(stdout(&unknown), "just a plain line\n");

    // An application log that merely mentions a Ruby tool stays generic.
    let app = b"INFO building with rspec\nINFO bundle finished\nINFO server started\n";
    let log = run(&["trim"], app);
    assert!(log.status.success());
    assert_eq!(log.stdout, app);
}

#[test]
fn ruby_progress_switch_honours_config_file() {
    let dir = temp_dir("ruby-config");
    let config = dir.join("config.toml");
    fs::write(
        &config,
        "[trim]\nkind = \"ruby\"\ndrop_ruby_progress = false\n",
    )
    .expect("write config");
    let path = config.display().to_string();

    let from_config = run(&["trim", "--config", path.as_str()], RUBOCOP.as_bytes());
    assert!(from_config.status.success());
    assert_eq!(stdout(&from_config), RUBOCOP);

    let cli_wins = run(
        &["trim", "--config", path.as_str(), "--drop-ruby-progress"],
        RUBOCOP.as_bytes(),
    );
    assert!(cli_wins.status.success());
    assert!(stdout(&cli_wins).contains("ruby progress line(s) omitted"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn swift_and_xcode_logs_are_compressed_and_keep_diagnostics_and_summaries() {
    for (name, fixture) in [
        ("swift-success", SWIFT_SUCCESS),
        ("swift-failure", SWIFT_FAILURE),
        ("xcode-failure", XCODE_FAILURE),
        ("swift-test", SWIFT_TEST),
    ] {
        let out = run(&["trim", "--stats"], fixture.as_bytes());
        assert!(out.status.success(), "{name}");
        let text = stdout(&out);
        assert!(
            stderr(&out).contains("kind=swift"),
            "{name}: {}",
            stderr(&out)
        );
        assert!(
            text.contains("swift progress line(s) omitted"),
            "{name}: {text}"
        );
        assert!(text.len() < fixture.len(), "{name} must be smaller");
    }

    let success = stdout(&run(&["trim", "--stats"], SWIFT_SUCCESS.as_bytes()));
    assert!(!success.contains("Fetching https://github.com/apple/swift-log.git"));
    assert!(!success.contains("[1/24] Compiling App Models.swift"));
    assert!(!success.contains("[24/24] Linking App"));
    assert!(success.contains("Resolved 12 packages in 2.31s"));
    assert!(success.contains(
        "Sources/App/API.swift:9:19: warning: variable 'unused' was written to, but never read"
    ));
    assert!(success.contains("Build complete! (8.42s)"));

    let failure = stdout(&run(&["trim", "--stats"], SWIFT_FAILURE.as_bytes()));
    assert!(!failure.contains("[2/9] Compiling App API.swift"));
    assert!(failure.contains("Sources/App/API.swift:14:9: error: cannot find 'client' in scope"));
    assert!(failure.contains("    |         ^~~~~~ cannot find 'client' in scope"));
    assert!(failure.contains("Sources/App/API.swift:14:21: note: did you mean 'self.client'?"));
    assert!(failure.contains("error: swift build failed"));

    let xcode = stdout(&run(&["trim", "--stats"], XCODE_FAILURE.as_bytes()));
    assert!(!xcode.contains("Check dependencies"));
    assert!(!xcode.contains("CreateBuildDirectory "));
    assert!(xcode.contains("=== BUILD TARGET App OF PROJECT App WITH CONFIGURATION Debug ==="));
    assert!(xcode.contains("Sources/App/API.swift:14:9: error: cannot find 'client' in scope"));
    assert!(xcode.contains("** BUILD FAILED **"));
    assert!(xcode.contains("The following build commands failed:"));
    assert!(xcode.contains("CompileSwift normal arm64 (in target 'App' from project 'App')"));
    assert!(xcode.contains("(1 failure)"));

    let tests = stdout(&run(&["trim", "--stats"], SWIFT_TEST.as_bytes()));
    assert!(!tests.contains("testAcceptsValidEmail]' passed (0.002 seconds)."));
    assert!(tests.contains(
        "Test Case '-[AppTests.UserTests testRejectsBlankEmail]' failed (0.011 seconds)."
    ));
    assert!(tests.contains("Tests/AppTests/UserTests.swift:42: error:"));
    assert!(tests.contains("XCTAssertEqual failed"));
    assert!(tests.contains("Executed 3 tests, with 1 failure (1 unexpected)"));
}

#[test]
fn swift_kind_and_stats_kind_are_selectable_from_environment() {
    let dir = temp_dir("swift-env-stats");
    let store = dir.join("stats.jsonl");
    let store_text = store.display().to_string();
    let env = [
        ("TOKPRESS_KIND", "swift"),
        ("TOKPRESS_STATS_PATH", store_text.as_str()),
    ];

    let out = run_with(
        &["trim", "--stats", "--record"],
        SWIFT_TEST.as_bytes(),
        &env,
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("swift progress line(s) omitted"));
    assert!(text.contains(
        "Test Case '-[AppTests.UserTests testRejectsBlankEmail]' failed (0.011 seconds)."
    ));
    assert!(text.contains("UserTests.swift:42: error:"));
    assert!(stderr(&out).contains("kind=swift"), "{}", stderr(&out));

    let filtered = run_with(
        &["stats", "--json", "--source", "trim", "--kind", "swift"],
        b"",
        &env,
    );
    assert!(filtered.status.success(), "{}", stderr(&filtered));
    let value: serde_json::Value =
        serde_json::from_str(stdout(&filtered).trim()).expect("filtered stats JSON");
    assert_eq!(value["requests"], 1);
    assert_eq!(value["by_kind"][0]["kind"], "swift");
    assert_eq!(value["filters"]["kind"], "swift");
    assert!(value["saved_tokens"].as_u64().unwrap() > 0);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn swift_kind_can_be_forced_and_progress_can_be_kept() {
    let forced = run(&["trim", "--kind", "swift"], SWIFT_FAILURE.as_bytes());
    assert!(forced.status.success());
    assert!(stdout(&forced).contains("swift progress line(s) omitted"));
    assert!(!stdout(&forced).contains("[2/9] Compiling App API.swift"));

    let kept = run(
        &["trim", "--kind", "swift", "--no-drop-swift-progress"],
        SWIFT_FAILURE.as_bytes(),
    );
    assert!(kept.status.success());
    assert_eq!(stdout(&kept), SWIFT_FAILURE);

    let env_kept = run_with(
        &["trim", "--kind", "swift"],
        SWIFT_FAILURE.as_bytes(),
        &[("TOKPRESS_DROP_SWIFT_PROGRESS", "false")],
    );
    assert!(env_kept.status.success());
    assert_eq!(stdout(&env_kept), SWIFT_FAILURE);

    // CLI wins over the environment.
    let cli_wins = run_with(
        &["trim", "--kind", "swift", "--drop-swift-progress"],
        SWIFT_FAILURE.as_bytes(),
        &[("TOKPRESS_DROP_SWIFT_PROGRESS", "false")],
    );
    assert!(cli_wins.status.success());
    assert!(stdout(&cli_wins).contains("swift progress line(s) omitted"));

    let unknown = run(&["trim", "--kind", "swift"], b"just a plain line\n");
    assert!(unknown.status.success());
    assert_eq!(stdout(&unknown), "just a plain line\n");

    // An application log that merely mentions Swift stays generic.
    let app = b"INFO building with swift\nINFO swift build finished\nINFO server started\n";
    let log = run(&["trim"], app);
    assert!(log.status.success());
    assert_eq!(log.stdout, app);
}

#[test]
fn swift_progress_switch_honours_config_file() {
    let dir = temp_dir("swift-config");
    let config = dir.join("config.toml");
    fs::write(
        &config,
        "[trim]\nkind = \"swift\"\ndrop_swift_progress = false\n",
    )
    .expect("write config");
    let path = config.display().to_string();

    let from_config = run(
        &["trim", "--config", path.as_str()],
        SWIFT_FAILURE.as_bytes(),
    );
    assert!(from_config.status.success());
    assert_eq!(stdout(&from_config), SWIFT_FAILURE);

    let cli_wins = run(
        &["trim", "--config", path.as_str(), "--drop-swift-progress"],
        SWIFT_FAILURE.as_bytes(),
    );
    assert!(cli_wins.status.success());
    assert!(stdout(&cli_wins).contains("swift progress line(s) omitted"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn terraform_logs_are_compressed_and_keep_failures_and_summaries() {
    for (name, fixture) in [
        ("plan", TERRAFORM_PLAN),
        ("failure", TERRAFORM_FAILURE),
        ("apply", TERRAFORM_APPLY),
    ] {
        let out = run(&["trim", "--stats"], fixture.as_bytes());
        assert!(out.status.success(), "{name}");
        let text = stdout(&out);
        assert!(
            stderr(&out).contains("kind=terraform"),
            "{name}: {}",
            stderr(&out)
        );
        assert!(
            text.contains("terraform progress line(s) omitted"),
            "{name}"
        );
        assert!(text.len() < fixture.len(), "{name} must be smaller");
    }

    let plan = run(&["trim", "--stats"], TERRAFORM_PLAN.as_bytes());
    let text = stdout(&plan);
    assert!(!text.contains("data.aws_caller_identity.current: Reading..."));
    assert!(!text.contains("aws_instance.web: Refreshing state..."));
    assert!(text.contains("Terraform will perform the following actions:"));
    assert!(text.contains("~ instance_type = \"t3.micro\" -> \"t3.small\" # forces replacement"));
    assert!(text.contains("# aws_s3_bucket.assets will be created"));
    assert!(text.contains("Plan: 1 to add, 1 to change, 0 to destroy."));

    let failure = run(&["trim", "--stats"], TERRAFORM_FAILURE.as_bytes());
    let text = stdout(&failure);
    assert!(text.contains("│ Error: Invalid value for variable"));
    assert!(text.contains("│   on variables.tf line 7, in variable \"instance_type\":"));
    assert!(text.contains("│    7:   default = \"t3.micro\""));
    assert!(text.contains("Error: Failed to query available provider packages"));
    assert!(text.contains("  on main.tf line 12, in terraform {"));
    assert!(text.contains("  12:   required_providers {"));
    assert!(text.contains("Plan: 1 to add, 0 to change, 1 to destroy."));

    let apply = run(&["trim", "--stats"], TERRAFORM_APPLY.as_bytes());
    let text = stdout(&apply);
    assert!(!text.contains("Still creating..."));
    assert!(!text.contains("Creation complete after"));
    assert!(text.contains("Apply complete! Resources: 3 added, 0 changed, 0 destroyed."));
    assert!(text.contains("Outputs:"));
    assert!(text.contains("instance_ip = \"203.0.113.10\""));
}

#[test]
fn terraform_kind_can_be_forced_and_progress_can_be_kept() {
    let forced = run(&["trim", "--kind", "terraform"], TERRAFORM_APPLY.as_bytes());
    assert!(forced.status.success());
    assert!(stdout(&forced).contains("Apply complete! Resources: 3 added"));
    assert!(!stdout(&forced).contains("Still creating..."));

    let kept = run(
        &[
            "trim",
            "--kind",
            "terraform",
            "--no-drop-terraform-progress",
        ],
        TERRAFORM_APPLY.as_bytes(),
    );
    assert!(kept.status.success());
    assert_eq!(stdout(&kept), TERRAFORM_APPLY);

    let env_kept = run_with(
        &["trim", "--kind", "terraform"],
        TERRAFORM_APPLY.as_bytes(),
        &[("TOKPRESS_DROP_TERRAFORM_PROGRESS", "false")],
    );
    assert!(env_kept.status.success());
    assert_eq!(stdout(&env_kept), TERRAFORM_APPLY);

    // CLI wins over the environment.
    let cli_wins = run_with(
        &["trim", "--kind", "terraform", "--drop-terraform-progress"],
        TERRAFORM_APPLY.as_bytes(),
        &[("TOKPRESS_DROP_TERRAFORM_PROGRESS", "false")],
    );
    assert!(cli_wins.status.success());
    assert!(stdout(&cli_wins).contains("terraform progress line(s) omitted"));

    let unknown = run(&["trim", "--kind", "terraform"], b"just a plain line\n");
    assert!(unknown.status.success());
    assert_eq!(stdout(&unknown), "just a plain line\n");

    // An application log that merely mentions terraform stays a generic log.
    let app = b"INFO deploying with terraform\nINFO terraform plan finished\nINFO server started\n";
    let log = run(&["trim"], app);
    assert!(log.status.success());
    assert_eq!(log.stdout, app);
}

#[test]
fn terraform_progress_switch_honours_config_file() {
    let dir = temp_dir("terraform-config");
    let config = dir.join("config.toml");
    fs::write(
        &config,
        "[trim]\nkind = \"terraform\"\ndrop_terraform_progress = false\n",
    )
    .expect("write config");
    let path = config.display().to_string();

    let from_config = run(
        &["trim", "--config", path.as_str()],
        TERRAFORM_APPLY.as_bytes(),
    );
    assert!(from_config.status.success());
    assert_eq!(stdout(&from_config), TERRAFORM_APPLY);

    let cli_wins = run(
        &[
            "trim",
            "--config",
            path.as_str(),
            "--drop-terraform-progress",
        ],
        TERRAFORM_APPLY.as_bytes(),
    );
    assert!(cli_wins.status.success());
    assert!(stdout(&cli_wins).contains("terraform progress line(s) omitted"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn kubectl_logs_are_compressed_and_keep_warnings_conflicts_and_summaries() {
    for (name, fixture) in [
        ("rollout", KUBECTL_ROLLOUT),
        ("apply", KUBECTL_APPLY),
        ("describe", KUBECTL_DESCRIBE),
        ("port-forward", KUBECTL_PORTFORWARD),
    ] {
        let out = run(&["trim", "--stats"], fixture.as_bytes());
        assert!(out.status.success(), "{name}");
        let text = stdout(&out);
        assert!(
            stderr(&out).contains("kind=kubernetes"),
            "{name}: {}",
            stderr(&out)
        );
        assert!(
            text.contains("kubernetes progress line(s) omitted"),
            "{name}"
        );
        assert!(text.len() < fixture.len(), "{name} must be smaller");
    }

    let rollout = run(&["trim", "--stats"], KUBECTL_ROLLOUT.as_bytes());
    assert!(!stdout(&rollout).contains("Waiting for deployment"));
    assert!(stdout(&rollout).contains("deployment \"web\" successfully rolled out"));

    let apply = run(&["trim", "--stats"], KUBECTL_APPLY.as_bytes());
    let text = stdout(&apply);
    assert!(!text.contains("deployment.apps/web unchanged"));
    assert!(text.contains("service/api created"));
    assert!(text.contains("Error from server (Conflict): error when applying patch:"));
    assert!(text.contains("  at spec.template.spec.containers[name=\"api\"].image"));
    assert!(text.contains("Invalid value"));

    let describe = run(&["trim", "--stats"], KUBECTL_DESCRIBE.as_bytes());
    let text = stdout(&describe);
    assert!(!text.contains("Successfully assigned default/web"));
    assert!(!text.contains("Created container web"));
    assert!(text.contains("Warning  BackOff"));
    assert!(text.contains("Warning  Unhealthy"));
    assert!(text.contains("Warning  FailedMount"));
    assert!(text.contains("prober.go:121"));
    assert!(text.contains("Exit Code:    1"));
    assert!(text.contains("Ready          False"));

    let portforward = run(&["trim", "--stats"], KUBECTL_PORTFORWARD.as_bytes());
    let text = stdout(&portforward);
    assert!(!text.contains("Handling connection for"));
    assert!(text.contains("Forwarding from 127.0.0.1:18080 -> 8080"));
    assert!(text.contains("error: lost connection to pod"));
}

#[test]
fn kubernetes_kind_can_be_forced_and_progress_can_be_kept() {
    let forced = run(
        &["trim", "--kind", "kubernetes"],
        KUBECTL_ROLLOUT.as_bytes(),
    );
    assert!(forced.status.success());
    assert!(stdout(&forced).contains("kubernetes progress line(s) omitted"));

    let kept = run(
        &[
            "trim",
            "--kind",
            "kubernetes",
            "--no-drop-kubernetes-progress",
        ],
        KUBECTL_APPLY.as_bytes(),
    );
    assert!(kept.status.success());
    assert_eq!(stdout(&kept), KUBECTL_APPLY);

    let env_kept = run_with(
        &["trim", "--kind", "kubernetes"],
        KUBECTL_APPLY.as_bytes(),
        &[("TOKPRESS_DROP_KUBERNETES_PROGRESS", "false")],
    );
    assert!(env_kept.status.success());
    assert_eq!(stdout(&env_kept), KUBECTL_APPLY);

    // CLI wins over the environment.
    let cli_wins = run_with(
        &["trim", "--kind", "kubernetes", "--drop-kubernetes-progress"],
        KUBECTL_APPLY.as_bytes(),
        &[("TOKPRESS_DROP_KUBERNETES_PROGRESS", "false")],
    );
    assert!(cli_wins.status.success());
    assert!(stdout(&cli_wins).contains("kubernetes progress line(s) omitted"));

    let app = b"INFO deploying via kubernetes\nINFO kubectl apply finished\nINFO server started\n";
    let log = run(&["trim"], app);
    assert!(log.status.success());
    assert_eq!(log.stdout, app);
}

#[test]
fn kubernetes_progress_switch_honours_config_file() {
    let dir = temp_dir("kubernetes-config");
    let config = dir.join("config.toml");
    fs::write(
        &config,
        "[trim]\nkind = \"kubernetes\"\ndrop_kubernetes_progress = false\n",
    )
    .expect("write config");
    let path = config.display().to_string();

    let from_config = run(
        &["trim", "--config", path.as_str()],
        KUBECTL_APPLY.as_bytes(),
    );
    assert!(from_config.status.success());
    assert_eq!(stdout(&from_config), KUBECTL_APPLY);

    let cli_wins = run(
        &[
            "trim",
            "--config",
            path.as_str(),
            "--drop-kubernetes-progress",
        ],
        KUBECTL_APPLY.as_bytes(),
    );
    assert!(cli_wins.status.success());
    assert!(stdout(&cli_wins).contains("kubernetes progress line(s) omitted"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn diagnostics_are_compressed_and_keep_errors_locations_and_summaries() {
    let tsc = run(&["trim", "--stats"], TSC.as_bytes());
    assert!(tsc.status.success());
    let text = stdout(&tsc);
    assert!(
        stderr(&tsc).contains("kind=diagnostics"),
        "{}",
        stderr(&tsc)
    );
    assert!(text.contains("diagnostic context line(s) omitted"));
    assert!(text.contains(
        "src/app.ts:12:7 - error TS2322: Type 'string' is not assignable to type 'number'."
    ));
    assert!(text.contains(
        "src/server.ts:14:11 - error TS7006: Parameter 'req' implicitly has an 'any' type."
    ));
    assert!(text.contains("Found 4 errors in 2 files."));
    assert!(!text.contains("const port: number = process.env.PORT;"));
    assert!(text.len() < TSC.len(), "output must be smaller");

    let ruff = run(&["trim", "--stats"], RUFF.as_bytes());
    assert!(ruff.status.success());
    let text = stdout(&ruff);
    assert!(
        stderr(&ruff).contains("kind=diagnostics"),
        "{}",
        stderr(&ruff)
    );
    assert!(text.contains("src/app.py:1:8: F401 [*] `os` imported but unused"));
    assert!(text.contains(
        "src/server.py:18:9: B008 Do not perform function call `open` in argument defaults"
    ));
    assert!(text.contains("  = help: Remove unused import: `os`"));
    assert!(text.contains("Found 4 errors."));
    assert!(!text.contains("import os"));
    assert!(text.len() < RUFF.len(), "output must be smaller");

    for (name, fixture) in [("eslint", ESLINT), ("mypy", MYPY)] {
        let out = run(&["trim", "--stats"], fixture.as_bytes());
        assert!(out.status.success(), "{name}");
        assert!(
            stderr(&out).contains("kind=diagnostics"),
            "{name}: {}",
            stderr(&out)
        );
        assert_eq!(stdout(&out), fixture, "{name} must pass through unchanged");
    }
}

#[test]
fn diagnostics_kind_can_be_forced_and_opt_out_keeps_excerpts() {
    let forced = run(&["trim", "--kind", "diagnostics"], TSC.as_bytes());
    assert!(forced.status.success());
    let text = stdout(&forced);
    assert!(text.contains("error TS2322"));
    assert!(!text.contains("const port: number = process.env.PORT;"));

    let kept = run(
        &[
            "trim",
            "--kind",
            "diagnostics",
            "--no-drop-diagnostic-context",
        ],
        TSC.as_bytes(),
    );
    assert!(kept.status.success());
    assert_eq!(stdout(&kept), TSC);

    let unknown = run(&["trim", "--kind", "diagnostics"], b"just a plain line\n");
    assert!(unknown.status.success());
    assert_eq!(stdout(&unknown), "just a plain line\n");

    // A generic error log must not be reclassified or rewritten.
    let app = b"INFO starting\nERROR database is down\nWARN retrying\n";
    let log = run(&["trim"], app);
    assert!(log.status.success());
    assert_eq!(log.stdout, app);
}

#[test]
fn test_runner_kind_can_be_forced_and_passes_can_be_kept() {
    let kept = run(
        &["trim", "--kind", "test", "--no-drop-passing-tests"],
        PYTEST.as_bytes(),
    );
    assert!(kept.status.success());
    let text = stdout(&kept);
    assert!(text.contains("test_health PASSED"));
    assert!(text.contains("test_default_port PASSED"));
    assert!(text.contains("FAILED tests/test_api.py::test_timeout"));

    let unknown = run(&["trim", "--kind", "test"], b"just a plain line\n");
    assert!(unknown.status.success());
    assert_eq!(stdout(&unknown), "just a plain line\n");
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

#[test]
fn trim_records_savings_and_stats_reports_them() {
    let dir = temp_dir("stats-report");
    let store = dir.join("nested").join("stats.jsonl");
    let store_text = store.display().to_string();

    let trim = run_with(
        &["trim", "--record"],
        CARGO.as_bytes(),
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(trim.status.success());
    assert!(store.is_file(), "trim --record must create the store");

    let report = run_with(
        &["stats"],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(report.status.success());
    let text = stdout(&report);
    assert!(text.contains(&format!("store: {store_text}")), "{text}");
    assert!(text.contains("requests: 1 (trim 1, proxy 0)"), "{text}");
    assert!(text.contains("tokens:"), "{text}");
    assert!(text.contains("bytes:"), "{text}");
    assert!(text.contains("cargo"), "{text}");
    assert!(!text.contains("no requests recorded yet"), "{text}");

    let json = run_with(
        &["stats", "--json"],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(json.status.success());
    let value: serde_json::Value =
        serde_json::from_str(stdout(&json).trim()).expect("stats --json report");
    assert_eq!(value["path"], store_text);
    assert_eq!(value["requests"], 1);
    assert_eq!(value["trim"]["requests"], 1);
    assert_eq!(value["proxy"]["requests"], 0);
    assert_eq!(value["by_kind"][0]["kind"], "cargo");
    assert_eq!(value["tool_outputs"], 0);
    assert_eq!(value["pruned_results"], 0);
    assert_eq!(value["deduped_reads"], 0);
    let saved = value["saved_tokens"].as_u64().expect("saved tokens");
    assert!(saved > 0, "measured savings must be positive: {value}");
    assert_eq!(
        value["saved_tokens"],
        value["before_tokens"].as_u64().unwrap() - value["after_tokens"].as_u64().unwrap()
    );

    let path = run_with(
        &["stats", "--path"],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(path.status.success());
    assert_eq!(stdout(&path).trim(), store_text);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn calibrate_by_profile_suggests_and_applies_per_model_divisors() {
    use tokpress::stats::{Source, StatsEntry, StatsStore, TokenUsage};

    let dir = temp_dir("calibrate-profiles");
    let store = dir.join("stats.jsonl");
    let store_text = store.display().to_string();
    let config = dir.join("config.toml");
    let config_text = config.display().to_string();
    fs::write(
        &config,
        "# keep me\n[trim]\nkind = \"auto\"\n\n[estimate]\nchars_per_token = 4\n",
    )
    .expect("write config");

    let stats_store = StatsStore::new(&store);
    for _ in 0..2 {
        stats_store
            .record(
                &StatsEntry::new(Source::Proxy, "/v1/chat/completions", 200, 100, 800, 400)
                    .with_divisor(4)
                    .with_usage(Some(TokenUsage::new(150, 20, 0)))
                    .with_profile(Some("OpenAI"), Some("GPT-4o")),
            )
            .expect("record openai usage");
    }
    stats_store
        .record(
            &StatsEntry::new(Source::Proxy, "/v1/messages", 300, 100, 1200, 400)
                .with_divisor(4)
                .with_usage(Some(TokenUsage::new(50, 5, 0)))
                .with_profile(Some("anthropic"), Some("claude-3.5-sonnet")),
        )
        .expect("record anthropic usage");

    let report = run_with(
        &[
            "calibrate",
            "--by-profile",
            "--config",
            config_text.as_str(),
        ],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(report.status.success(), "{}", stderr(&report));
    let text = stdout(&report);
    assert!(text.contains("tokpress calibrate (by profile)"), "{text}");
    assert!(text.contains("profile: openai/gpt-4o"), "{text}");
    assert!(text.contains("suggested: 3 chars/token"), "{text}");
    assert!(
        text.contains("profile: anthropic/claude-3.5-sonnet"),
        "{text}"
    );
    assert!(text.contains("suggested: 8 chars/token"), "{text}");
    assert!(!text.contains("sk-"), "must stay secret-free: {text}");

    let json = run_with(
        &["calibrate", "--by-profile", "--json"],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(json.status.success(), "{}", stderr(&json));
    let value: serde_json::Value = serde_json::from_slice(&json.stdout).expect("profile JSON");
    let profiles = value["profiles"].as_array().expect("profiles array");
    assert_eq!(profiles.len(), 2);
    let openai = profiles
        .iter()
        .find(|item| item["profile"] == "openai/gpt-4o")
        .expect("openai profile");
    assert_eq!(openai["suggested_chars_per_token"], 3);
    assert_eq!(openai["current_chars_per_token"], 4);
    assert_eq!(openai["requests"], 2);
    assert_eq!(value["applied"], false);

    let stats = run_with(
        &["stats"],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(stats.status.success());
    assert!(stdout(&stats).contains("by profile:"));
    assert!(stdout(&stats).contains("openai/gpt-4o"));

    // --apply writes profile entries, preserving the existing file.
    let applied = run_with(
        &[
            "calibrate",
            "--by-profile",
            "--apply",
            "--config",
            config_text.as_str(),
        ],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(applied.status.success(), "{}", stderr(&applied));
    assert!(stdout(&applied).contains("[estimate.profiles]"));
    let written = fs::read_to_string(&config).expect("read config");
    assert!(
        written
            .starts_with("# keep me\n[trim]\nkind = \"auto\"\n\n[estimate]\nchars_per_token = 4\n"),
        "{written}"
    );
    assert!(written.contains("[estimate.profiles]"), "{written}");
    assert!(written.contains("openai/gpt-4o = 3"), "{written}");
    assert!(
        written.contains("anthropic/claude-3.5-sonnet = 8"),
        "{written}"
    );

    let again = run_with(
        &[
            "calibrate",
            "--by-profile",
            "--apply",
            "--config",
            config_text.as_str(),
        ],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(again.status.success(), "{}", stderr(&again));
    assert!(stdout(&again).contains("config already matches"));
    assert_eq!(fs::read_to_string(&config).unwrap(), written);

    // With no provider usage the command fails clearly; JSON stays empty.
    let empty_store = dir.join("empty.jsonl");
    let empty_text = empty_store.display().to_string();
    let empty = run_with(
        &["calibrate", "--by-profile"],
        b"",
        &[("TOKPRESS_STATS_PATH", empty_text.as_str())],
    );
    assert_eq!(empty.status.code(), Some(1));
    assert!(stderr(&empty).contains("no provider-reported usage"));
    let empty_json = run_with(
        &["calibrate", "--by-profile", "--json"],
        b"",
        &[("TOKPRESS_STATS_PATH", empty_text.as_str())],
    );
    assert_eq!(empty_json.status.code(), Some(1));
    let value: serde_json::Value =
        serde_json::from_slice(&empty_json.stdout).expect("empty profile JSON");
    assert_eq!(value["profiles"].as_array().unwrap().len(), 0);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stats_skips_corrupt_lines_and_reports_an_empty_store() {
    let dir = temp_dir("stats-corrupt");
    let store = dir.join("stats.jsonl");
    let store_text = store.display().to_string();

    let empty = run_with(
        &["stats"],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(empty.status.success());
    assert!(stdout(&empty).contains("no requests recorded yet"));

    let trim = run_with(
        &["trim", "--record"],
        CARGO.as_bytes(),
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(trim.status.success());
    let mut text = fs::read_to_string(&store).expect("read store");
    text.push_str("this is not json\n{\"v\":999}\n");
    fs::write(&store, text).expect("write corrupt store");

    let report = run_with(
        &["stats"],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(report.status.success());
    let report = stdout(&report);
    assert!(report.contains("requests: 1 (trim 1, proxy 0)"), "{report}");
    assert!(report.contains("skipped: 2 malformed line(s)"), "{report}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stats_filters_and_csv_export_use_the_real_binary() {
    use tokpress::stats::{Source, StatsEntry, StatsStore, TokenUsage};

    let dir = temp_dir("stats-filters");
    let store = dir.join("stats.jsonl");
    let store_text = store.display().to_string();
    let env = [("TOKPRESS_STATS_PATH", store_text.as_str())];

    // Real CLI runs: the cargo failure diagnostics must still survive trim.
    let cargo = run_with(&["trim", "--record"], CARGO.as_bytes(), &env);
    assert!(cargo.status.success());
    assert!(
        stdout(&cargo).contains("error[E0425]"),
        "compression must keep the failure diagnostic"
    );
    let json = run_with(
        &["trim", "--record", "--kind", "json"],
        JSON.as_bytes(),
        &env,
    );
    assert!(json.status.success());
    StatsStore::new(&store)
        .record(
            &StatsEntry::new(Source::Proxy, "/v1/chat/completions", 200, 100, 800, 400)
                .with_usage(Some(TokenUsage::new(150, 25, 40))),
        )
        .expect("record proxy measurement");

    let filtered = run_with(
        &["stats", "--json", "--source", "trim", "--kind", "cargo"],
        b"",
        &env,
    );
    assert!(filtered.status.success(), "{}", stderr(&filtered));
    let value: serde_json::Value =
        serde_json::from_str(stdout(&filtered).trim()).expect("filtered stats JSON");
    assert_eq!(value["requests"], 1);
    assert_eq!(value["trim"]["requests"], 1);
    assert_eq!(value["proxy"]["requests"], 0);
    assert_eq!(value["by_kind"][0]["kind"], "cargo");
    assert_eq!(value["filters"]["source"], "trim");
    assert_eq!(value["filters"]["kind"], "cargo");
    assert_eq!(value["filtered_lines"], 2);
    assert!(value["saved_tokens"].as_u64().unwrap() > 0);

    let text = run_with(&["stats", "--source", "proxy", "--since", "7d"], b"", &env);
    assert!(text.status.success());
    let text = stdout(&text);
    assert!(text.contains("filters: source=proxy since=7d"), "{text}");
    assert!(text.contains("requests: 1 (trim 0, proxy 1)"), "{text}");
    assert!(text.contains("filtered: 2 line(s) excluded"), "{text}");
    assert!(
        text.contains("provider usage: 1 request(s), input 150 tokens, output 25, cached 40"),
        "{text}"
    );
    assert!(
        text.contains(
            "calibration: estimate 100 vs actual input 150 tokens (1.50x actual/estimate)"
        ),
        "{text}"
    );

    let proxy_json = run_with(&["stats", "--json", "--source", "proxy"], b"", &env);
    assert!(proxy_json.status.success(), "{}", stderr(&proxy_json));
    let proxy_value: serde_json::Value =
        serde_json::from_str(stdout(&proxy_json).trim()).expect("proxy stats JSON");
    assert_eq!(proxy_value["usage"]["requests"], 1);
    assert_eq!(proxy_value["usage"]["input_tokens"], 150);
    assert_eq!(proxy_value["usage"]["output_tokens"], 25);
    assert_eq!(proxy_value["usage"]["cached_input_tokens"], 40);
    assert_eq!(proxy_value["usage"]["estimated_input_tokens"], 100);
    assert_eq!(proxy_value["usage"]["actual_to_estimate_ratio"], 1.5);
    assert_eq!(proxy_value["proxy"]["usage"]["requests"], 1);
    assert_eq!(proxy_value["trim"]["usage"]["requests"], 0);

    let empty = run_with(
        &["stats", "--source", "trim", "--kind", "never-used"],
        b"",
        &env,
    );
    assert!(empty.status.success());
    let empty = stdout(&empty);
    assert!(empty.contains("no matching requests recorded"), "{empty}");
    assert!(empty.contains("filtered: 3 line(s) excluded"), "{empty}");

    let csv = run_with(&["stats", "--csv", "--source", "proxy"], b"", &env);
    assert!(csv.status.success(), "{}", stderr(&csv));
    let rows = stdout(&csv);
    assert!(rows.starts_with(&format!("{}\n", tokpress::stats::StatsEntry::CSV_HEADER)));
    assert!(rows.contains(",proxy,/v1/chat/completions,200,100,800,400,0,0,0,150,25,40,,\n"));
    assert!(!rows.contains("error[E0425]"));
    assert!(!rows.contains("Authorization"));
    assert!(!rows.contains("sk-test"));

    let export = dir.join("export.csv");
    let exported = run_with(
        &[
            "stats",
            "--export",
            export.to_str().expect("UTF-8 path"),
            "--source",
            "proxy",
        ],
        b"",
        &env,
    );
    assert!(exported.status.success(), "{}", stderr(&exported));
    assert!(stdout(&exported).is_empty());
    assert!(stderr(&exported).contains("exported 1 entry"));
    assert_eq!(fs::read_to_string(&export).expect("exported CSV"), rows);

    let bad = run_with(&["stats", "--since", "tomorrow"], b"", &env);
    assert_eq!(bad.status.code(), Some(2));
    assert!(stderr(&bad).contains("invalid duration"));
    let conflict = run_with(&["stats", "--json", "--csv"], b"", &env);
    assert_eq!(conflict.status.code(), Some(2));
    assert!(stderr(&conflict).contains("cannot be combined"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn config_file_defaults_are_overridden_by_env_and_cli() {
    let dir = temp_dir("config");
    let store = dir.join("stats.jsonl");
    let config = dir.join("config.toml");
    fs::write(
        &config,
        format!(
            "# Test defaults.\n[trim]\nkind = \"json\"\ncollapse_repeats = false\n\n[stats]\nrecord = true\npath = \"{}\"\n",
            store.display()
        ),
    )
    .expect("write config");
    let config_text = config.display().to_string();

    // The config file selects JSON and pretty JSON is minified.
    let out = run(&["trim", "--config", config_text.as_str()], JSON.as_bytes());
    assert!(out.status.success());
    let trimmed = stdout(&out);
    assert!(trimmed.starts_with('{'), "{trimmed}");
    assert!(
        !trimmed.contains('\n'),
        "JSON should be minified: {trimmed}"
    );
    assert!(trimmed.contains("\"message\":\"database connection failed\""));

    // Environment wins over the config file.
    let out = run_with(
        &["trim", "--config", config_text.as_str(), "--stats"],
        CARGO.as_bytes(),
        &[("TOKPRESS_KIND", "cargo")],
    );
    assert!(out.status.success());
    assert!(stderr(&out).contains("kind=cargo"), "{}", stderr(&out));

    // CLI wins over both.
    let out = run_with(
        &[
            "trim",
            "--config",
            config_text.as_str(),
            "--kind",
            "log",
            "--stats",
        ],
        LOG.as_bytes(),
        &[("TOKPRESS_KIND", "cargo")],
    );
    assert!(out.status.success());
    assert!(stderr(&out).contains("kind=log"), "{}", stderr(&out));

    // The harness sets TOKPRESS_RECORD_STATS=0, so the config's record=true
    // must not write anything: env beats file.
    let out = run(&["trim", "--config", config_text.as_str()], JSON.as_bytes());
    assert!(out.status.success());
    assert!(!store.exists(), "env must override [stats] record");

    // An explicit CLI --record beats the env opt-out and writes to the path
    // from the config file.
    let out = run(
        &["trim", "--config", config_text.as_str(), "--record"],
        JSON.as_bytes(),
    );
    assert!(out.status.success());
    assert!(store.is_file(), "CLI --record must beat the env opt-out");

    let report = run_with(&["stats", "--config", config_text.as_str()], b"", &[]);
    assert!(report.status.success());
    assert!(stdout(&report).contains("requests: 1 (trim 1, proxy 0)"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn broken_config_files_fail_loudly() {
    let dir = temp_dir("bad-config");
    let config = dir.join("bad.toml");
    fs::write(&config, "[trim]\nnot_a_key = true\n").expect("write bad config");
    let output = run(
        &["trim", "--config", &config.display().to_string()],
        b"hello\n",
    );
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("unknown key"),
        "{}",
        stderr(&output)
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn chars_per_token_flag_env_and_config_change_the_estimate() {
    // Four ASCII characters cost one token per character at divisor 1.
    let one = run(&["count", "--chars-per-token", "1"], b"abcd");
    assert!(one.status.success());
    assert_eq!(stdout(&one), "4\n");

    let two = run(&["count", "--chars-per-token=2"], b"abcd");
    assert_eq!(stdout(&two), "2\n");

    let json = run(&["count", "--json", "--chars-per-token", "8"], b"abcd");
    assert!(json.status.success());
    let text = stdout(&json);
    assert!(text.contains("\"tokens\":1"), "{text}");
    assert!(text.contains("\"chars_per_token\":8"), "{text}");

    // Non-ASCII code points still cost one token each at every divisor.
    let mixed = run(
        &["count", "--chars-per-token", "16"],
        "日本語abcd".as_bytes(),
    );
    assert_eq!(stdout(&mixed), "4\n");

    let env = run_with(&["count"], b"abcd", &[("TOKPRESS_CHARS_PER_TOKEN", "2")]);
    assert_eq!(stdout(&env), "2\n");

    let dir = temp_dir("estimate-config");
    let config = dir.join("config.toml");
    fs::write(&config, "[estimate]\nchars_per_token = 1\n").expect("write config");
    let config_text = config.display().to_string();

    let from_config = run(&["count", "--config", config_text.as_str()], b"abcd");
    assert_eq!(stdout(&from_config), "4\n");

    // Environment beats the file; the CLI beats both.
    let from_env = run_with(
        &["count", "--config", config_text.as_str()],
        b"abcd",
        &[("TOKPRESS_CHARS_PER_TOKEN", "2")],
    );
    assert_eq!(stdout(&from_env), "2\n");
    let from_cli = run_with(
        &[
            "count",
            "--config",
            config_text.as_str(),
            "--chars-per-token",
            "4",
        ],
        b"abcd",
        &[("TOKPRESS_CHARS_PER_TOKEN", "2")],
    );
    assert_eq!(stdout(&from_cli), "1\n");

    // The safety guarantee is independent of the divisor: diagnostics survive.
    let trim = run(&["trim", "--chars-per-token", "16"], CARGO.as_bytes());
    assert!(trim.status.success());
    let trimmed = stdout(&trim);
    assert!(trimmed.contains("error[E0425]"), "{trimmed}");
    assert!(trimmed.contains("test result: FAILED"), "{trimmed}");
    assert!(trimmed.contains("src/lib.rs:5:9"), "{trimmed}");

    // An invalid value is a clear usage error, not a silent fallback.
    for value in ["0", "17", "x"] {
        let bad = run(&["count", "--chars-per-token", value], b"abcd");
        assert_eq!(bad.status.code(), Some(2), "{value}");
        assert!(stderr(&bad).contains("chars/token"), "{}", stderr(&bad));
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn calibrate_suggests_and_applies_a_divisor_from_provider_usage() {
    use tokpress::stats::{Source, StatsEntry, StatsStore, TokenUsage};

    let dir = temp_dir("calibrate");
    let store = dir.join("stats.jsonl");
    let store_text = store.display().to_string();
    let config = dir.join("config.toml");
    let config_text = config.display().to_string();
    fs::write(&config, "# keep me\n[trim]\nkind = \"auto\"\n").expect("write config");

    let stats_store = StatsStore::new(&store);
    for _ in 0..2 {
        stats_store
            .record(
                &StatsEntry::new(Source::Proxy, "/v1/chat/completions", 200, 100, 800, 400)
                    .with_divisor(4)
                    .with_usage(Some(TokenUsage::new(80, 20, 0))),
            )
            .expect("record usage");
    }

    let report = run_with(
        &["calibrate", "--config", config_text.as_str()],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(report.status.success(), "{}", stderr(&report));
    let text = stdout(&report);
    assert!(text.contains("provider usage: 2 request(s)"), "{text}");
    assert!(text.contains("input 160 tokens"), "{text}");
    assert!(text.contains("current: 4 chars/token"), "{text}");
    assert!(text.contains("suggested: 5 chars/token"), "{text}");
    assert!(
        !text.contains("sk-"),
        "calibration must stay secret-free: {text}"
    );

    let json = run_with(
        &["calibrate", "--json"],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(json.status.success());
    let value: serde_json::Value = serde_json::from_slice(&json.stdout).expect("calibrate JSON");
    assert_eq!(value["suggested_chars_per_token"], 5);
    assert_eq!(value["current_chars_per_token"], 4);
    assert_eq!(value["applied"], false);

    // The stats report exposes the same suggestion.
    let stats = run_with(
        &["stats"],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(stats.status.success());
    assert!(stdout(&stats).contains("suggested chars/token: 5 (currently 4)"));
    let stats_json = run_with(
        &["stats", "--json"],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    let value: serde_json::Value = serde_json::from_slice(&stats_json.stdout).expect("stats JSON");
    assert_eq!(value["usage"]["suggested_chars_per_token"], 5);

    // --apply updates only the estimate key and preserves the comment.
    let applied = run_with(
        &["calibrate", "--apply", "--config", config_text.as_str()],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(applied.status.success(), "{}", stderr(&applied));
    assert!(stdout(&applied).contains("wrote [estimate] chars_per_token = 5"));
    let written = fs::read_to_string(&config).expect("read config");
    assert!(
        written.starts_with("# keep me\n[trim]\nkind = \"auto\"\n"),
        "{written}"
    );
    assert!(
        written.contains("[estimate]\nchars_per_token = 5"),
        "{written}"
    );

    let again = run_with(
        &["calibrate", "--apply", "--config", config_text.as_str()],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(again.status.success());
    assert!(stdout(&again).contains("config already matches (5 chars/token)"));
    assert_eq!(fs::read_to_string(&config).unwrap(), written);

    // No provider usage: a clear error, and JSON still reports null.
    let empty_store = dir.join("empty.jsonl");
    let empty_text = empty_store.display().to_string();
    let empty = run_with(
        &["calibrate"],
        b"",
        &[("TOKPRESS_STATS_PATH", empty_text.as_str())],
    );
    assert_eq!(empty.status.code(), Some(1));
    assert!(stderr(&empty).contains("no provider-reported usage"));
    let empty_json = run_with(
        &["calibrate", "--json"],
        b"",
        &[("TOKPRESS_STATS_PATH", empty_text.as_str())],
    );
    assert_eq!(empty_json.status.code(), Some(1));
    let value: serde_json::Value =
        serde_json::from_slice(&empty_json.stdout).expect("empty calibrate JSON");
    assert_eq!(value["suggested_chars_per_token"], serde_json::Value::Null);

    // --apply can create a missing config file at an explicit path.
    let fresh = dir.join("fresh.toml");
    let created = run_with(
        &[
            "calibrate",
            "--apply",
            "--config",
            fresh.display().to_string().as_str(),
        ],
        b"",
        &[("TOKPRESS_STATS_PATH", store_text.as_str())],
    );
    assert!(created.status.success(), "{}", stderr(&created));
    assert!(fs::read_to_string(&fresh)
        .unwrap()
        .contains("[estimate]\nchars_per_token = 5"));

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn count_uses_an_exact_tokenizer_command_with_precedence() {
    let dir = temp_dir("exact-count");
    let bytes = write_script(&dir, "bytes.sh", "wc -c | tr -d ' '");
    let bytes_path = bytes.to_str().expect("utf-8 script path");

    let direct = run(&["count", "--tokenizer-command", bytes_path], b"hello");
    assert!(direct.status.success(), "{}", stderr(&direct));
    assert_eq!(stdout(&direct), "5\n");

    let json = run(
        &["count", "--json", "--tokenizer-command", bytes_path],
        b"hello",
    );
    assert!(json.status.success(), "{}", stderr(&json));
    let value: serde_json::Value = serde_json::from_slice(&json.stdout).expect("count JSON");
    assert_eq!(value["tokens"], 5);
    assert_eq!(value["tokenizer"], "command");
    assert_eq!(value["chars"], 5);

    let from_env = run_with(
        &["count"],
        b"hello",
        &[("TOKPRESS_TOKENIZER_COMMAND", bytes_path)],
    );
    assert!(from_env.status.success(), "{}", stderr(&from_env));
    assert_eq!(stdout(&from_env), "5\n");

    let config = dir.join("config.toml");
    fs::write(
        &config,
        format!("[estimate]\ntokenizer_command = \"{bytes_path}\"\n"),
    )
    .expect("write config");
    let config_path = config.to_str().expect("utf-8 config path");
    let from_config = run(&["--config", config_path, "count"], b"hello");
    assert!(from_config.status.success(), "{}", stderr(&from_config));
    assert_eq!(stdout(&from_config), "5\n");

    // CLI wins over the environment, and the opt-out wins over both.
    let ninety_nine = write_script(&dir, "ninety-nine.sh", "cat >/dev/null; echo 99");
    let overridden = run_with(
        &[
            "count",
            "--tokenizer-command",
            ninety_nine.to_str().expect("utf-8 script path"),
        ],
        b"hello",
        &[("TOKPRESS_TOKENIZER_COMMAND", bytes_path)],
    );
    assert!(overridden.status.success(), "{}", stderr(&overridden));
    assert_eq!(stdout(&overridden), "99\n");

    let heuristic = run_with(
        &["count", "--no-tokenizer-command"],
        b"hello",
        &[("TOKPRESS_TOKENIZER_COMMAND", bytes_path)],
    );
    assert!(heuristic.status.success(), "{}", stderr(&heuristic));
    assert_eq!(stdout(&heuristic), "2\n");

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn exact_tokenizer_failures_are_loud_and_secret_free() {
    let dir = temp_dir("exact-count-failure");
    let failing = write_script(
        &dir,
        "failing.sh",
        "cat >/dev/null; echo sk-fake-secret >&2; exit 7",
    );
    let output = run(
        &[
            "count",
            "--tokenizer-command",
            failing.to_str().expect("utf-8 script path"),
        ],
        b"prompt-secret-marker",
    );
    assert_eq!(output.status.code(), Some(1));
    let error = stderr(&output);
    assert!(error.contains("failed with"), "{error}");
    assert!(!error.contains("sk-fake-secret"), "{error}");
    assert!(!error.contains("prompt-secret-marker"), "{error}");
    assert!(stdout(&output).is_empty());

    let invalid = write_script(&dir, "invalid.sh", "cat >/dev/null; printf 'not-a-number'");
    let output = run(
        &[
            "count",
            "--tokenizer-command",
            invalid.to_str().expect("utf-8 script path"),
        ],
        b"hello",
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("non-negative integer"),
        "{}",
        stderr(&output)
    );

    let missing = run(
        &[
            "count",
            "--tokenizer-command",
            "/no/such/tokpress-tokenizer",
        ],
        b"hello",
    );
    assert_eq!(missing.status.code(), Some(1));
    assert!(
        stderr(&missing).contains("cannot start"),
        "{}",
        stderr(&missing)
    );

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn trim_ignores_the_configured_tokenizer_and_keeps_diagnostics() {
    let dir = temp_dir("trim-tokenizer");
    let marker = dir.join("invoked");
    let script = write_script(
        &dir,
        "marker.sh",
        &format!("touch '{}'; cat >/dev/null; echo 1", marker.display()),
    );
    let config = dir.join("config.toml");
    fs::write(
        &config,
        format!(
            "[estimate]\ntokenizer_command = \"{}\"\n",
            script.to_str().expect("utf-8 script path")
        ),
    )
    .expect("write config");

    let output = run(
        &[
            "--config",
            config.to_str().expect("utf-8 config path"),
            "trim",
        ],
        CARGO.as_bytes(),
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("error[E0425]: cannot find value `missing` in this scope"));
    assert!(text.contains("src/lib.rs:5:9"));
    assert!(text.contains("test result: FAILED. 5 passed; 1 failed"));
    assert!(!marker.exists(), "trim must not run the tokenizer command");

    let _ = fs::remove_dir_all(&dir);
}
