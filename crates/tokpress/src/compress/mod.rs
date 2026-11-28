//! The compression pipeline (design layer 1: tool-output trimming).
//!
//! [`compress`] takes raw text from a tool (or a proxy tool-result block) and
//! returns a smaller text that keeps errors, failures and key data intact.
//! The pipeline is deliberately conservative:
//!
//! 1. ANSI escape sequences are stripped (unless disabled, and never for JSON,
//!    where they could be part of a string value).
//! 2. A compressor is chosen: explicit [`Kind`] or auto-detection. Cargo,
//!    other test runners (pytest, `go test`, Jest), grep/ripgrep result lists,
//!    package-manager install logs, container build/pull logs, JVM build-tool
//!    logs (Gradle, Maven, sbt), native C/C++ build logs (CMake, Ninja/Meson,
//!    MSVC), Terraform / OpenTofu init/plan/apply logs, kubectl
//!    rollout/apply/describe/port-forward logs, JavaScript/TypeScript bundler
//!    logs (webpack, Vite, Next.js, Rollup, Astro, Nuxt, Parcel), Ruby toolchain
//!    logs (Bundler, RSpec, RuboCop, Rake), SwiftPM / Xcode build and test logs,
//!    TypeScript / ESLint / Ruff / mypy diagnostics and stack traces from Rust,
//!    Python, Go, the JVM, Node.js and .NET are recognised.
//! 3. If the result is not smaller (by both estimated tokens and bytes) than
//!    the input, the original text is returned unchanged. Compression must
//!    never grow a request.

mod ansi;
mod build;
mod cargo;
mod container;
mod diagnostics;
mod diff;
mod frontend;
mod install;
mod json;
mod kubernetes;
mod log;
mod native;
mod ruby;
mod search;
mod stacktrace;
mod swift;
mod terraform;
mod test;
mod util;

use std::borrow::Cow;

use crate::tokens;

/// Which compressor to use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// Detect from the content (the default).
    #[default]
    Auto,
    /// cargo / rustc build and test output.
    Cargo,
    /// Unified / `git diff` output.
    Diff,
    /// JSON or JSON Lines.
    Json,
    /// Rust, Python, Go, JVM, Node.js or .NET stack traces.
    Stacktrace,
    /// Non-Rust test-runner reports (pytest, `go test`, Jest/Vitest).
    Test,
    /// `grep` / `ripgrep`-style `path:line:content` result lists.
    Search,
    /// Package-manager install logs (npm, pip, Yarn, pnpm).
    Install,
    /// Container build, pull and push logs (Docker, BuildKit, Compose, Podman).
    Container,
    /// JVM build-tool logs (Gradle, Maven, sbt).
    Build,
    /// Native C/C++ build logs (CMake, Ninja/Meson, MSVC).
    Native,
    /// Terraform / OpenTofu init, plan and apply logs.
    Terraform,
    /// kubectl rollout, apply, describe and port-forward logs.
    Kubernetes,
    /// JavaScript/TypeScript bundler logs (webpack, Vite, Next.js, Rollup).
    Frontend,
    /// Ruby toolchain logs (Bundler, RSpec, RuboCop, Rake).
    Ruby,
    /// SwiftPM, xcodebuild and XCTest build/test logs.
    Swift,
    /// TypeScript, ESLint, Ruff and mypy diagnostics.
    Diagnostics,
    /// Anything else: generic log cleanup.
    Log,
}

impl Kind {
    /// Parse a `--kind` value.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "cargo" => Some(Self::Cargo),
            "diff" => Some(Self::Diff),
            "json" => Some(Self::Json),
            "stacktrace" => Some(Self::Stacktrace),
            "test" => Some(Self::Test),
            "search" => Some(Self::Search),
            "install" => Some(Self::Install),
            "container" => Some(Self::Container),
            "build" => Some(Self::Build),
            "native" => Some(Self::Native),
            "terraform" => Some(Self::Terraform),
            "kubernetes" => Some(Self::Kubernetes),
            "frontend" => Some(Self::Frontend),
            "ruby" => Some(Self::Ruby),
            "swift" => Some(Self::Swift),
            "diagnostics" => Some(Self::Diagnostics),
            "log" => Some(Self::Log),
            _ => None,
        }
    }

    /// Stable lower-case name, used in `--stats` output and help.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Cargo => "cargo",
            Self::Diff => "diff",
            Self::Json => "json",
            Self::Stacktrace => "stacktrace",
            Self::Test => "test",
            Self::Search => "search",
            Self::Install => "install",
            Self::Container => "container",
            Self::Build => "build",
            Self::Native => "native",
            Self::Terraform => "terraform",
            Self::Kubernetes => "kubernetes",
            Self::Frontend => "frontend",
            Self::Ruby => "ruby",
            Self::Swift => "swift",
            Self::Diagnostics => "diagnostics",
            Self::Log => "log",
        }
    }
}

/// Options for [`compress`].
///
/// All lossy filters default to enabled for CLI compatibility. Each can be
/// disabled independently; disabling one never disables the safety checks for
/// diagnostics, failures, or user source locations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Compressor selection.
    pub kind: Kind,
    /// Strip ANSI escape sequences before compressing (default: `true`).
    pub strip_ansi: bool,
    /// Omit passing `test ... ok` lines from cargo output (default: `true`).
    pub drop_passing_tests: bool,
    /// Elide long runs of unchanged diff context (default: `true`).
    pub elide_diff_context: bool,
    /// Omit standard-library stack frames (default: `true`).
    pub drop_std_frames: bool,
    /// Omit transient CMake/Ninja/MSVC configure and compile progress
    /// (default: `true`).
    pub drop_native_progress: bool,
    /// Omit transient Terraform/OpenTofu init/plan/apply progress (default: `true`).
    pub drop_terraform_progress: bool,
    /// Omit transient kubectl rollout/apply/describe progress (default: `true`).
    pub drop_kubernetes_progress: bool,
    /// Omit transient JavaScript/TypeScript bundler progress (default: `true`).
    pub drop_frontend_progress: bool,
    /// Omit transient Bundler/RSpec/RuboCop/Rake progress (default: `true`).
    pub drop_ruby_progress: bool,
    /// Omit transient SwiftPM/xcodebuild/XCTest progress (default: `true`).
    pub drop_swift_progress: bool,
    /// Omit source excerpts from compiler/linter diagnostics (default: `true`).
    pub drop_diagnostic_context: bool,
    /// Collapse consecutive repeated lines with a count (default: `true`).
    pub collapse_repeats: bool,
    /// ASCII characters per estimated token used by the never-grow guard
    /// (default: 4). `tokpress calibrate` can suggest a better value.
    pub chars_per_token: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            kind: Kind::Auto,
            strip_ansi: true,
            drop_passing_tests: true,
            elide_diff_context: true,
            drop_std_frames: true,
            drop_native_progress: true,
            drop_terraform_progress: true,
            drop_kubernetes_progress: true,
            drop_frontend_progress: true,
            drop_ruby_progress: true,
            drop_swift_progress: true,
            drop_diagnostic_context: true,
            collapse_repeats: true,
            chars_per_token: tokens::DEFAULT_CHARS_PER_TOKEN,
        }
    }
}

/// Result of a compression pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// Text to use (original text if compression would not help).
    pub text: String,
    /// Compressor that was selected.
    pub kind: Kind,
    /// Whether `text` differs from the input.
    pub trimmed: bool,
}

/// Compress `input` according to `options`.
pub fn compress(input: &str, options: &Options) -> Outcome {
    let prepared: Cow<'_, str> = if options.strip_ansi && options.kind != Kind::Json {
        ansi::strip(input)
    } else {
        Cow::Borrowed(input)
    };

    let kind = match options.kind {
        Kind::Auto => detect(&prepared),
        explicit => explicit,
    };

    let candidate = match kind {
        Kind::Cargo => cargo::compress_with_options(&prepared, options),
        Kind::Diff => diff::compress_with_options(&prepared, options),
        Kind::Json => json::compress(&prepared).unwrap_or_else(|| prepared.to_string()),
        Kind::Stacktrace => stacktrace::compress_with_options(&prepared, options),
        Kind::Test => test::compress_with_options(&prepared, options),
        Kind::Search => search::compress_with_options(&prepared, options),
        Kind::Install => install::compress_with_options(&prepared, options),
        Kind::Container => container::compress_with_options(&prepared, options),
        Kind::Build => build::compress_with_options(&prepared, options),
        Kind::Native => native::compress_with_options(&prepared, options),
        Kind::Terraform => terraform::compress_with_options(&prepared, options),
        Kind::Kubernetes => kubernetes::compress_with_options(&prepared, options),
        Kind::Frontend => frontend::compress_with_options(&prepared, options),
        Kind::Ruby => ruby::compress_with_options(&prepared, options),
        Kind::Swift => swift::compress_with_options(&prepared, options),
        Kind::Diagnostics => diagnostics::compress_with_options(&prepared, options),
        Kind::Log => log::compress_with_options(&prepared, options),
        Kind::Auto => unreachable!("auto detection always resolves to a concrete kind"),
    };

    let before = tokens::estimate_with(input, options.chars_per_token);
    let after = tokens::estimate_with(&candidate, options.chars_per_token);
    if after < before && candidate.len() < input.len() && candidate != input {
        Outcome {
            text: candidate,
            kind,
            trimmed: true,
        }
    } else {
        Outcome {
            text: input.to_string(),
            kind,
            trimmed: false,
        }
    }
}

/// Whether a line carries information that pruning heuristics must retain:
/// errors, warnings, panics, failures, source locations and stack frames.
///
/// Exposed within the crate so conversation pruning uses exactly the same
/// protection rules as the layer-1 compressors.
pub(crate) fn must_keep_line(line: &str) -> bool {
    util::must_keep(line)
}

/// Pick a compressor from the content itself.
pub fn detect(input: &str) -> Kind {
    if json::looks_like(input) {
        Kind::Json
    } else if diff::looks_like(input) {
        Kind::Diff
    } else if container::looks_like(input) {
        // Container logs are checked before the language/test compressors:
        // a build step can contain cargo, npm or test-runner output, but the
        // layer progress around it is what should be removed.
        Kind::Container
    } else if build::looks_like(input) {
        // JVM builds are checked before the language/test/stack-trace
        // compressors: a failed Gradle/Maven/sbt run can contain compiler
        // diagnostics and a traceback, but the task/download progress around
        // them is what should be removed first.
        Kind::Build
    } else if native::looks_like(input) {
        // Native builds can embed compiler diagnostics and test-runner output,
        // but the configure probes and per-object rows around them are what
        // should be removed first.
        Kind::Native
    } else if terraform::looks_like(input) {
        // Terraform plans can embed diffs and provider panics, but the refresh
        // and wait progress around them is what should be removed first.
        Kind::Terraform
    } else if kubernetes::looks_like(input) {
        // kubectl describe can embed diagnostics and a controller panic, but
        // the rollout/lifecycle progress around them is what should go first.
        Kind::Kubernetes
    } else if frontend::looks_like(input) {
        // Bundler output can embed TypeScript diagnostics, test-runner output
        // and Node.js tracebacks; the phase and module progress around them is
        // what should go first, and the frontend compressor keeps every
        // diagnostic and code frame verbatim.
        Kind::Frontend
    } else if ruby::looks_like(input) {
        // Ruby tool output can embed a traceback or test-style diagnostics, but
        // the gem/example/inspection progress around them is what should go
        // first. The Ruby compressor keeps every failure and file:line intact.
        Kind::Ruby
    } else if swift::looks_like(input) {
        // SwiftPM/xcodebuild output can embed compiler diagnostics, test rows
        // and a traceback, but the compile-step and XCTest progress around them
        // is what should go first. The Swift compressor keeps every error,
        // failing case, `file:line` location and build summary verbatim.
        Kind::Swift
    } else if cargo::looks_like(input) {
        Kind::Cargo
    } else if test::looks_like(input) {
        Kind::Test
    } else if search::looks_like(input) {
        Kind::Search
    } else if install::looks_like(input) {
        Kind::Install
    } else if stacktrace::looks_like(input) {
        Kind::Stacktrace
    } else if diagnostics::looks_like(input) {
        Kind::Diagnostics
    } else {
        Kind::Log
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_round_trips() {
        for name in [
            "auto",
            "cargo",
            "diff",
            "json",
            "stacktrace",
            "test",
            "search",
            "install",
            "container",
            "build",
            "native",
            "terraform",
            "kubernetes",
            "frontend",
            "ruby",
            "swift",
            "diagnostics",
            "log",
        ] {
            assert_eq!(Kind::parse(name).map(Kind::as_str), Some(name));
        }
        assert_eq!(Kind::parse("nope"), None);
    }

    #[test]
    fn detects_diff_json_cargo_and_logs() {
        assert_eq!(
            detect("diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n"),
            Kind::Diff
        );
        assert_eq!(detect("{\n  \"a\": 1\n}\n"), Kind::Json);
        assert_eq!(detect("true\n"), Kind::Json);
        assert_eq!(
            detect("{\n  \"snapshot\": \"diff --git a/x b/x\\n--- a/x\\n+++ b/x\"\n}\n"),
            Kind::Json
        );
        assert_eq!(detect("test result: ok. 1 passed; 0 failed\n"), Kind::Cargo);
        assert_eq!(detect("INFO started\n"), Kind::Log);
        assert_eq!(
            detect("thread 'main' panicked at src/main.rs:1:1:\n"),
            Kind::Stacktrace
        );
        assert_eq!(
            detect("tests/test_x.py::test_ok PASSED\n==== 1 passed in 0.1s ====\n"),
            Kind::Test
        );
        assert_eq!(
            detect(
                "src/api.rs:12:use crate::client::Client;\n\
                 src/api.rs:28:pub fn fetch(id: u64) -> User {\n\
                 src/client.rs:7:pub struct Client {\n\
                 src/client.rs:8:    base: String,\n"
            ),
            Kind::Search
        );
    }

    #[test]
    fn search_results_are_detected_before_generic_logs_and_traces() {
        assert_eq!(
            detect(include_str!("../../tests/fixtures/grep_output.txt")),
            Kind::Search
        );
    }

    #[test]
    fn test_runner_reports_are_detected_before_generic_logs_and_traces() {
        assert_eq!(
            detect(include_str!("../../tests/fixtures/pytest_output.txt")),
            Kind::Test
        );
        assert_eq!(
            detect(include_str!("../../tests/fixtures/go_test_output.txt")),
            Kind::Test
        );
        assert_eq!(
            detect(include_str!("../../tests/fixtures/jest_output.txt")),
            Kind::Test
        );
    }

    #[test]
    fn new_stack_trace_layouts_are_detected() {
        for fixture in [
            include_str!("../../tests/fixtures/go_panic_output.txt"),
            include_str!("../../tests/fixtures/java_exception.txt"),
            include_str!("../../tests/fixtures/nodejs_stacktrace.txt"),
            include_str!("../../tests/fixtures/dotnet_exception.txt"),
        ] {
            assert_eq!(detect(fixture), Kind::Stacktrace);
        }
    }

    #[test]
    fn install_logs_are_detected_before_generic_logs_and_traces() {
        assert_eq!(
            detect(include_str!("../../tests/fixtures/npm_install_output.txt")),
            Kind::Install
        );
        assert_eq!(
            detect(include_str!("../../tests/fixtures/pip_install_output.txt")),
            Kind::Install
        );
        assert_eq!(
            detect(
                "Requirement already satisfied: six in /usr/lib/python3/site-packages (1.16.0)\n\
                 Downloading six-1.16.0-py2.py3-none-any.whl (11 kB)\n\
                 Using cached six-1.16.0-py2.py3-none-any.whl (11 kB)\n"
            ),
            Kind::Install
        );
    }

    #[test]
    fn diagnostics_are_detected_but_generic_error_logs_are_not() {
        for fixture in [
            include_str!("../../tests/fixtures/tsc_output.txt"),
            include_str!("../../tests/fixtures/ruff_output.txt"),
            include_str!("../../tests/fixtures/eslint_output.txt"),
            include_str!("../../tests/fixtures/mypy_output.txt"),
        ] {
            assert_eq!(detect(fixture), Kind::Diagnostics);
        }
        assert_eq!(
            detect("INFO starting\nERROR database is down\nWARN retrying\n"),
            Kind::Log
        );
    }

    #[test]
    fn container_logs_are_detected_before_language_and_test_compressors() {
        assert_eq!(
            detect(include_str!("../../tests/fixtures/docker_build_output.txt")),
            Kind::Container
        );
        assert_eq!(
            detect(include_str!("../../tests/fixtures/docker_pull_output.txt")),
            Kind::Container
        );
    }

    #[test]
    fn native_build_logs_are_detected_before_generic_logs_and_traces() {
        for fixture in [
            include_str!("../../tests/fixtures/cmake_build_output.txt"),
            include_str!("../../tests/fixtures/cmake_build_failure.txt"),
            include_str!("../../tests/fixtures/ninja_build_output.txt"),
            include_str!("../../tests/fixtures/msvc_build_failure.txt"),
        ] {
            assert_eq!(detect(fixture), Kind::Native);
        }
        assert_eq!(
            detect("INFO compiling with cmake\nINFO ninja finished\n"),
            Kind::Log
        );
    }

    #[test]
    fn jvm_build_logs_are_detected_before_generic_logs_and_traces() {
        for fixture in [
            include_str!("../../tests/fixtures/gradle_build_output.txt"),
            include_str!("../../tests/fixtures/gradle_build_failure.txt"),
            include_str!("../../tests/fixtures/maven_build_output.txt"),
            include_str!("../../tests/fixtures/maven_build_failure.txt"),
            include_str!("../../tests/fixtures/sbt_build_output.txt"),
        ] {
            assert_eq!(detect(fixture), Kind::Build);
        }
        assert_eq!(
            detect("INFO downloading updates\nINFO downloading models\n"),
            Kind::Log
        );
    }

    #[test]
    fn terraform_logs_are_detected_before_diff_and_stack_trace_compressors() {
        for fixture in [
            include_str!("../../tests/fixtures/terraform_init_output.txt"),
            include_str!("../../tests/fixtures/terraform_plan_output.txt"),
            include_str!("../../tests/fixtures/terraform_plan_failure.txt"),
            include_str!("../../tests/fixtures/terraform_apply_output.txt"),
        ] {
            assert_eq!(detect(fixture), Kind::Terraform);
        }
        assert_eq!(
            detect("INFO deploying with terraform\nINFO terraform plan finished\n"),
            Kind::Log
        );
    }

    #[test]
    fn kubectl_logs_are_detected_before_diagnostics_and_generic_logs() {
        for fixture in [
            include_str!("../../tests/fixtures/kubectl_rollout_output.txt"),
            include_str!("../../tests/fixtures/kubectl_apply_failure.txt"),
            include_str!("../../tests/fixtures/kubectl_describe_failure.txt"),
            include_str!("../../tests/fixtures/kubectl_portforward_output.txt"),
        ] {
            assert_eq!(detect(fixture), Kind::Kubernetes);
        }
        assert_eq!(
            detect("INFO deploying via kubernetes\nINFO kubectl apply finished\n"),
            Kind::Log
        );
    }

    #[test]
    fn frontend_bundler_logs_are_detected_before_diagnostics_and_generic_logs() {
        for fixture in [
            include_str!("../../tests/fixtures/webpack_build_success.txt"),
            include_str!("../../tests/fixtures/vite_build_success.txt"),
            include_str!("../../tests/fixtures/vite_build_failure.txt"),
            include_str!("../../tests/fixtures/nextjs_build_failure.txt"),
            include_str!("../../tests/fixtures/rollup_build_failure.txt"),
        ] {
            assert_eq!(detect(fixture), Kind::Frontend);
        }
        assert_eq!(
            detect("INFO building with vite\nINFO webpack finished\nINFO server started\n"),
            Kind::Log
        );
    }

    #[test]
    fn ruby_tool_logs_are_detected_before_generic_logs_and_traces() {
        for fixture in [
            include_str!("../../tests/fixtures/bundle_install_output.txt"),
            include_str!("../../tests/fixtures/bundle_install_failure.txt"),
            include_str!("../../tests/fixtures/rspec_output.txt"),
            include_str!("../../tests/fixtures/rubocop_output.txt"),
            include_str!("../../tests/fixtures/rake_failure.txt"),
        ] {
            assert_eq!(detect(fixture), Kind::Ruby);
        }
        assert_eq!(
            detect("INFO building with rspec\nINFO bundle finished\n"),
            Kind::Log
        );
    }

    #[test]
    fn swift_and_xcode_logs_are_detected_before_generic_logs_and_traces() {
        for fixture in [
            include_str!("../../tests/fixtures/swift_build_success.txt"),
            include_str!("../../tests/fixtures/swift_build_failure.txt"),
            include_str!("../../tests/fixtures/xcodebuild_failure.txt"),
            include_str!("../../tests/fixtures/swift_test_failure.txt"),
        ] {
            assert_eq!(detect(fixture), Kind::Swift);
        }
        assert_eq!(
            detect("INFO building with swift\nINFO swift build finished\nINFO server started\n"),
            Kind::Log
        );
    }

    #[test]
    fn cargo_output_with_an_embedded_diff_stays_cargo() {
        let input = "\
running 1 test
test tests::snapshot ... FAILED
---- tests::snapshot stdout ----
thread 'tests::snapshot' panicked at tests/snapshot.rs:8:9:
snapshot mismatch
--- expected
+++ actual
@@ -1 +1 @@
-old
+new
test result: FAILED. 0 passed; 1 failed
";
        assert_eq!(detect(input), Kind::Cargo);

        let actual_diff = "\
diff --git a/results.txt b/results.txt
--- a/results.txt
+++ b/results.txt
@@ -1 +1 @@
-test result: ok. 1 passed; 0 failed
+test result: FAILED. 0 passed; 1 failed
";
        assert_eq!(detect(actual_diff), Kind::Diff);
    }

    #[test]
    fn never_grows_the_input() {
        let input = "hi\n";
        let out = compress(input, &Options::default());
        assert_eq!(out.text, input);
        assert!(!out.trimmed);
    }

    #[test]
    fn compressed_output_never_grows_in_tokens_or_bytes() {
        let cases = [
            (
                Kind::Cargo,
                include_str!("../../tests/fixtures/cargo_test_output.txt"),
            ),
            (
                Kind::Diff,
                include_str!("../../tests/fixtures/git_diff.txt"),
            ),
            (
                Kind::Log,
                include_str!("../../tests/fixtures/repeated_log.txt"),
            ),
            (
                Kind::Stacktrace,
                include_str!("../../tests/fixtures/python_traceback.txt"),
            ),
            (
                Kind::Container,
                include_str!("../../tests/fixtures/docker_build_output.txt"),
            ),
            (
                Kind::Build,
                include_str!("../../tests/fixtures/gradle_build_failure.txt"),
            ),
            (
                Kind::Terraform,
                include_str!("../../tests/fixtures/terraform_plan_failure.txt"),
            ),
            (
                Kind::Kubernetes,
                include_str!("../../tests/fixtures/kubectl_describe_failure.txt"),
            ),
            (
                Kind::Frontend,
                include_str!("../../tests/fixtures/vite_build_failure.txt"),
            ),
            (
                Kind::Ruby,
                include_str!("../../tests/fixtures/rspec_output.txt"),
            ),
            (
                Kind::Swift,
                include_str!("../../tests/fixtures/swift_build_failure.txt"),
            ),
            (
                Kind::Diagnostics,
                include_str!("../../tests/fixtures/tsc_output.txt"),
            ),
        ];
        for (kind, input) in cases {
            let out = compress(
                input,
                &Options {
                    kind,
                    ..Options::default()
                },
            );
            assert!(
                tokens::estimate(&out.text) <= tokens::estimate(input),
                "{kind:?}"
            );
            assert!(out.text.len() <= input.len(), "{kind:?}");
            if out.trimmed {
                assert!(tokens::estimate(&out.text) < tokens::estimate(input));
                assert!(out.text.len() < input.len());
            }
        }
    }

    #[test]
    fn reports_the_selected_kind() {
        let out = compress(
            "   Compiling demo v0.1.0\n   Compiling a v1.0.0\n   Finished dev\n",
            &Options::default(),
        );
        assert_eq!(out.kind, Kind::Cargo);
        assert!(out.trimmed);
        assert!(!out.text.contains("Compiling demo"));
    }

    #[test]
    fn custom_estimator_divisor_still_never_grows_and_keeps_failures() {
        let input = include_str!("../../tests/fixtures/cargo_test_output.txt");
        for chars_per_token in [
            tokens::MIN_CHARS_PER_TOKEN,
            2,
            tokens::DEFAULT_CHARS_PER_TOKEN,
            8,
            tokens::MAX_CHARS_PER_TOKEN,
        ] {
            let out = compress(
                input,
                &Options {
                    kind: Kind::Cargo,
                    chars_per_token,
                    ..Options::default()
                },
            );
            assert!(out.trimmed, "divisor {chars_per_token}");
            assert!(
                tokens::estimate_with(&out.text, chars_per_token)
                    <= tokens::estimate_with(input, chars_per_token)
            );
            assert!(out.text.len() < input.len());
            // The safety guarantee is independent of the estimator setting.
            assert!(out.text.contains("error[E0425]"));
            assert!(out.text.contains("test result: FAILED"));
            assert!(out.text.contains("src/lib.rs:5:9"));
            assert!(out.text.contains("attempt to divide by zero"));
        }
    }

    #[test]
    fn no_ansi_option_keeps_escape_sequences() {
        let input = "\x1b[31merror\x1b[0m: broken\n";
        let keep = compress(
            input,
            &Options {
                kind: Kind::Log,
                strip_ansi: false,
                ..Options::default()
            },
        );
        assert!(keep.text.contains('\u{1b}'));

        let strip = compress(input, &Options::default());
        assert!(!strip.text.contains('\u{1b}'));
        assert!(strip.text.contains("error: broken"));
    }
}
