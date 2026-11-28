//! Fixture-corpus benchmark for the layer-1 compressor.
//!
//! Run with:
//!
//! ```sh
//! cargo run --release --example bench
//! cargo run --release --example bench -- --json
//! ```
//!
//! Every number is measured from the fixtures in `tests/fixtures/` with the same
//! public [`tokpress::compress::compress`] pipeline that `tokpress trim` uses.
//! Nothing here calls a network service or invents a saving: if a fixture does
//! not shrink, it is reported as `0.0%`.

use tokpress::compress::{self, Options};
use tokpress::tokens;

struct Case {
    name: &'static str,
    text: &'static str,
}

const CASES: &[Case] = &[
    Case {
        name: "cargo_test_output.txt",
        text: include_str!("../tests/fixtures/cargo_test_output.txt"),
    },
    Case {
        name: "cargo_test_embedded_diff.txt",
        text: include_str!("../tests/fixtures/cargo_test_embedded_diff.txt"),
    },
    Case {
        name: "pytest_output.txt",
        text: include_str!("../tests/fixtures/pytest_output.txt"),
    },
    Case {
        name: "go_test_output.txt",
        text: include_str!("../tests/fixtures/go_test_output.txt"),
    },
    Case {
        name: "jest_output.txt",
        text: include_str!("../tests/fixtures/jest_output.txt"),
    },
    Case {
        name: "grep_output.txt",
        text: include_str!("../tests/fixtures/grep_output.txt"),
    },
    Case {
        name: "npm_install_output.txt",
        text: include_str!("../tests/fixtures/npm_install_output.txt"),
    },
    Case {
        name: "pip_install_output.txt",
        text: include_str!("../tests/fixtures/pip_install_output.txt"),
    },
    Case {
        name: "docker_build_output.txt",
        text: include_str!("../tests/fixtures/docker_build_output.txt"),
    },
    Case {
        name: "docker_build_success.txt",
        text: include_str!("../tests/fixtures/docker_build_success.txt"),
    },
    Case {
        name: "docker_pull_output.txt",
        text: include_str!("../tests/fixtures/docker_pull_output.txt"),
    },
    Case {
        name: "gradle_build_output.txt",
        text: include_str!("../tests/fixtures/gradle_build_output.txt"),
    },
    Case {
        name: "gradle_build_failure.txt",
        text: include_str!("../tests/fixtures/gradle_build_failure.txt"),
    },
    Case {
        name: "maven_build_output.txt",
        text: include_str!("../tests/fixtures/maven_build_output.txt"),
    },
    Case {
        name: "maven_build_failure.txt",
        text: include_str!("../tests/fixtures/maven_build_failure.txt"),
    },
    Case {
        name: "sbt_build_output.txt",
        text: include_str!("../tests/fixtures/sbt_build_output.txt"),
    },
    Case {
        name: "cmake_build_output.txt",
        text: include_str!("../tests/fixtures/cmake_build_output.txt"),
    },
    Case {
        name: "cmake_build_failure.txt",
        text: include_str!("../tests/fixtures/cmake_build_failure.txt"),
    },
    Case {
        name: "ninja_build_output.txt",
        text: include_str!("../tests/fixtures/ninja_build_output.txt"),
    },
    Case {
        name: "msvc_build_failure.txt",
        text: include_str!("../tests/fixtures/msvc_build_failure.txt"),
    },
    Case {
        name: "webpack_build_success.txt",
        text: include_str!("../tests/fixtures/webpack_build_success.txt"),
    },
    Case {
        name: "vite_build_success.txt",
        text: include_str!("../tests/fixtures/vite_build_success.txt"),
    },
    Case {
        name: "vite_build_failure.txt",
        text: include_str!("../tests/fixtures/vite_build_failure.txt"),
    },
    Case {
        name: "nextjs_build_failure.txt",
        text: include_str!("../tests/fixtures/nextjs_build_failure.txt"),
    },
    Case {
        name: "rollup_build_failure.txt",
        text: include_str!("../tests/fixtures/rollup_build_failure.txt"),
    },
    Case {
        name: "astro_build_failure.txt",
        text: include_str!("../tests/fixtures/astro_build_failure.txt"),
    },
    Case {
        name: "nuxt_build_success.txt",
        text: include_str!("../tests/fixtures/nuxt_build_success.txt"),
    },
    Case {
        name: "parcel_build_failure.txt",
        text: include_str!("../tests/fixtures/parcel_build_failure.txt"),
    },
    Case {
        name: "bundle_install_output.txt",
        text: include_str!("../tests/fixtures/bundle_install_output.txt"),
    },
    Case {
        name: "bundle_install_failure.txt",
        text: include_str!("../tests/fixtures/bundle_install_failure.txt"),
    },
    Case {
        name: "rspec_output.txt",
        text: include_str!("../tests/fixtures/rspec_output.txt"),
    },
    Case {
        name: "rubocop_output.txt",
        text: include_str!("../tests/fixtures/rubocop_output.txt"),
    },
    Case {
        name: "rake_failure.txt",
        text: include_str!("../tests/fixtures/rake_failure.txt"),
    },
    Case {
        name: "swift_build_success.txt",
        text: include_str!("../tests/fixtures/swift_build_success.txt"),
    },
    Case {
        name: "swift_build_failure.txt",
        text: include_str!("../tests/fixtures/swift_build_failure.txt"),
    },
    Case {
        name: "xcodebuild_failure.txt",
        text: include_str!("../tests/fixtures/xcodebuild_failure.txt"),
    },
    Case {
        name: "swift_test_failure.txt",
        text: include_str!("../tests/fixtures/swift_test_failure.txt"),
    },
    Case {
        name: "terraform_init_output.txt",
        text: include_str!("../tests/fixtures/terraform_init_output.txt"),
    },
    Case {
        name: "terraform_plan_output.txt",
        text: include_str!("../tests/fixtures/terraform_plan_output.txt"),
    },
    Case {
        name: "terraform_plan_failure.txt",
        text: include_str!("../tests/fixtures/terraform_plan_failure.txt"),
    },
    Case {
        name: "terraform_apply_output.txt",
        text: include_str!("../tests/fixtures/terraform_apply_output.txt"),
    },
    Case {
        name: "kubectl_rollout_output.txt",
        text: include_str!("../tests/fixtures/kubectl_rollout_output.txt"),
    },
    Case {
        name: "kubectl_apply_failure.txt",
        text: include_str!("../tests/fixtures/kubectl_apply_failure.txt"),
    },
    Case {
        name: "kubectl_describe_failure.txt",
        text: include_str!("../tests/fixtures/kubectl_describe_failure.txt"),
    },
    Case {
        name: "kubectl_portforward_output.txt",
        text: include_str!("../tests/fixtures/kubectl_portforward_output.txt"),
    },
    Case {
        name: "tsc_output.txt",
        text: include_str!("../tests/fixtures/tsc_output.txt"),
    },
    Case {
        name: "ruff_output.txt",
        text: include_str!("../tests/fixtures/ruff_output.txt"),
    },
    Case {
        name: "eslint_output.txt",
        text: include_str!("../tests/fixtures/eslint_output.txt"),
    },
    Case {
        name: "mypy_output.txt",
        text: include_str!("../tests/fixtures/mypy_output.txt"),
    },
    Case {
        name: "git_diff.txt",
        text: include_str!("../tests/fixtures/git_diff.txt"),
    },
    Case {
        name: "rust_backtrace.txt",
        text: include_str!("../tests/fixtures/rust_backtrace.txt"),
    },
    Case {
        name: "python_traceback.txt",
        text: include_str!("../tests/fixtures/python_traceback.txt"),
    },
    Case {
        name: "go_panic_output.txt",
        text: include_str!("../tests/fixtures/go_panic_output.txt"),
    },
    Case {
        name: "java_exception.txt",
        text: include_str!("../tests/fixtures/java_exception.txt"),
    },
    Case {
        name: "nodejs_stacktrace.txt",
        text: include_str!("../tests/fixtures/nodejs_stacktrace.txt"),
    },
    Case {
        name: "dotnet_exception.txt",
        text: include_str!("../tests/fixtures/dotnet_exception.txt"),
    },
    Case {
        name: "repeated_log.txt",
        text: include_str!("../tests/fixtures/repeated_log.txt"),
    },
    Case {
        name: "ansi_log.txt",
        text: include_str!("../tests/fixtures/ansi_log.txt"),
    },
    Case {
        name: "pretty.json",
        text: include_str!("../tests/fixtures/pretty.json"),
    },
    Case {
        name: "invalid.json",
        text: include_str!("../tests/fixtures/invalid.json"),
    },
    Case {
        name: "repeated_file_read.txt",
        text: include_str!("../tests/fixtures/repeated_file_read.txt"),
    },
];

fn percent(saved: usize, before: usize) -> f64 {
    if before == 0 {
        0.0
    } else {
        ((saved as f64) * 1000.0 / (before as f64)).round() / 10.0
    }
}

fn main() {
    let json = std::env::args().skip(1).any(|arg| arg == "--json");
    let options = Options::default();

    let mut total_before_tokens = 0usize;
    let mut total_after_tokens = 0usize;
    let mut total_before_bytes = 0usize;
    let mut total_after_bytes = 0usize;
    let mut rows = Vec::new();

    for case in CASES {
        let outcome = compress::compress(case.text, &options);
        let before = tokens::measure(case.text);
        let after = tokens::measure(&outcome.text);
        total_before_tokens += before.tokens;
        total_after_tokens += after.tokens;
        total_before_bytes += before.bytes;
        total_after_bytes += after.bytes;
        rows.push((
            case.name,
            outcome.kind.as_str(),
            before.tokens,
            after.tokens,
            before.bytes,
            after.bytes,
        ));
    }

    let saved_tokens = total_before_tokens.saturating_sub(total_after_tokens);
    let saved_bytes = total_before_bytes.saturating_sub(total_after_bytes);

    if json {
        println!("{{");
        println!("  \"fixtures\": [");
        for (index, (name, kind, before_tokens, after_tokens, before_bytes, after_bytes)) in
            rows.iter().enumerate()
        {
            let comma = if index + 1 == rows.len() { "" } else { "," };
            println!(
                "    {{\"fixture\":\"{name}\",\"kind\":\"{kind}\",\"before_tokens\":{before_tokens},\"after_tokens\":{after_tokens},\"saved_percent\":{:.1},\"before_bytes\":{before_bytes},\"after_bytes\":{after_bytes},\"bytes_saved_percent\":{:.1}}}{comma}",
                percent(before_tokens.saturating_sub(*after_tokens), *before_tokens),
                percent(before_bytes.saturating_sub(*after_bytes), *before_bytes)
            );
        }
        println!("  ],");
        println!(
            "  \"total\": {{\"before_tokens\":{total_before_tokens},\"after_tokens\":{total_after_tokens},\"saved_percent\":{:.1},\"before_bytes\":{total_before_bytes},\"after_bytes\":{total_after_bytes},\"bytes_saved_percent\":{:.1}}}",
            percent(saved_tokens, total_before_tokens),
            percent(saved_bytes, total_before_bytes)
        );
        println!("}}");
        return;
    }

    println!(
        "{:<30} {:<11} {:>15} {:>8} {:>17} {:>8}",
        "fixture", "kind", "tokens", "saved", "bytes", "saved"
    );
    for (name, kind, before_tokens, after_tokens, before_bytes, after_bytes) in &rows {
        println!(
            "{name:<30} {kind:<11} {before_tokens:>7} -> {after_tokens:<5} {:>7.1}% {before_bytes:>8} -> {after_bytes:<7} {:>7.1}%",
            percent(before_tokens.saturating_sub(*after_tokens), *before_tokens),
            percent(before_bytes.saturating_sub(*after_bytes), *before_bytes),
        );
    }
    println!(
        "{:<30} {:<11} {total_before_tokens:>7} -> {total_after_tokens:<5} {:>7.1}% {total_before_bytes:>8} -> {total_after_bytes:<7} {:>7.1}%",
        "TOTAL",
        "",
        percent(saved_tokens, total_before_tokens),
        percent(saved_bytes, total_before_bytes),
    );
}
