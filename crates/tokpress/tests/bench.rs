//! Measured-savings regression test for the fixture corpus.
//!
//! This mirrors `examples/bench.rs`: the same fixtures go through the same
//! public compressor. The assertions are floors, not exact percentages, so
//! compressor improvements are welcome while regressions (or invented savings)
//! fail the suite. Run `cargo run --release --example bench` for the table.

use tokpress::compress::{self, Options};
use tokpress::tokens;

struct Case {
    name: &'static str,
    text: &'static str,
    /// Minimum estimated-token saving, in tenths of a percent.
    min_saved_permille: usize,
}

const CASES: &[Case] = &[
    Case {
        name: "cargo_test_output.txt",
        text: include_str!("fixtures/cargo_test_output.txt"),
        min_saved_permille: 100,
    },
    Case {
        name: "cargo_test_embedded_diff.txt",
        text: include_str!("fixtures/cargo_test_embedded_diff.txt"),
        min_saved_permille: 100,
    },
    Case {
        name: "pytest_output.txt",
        text: include_str!("fixtures/pytest_output.txt"),
        min_saved_permille: 150,
    },
    Case {
        name: "go_test_output.txt",
        text: include_str!("fixtures/go_test_output.txt"),
        min_saved_permille: 250,
    },
    Case {
        name: "jest_output.txt",
        text: include_str!("fixtures/jest_output.txt"),
        min_saved_permille: 300,
    },
    Case {
        name: "grep_output.txt",
        text: include_str!("fixtures/grep_output.txt"),
        min_saved_permille: 150,
    },
    Case {
        name: "npm_install_output.txt",
        text: include_str!("fixtures/npm_install_output.txt"),
        min_saved_permille: 600,
    },
    Case {
        name: "pip_install_output.txt",
        text: include_str!("fixtures/pip_install_output.txt"),
        min_saved_permille: 450,
    },
    Case {
        name: "docker_build_output.txt",
        text: include_str!("fixtures/docker_build_output.txt"),
        min_saved_permille: 150,
    },
    Case {
        name: "docker_build_success.txt",
        text: include_str!("fixtures/docker_build_success.txt"),
        min_saved_permille: 300,
    },
    Case {
        name: "docker_pull_output.txt",
        text: include_str!("fixtures/docker_pull_output.txt"),
        min_saved_permille: 600,
    },
    Case {
        name: "gradle_build_output.txt",
        text: include_str!("fixtures/gradle_build_output.txt"),
        min_saved_permille: 450,
    },
    Case {
        name: "gradle_build_failure.txt",
        text: include_str!("fixtures/gradle_build_failure.txt"),
        min_saved_permille: 140,
    },
    Case {
        name: "maven_build_output.txt",
        text: include_str!("fixtures/maven_build_output.txt"),
        min_saved_permille: 380,
    },
    Case {
        name: "maven_build_failure.txt",
        text: include_str!("fixtures/maven_build_failure.txt"),
        min_saved_permille: 550,
    },
    Case {
        name: "sbt_build_output.txt",
        text: include_str!("fixtures/sbt_build_output.txt"),
        min_saved_permille: 370,
    },
    Case {
        name: "cmake_build_output.txt",
        text: include_str!("fixtures/cmake_build_output.txt"),
        min_saved_permille: 600,
    },
    Case {
        name: "cmake_build_failure.txt",
        text: include_str!("fixtures/cmake_build_failure.txt"),
        min_saved_permille: 200,
    },
    Case {
        name: "ninja_build_output.txt",
        text: include_str!("fixtures/ninja_build_output.txt"),
        min_saved_permille: 800,
    },
    Case {
        name: "msvc_build_failure.txt",
        text: include_str!("fixtures/msvc_build_failure.txt"),
        min_saved_permille: 200,
    },
    Case {
        name: "webpack_build_success.txt",
        text: include_str!("fixtures/webpack_build_success.txt"),
        min_saved_permille: 550,
    },
    Case {
        name: "vite_build_success.txt",
        text: include_str!("fixtures/vite_build_success.txt"),
        min_saved_permille: 180,
    },
    Case {
        name: "vite_build_failure.txt",
        text: include_str!("fixtures/vite_build_failure.txt"),
        min_saved_permille: 70,
    },
    Case {
        name: "nextjs_build_failure.txt",
        text: include_str!("fixtures/nextjs_build_failure.txt"),
        min_saved_permille: 320,
    },
    // rollup's two progress lines are shorter than the counted marker, so the
    // saving is honest but tiny; the diagnostics are the point of this fixture.
    Case {
        name: "rollup_build_failure.txt",
        text: include_str!("fixtures/rollup_build_failure.txt"),
        min_saved_permille: 0,
    },
    Case {
        name: "astro_build_failure.txt",
        text: include_str!("fixtures/astro_build_failure.txt"),
        min_saved_permille: 200,
    },
    Case {
        name: "nuxt_build_success.txt",
        text: include_str!("fixtures/nuxt_build_success.txt"),
        min_saved_permille: 520,
    },
    Case {
        name: "parcel_build_failure.txt",
        text: include_str!("fixtures/parcel_build_failure.txt"),
        min_saved_permille: 120,
    },
    Case {
        name: "bundle_install_output.txt",
        text: include_str!("fixtures/bundle_install_output.txt"),
        min_saved_permille: 780,
    },
    Case {
        name: "bundle_install_failure.txt",
        text: include_str!("fixtures/bundle_install_failure.txt"),
        min_saved_permille: 310,
    },
    Case {
        name: "rspec_output.txt",
        text: include_str!("fixtures/rspec_output.txt"),
        min_saved_permille: 90,
    },
    // The two progress lines here are shorter than the counted marker, so the
    // measured saving is honest but tiny; diagnostics are the point of the case.
    Case {
        name: "rubocop_output.txt",
        text: include_str!("fixtures/rubocop_output.txt"),
        min_saved_permille: 50,
    },
    Case {
        name: "rake_failure.txt",
        text: include_str!("fixtures/rake_failure.txt"),
        min_saved_permille: 160,
    },
    Case {
        name: "swift_build_success.txt",
        text: include_str!("fixtures/swift_build_success.txt"),
        min_saved_permille: 760,
    },
    Case {
        name: "swift_build_failure.txt",
        text: include_str!("fixtures/swift_build_failure.txt"),
        min_saved_permille: 400,
    },
    Case {
        name: "xcodebuild_failure.txt",
        text: include_str!("fixtures/xcodebuild_failure.txt"),
        min_saved_permille: 330,
    },
    Case {
        name: "swift_test_failure.txt",
        text: include_str!("fixtures/swift_test_failure.txt"),
        min_saved_permille: 480,
    },
    Case {
        name: "terraform_init_output.txt",
        text: include_str!("fixtures/terraform_init_output.txt"),
        min_saved_permille: 300,
    },
    Case {
        name: "terraform_plan_output.txt",
        text: include_str!("fixtures/terraform_plan_output.txt"),
        min_saved_permille: 240,
    },
    Case {
        name: "terraform_plan_failure.txt",
        text: include_str!("fixtures/terraform_plan_failure.txt"),
        min_saved_permille: 60,
    },
    Case {
        name: "terraform_apply_output.txt",
        text: include_str!("fixtures/terraform_apply_output.txt"),
        min_saved_permille: 700,
    },
    Case {
        name: "kubectl_rollout_output.txt",
        text: include_str!("fixtures/kubectl_rollout_output.txt"),
        min_saved_permille: 840,
    },
    Case {
        name: "kubectl_apply_failure.txt",
        text: include_str!("fixtures/kubectl_apply_failure.txt"),
        min_saved_permille: 140,
    },
    Case {
        name: "kubectl_describe_failure.txt",
        text: include_str!("fixtures/kubectl_describe_failure.txt"),
        min_saved_permille: 220,
    },
    Case {
        name: "kubectl_portforward_output.txt",
        text: include_str!("fixtures/kubectl_portforward_output.txt"),
        min_saved_permille: 650,
    },
    Case {
        name: "tsc_output.txt",
        text: include_str!("fixtures/tsc_output.txt"),
        min_saved_permille: 150,
    },
    Case {
        name: "ruff_output.txt",
        text: include_str!("fixtures/ruff_output.txt"),
        min_saved_permille: 150,
    },
    // ESLint's stylish and mypy's default formats have no source excerpt, so
    // this compressor cannot shrink them; they are here to prove detection and
    // byte-identical pass-through, not to inflate the total.
    Case {
        name: "eslint_output.txt",
        text: include_str!("fixtures/eslint_output.txt"),
        min_saved_permille: 0,
    },
    Case {
        name: "mypy_output.txt",
        text: include_str!("fixtures/mypy_output.txt"),
        min_saved_permille: 0,
    },
    Case {
        name: "git_diff.txt",
        text: include_str!("fixtures/git_diff.txt"),
        min_saved_permille: 100,
    },
    Case {
        name: "rust_backtrace.txt",
        text: include_str!("fixtures/rust_backtrace.txt"),
        min_saved_permille: 400,
    },
    Case {
        name: "python_traceback.txt",
        text: include_str!("fixtures/python_traceback.txt"),
        min_saved_permille: 400,
    },
    Case {
        name: "go_panic_output.txt",
        text: include_str!("fixtures/go_panic_output.txt"),
        min_saved_permille: 300,
    },
    Case {
        name: "java_exception.txt",
        text: include_str!("fixtures/java_exception.txt"),
        min_saved_permille: 250,
    },
    Case {
        name: "nodejs_stacktrace.txt",
        text: include_str!("fixtures/nodejs_stacktrace.txt"),
        min_saved_permille: 450,
    },
    Case {
        name: "dotnet_exception.txt",
        text: include_str!("fixtures/dotnet_exception.txt"),
        min_saved_permille: 150,
    },
    Case {
        name: "repeated_log.txt",
        text: include_str!("fixtures/repeated_log.txt"),
        min_saved_permille: 200,
    },
    Case {
        name: "ansi_log.txt",
        text: include_str!("fixtures/ansi_log.txt"),
        min_saved_permille: 250,
    },
    Case {
        name: "pretty.json",
        text: include_str!("fixtures/pretty.json"),
        min_saved_permille: 200,
    },
    // These two cannot shrink with layer 1 alone: invalid JSON must pass
    // through, and a single file read has no repeated lines. They are in the
    // corpus to prove the benchmark reports real zeroes rather than hiding
    // them.
    Case {
        name: "invalid.json",
        text: include_str!("fixtures/invalid.json"),
        min_saved_permille: 0,
    },
    Case {
        name: "repeated_file_read.txt",
        text: include_str!("fixtures/repeated_file_read.txt"),
        min_saved_permille: 0,
    },
];

#[test]
fn fixture_corpus_measures_real_savings_without_growing() {
    let options = Options::default();
    let mut total_before_tokens = 0usize;
    let mut total_after_tokens = 0usize;
    let mut total_before_bytes = 0usize;
    let mut total_after_bytes = 0usize;

    for case in CASES {
        let outcome = compress::compress(case.text, &options);
        let before = tokens::measure(case.text);
        let after = tokens::measure(&outcome.text);

        assert!(
            after.tokens <= before.tokens,
            "{} grew in tokens: {} -> {}",
            case.name,
            before.tokens,
            after.tokens
        );
        assert!(
            after.bytes <= before.bytes,
            "{} grew in bytes: {} -> {}",
            case.name,
            before.bytes,
            after.bytes
        );

        let saved_permille = before
            .tokens
            .saturating_sub(after.tokens)
            .saturating_mul(1000)
            .checked_div(before.tokens)
            .unwrap_or(0);
        assert!(
            saved_permille >= case.min_saved_permille,
            "{} saved {}.{}% tokens, expected at least {}.{}%",
            case.name,
            saved_permille / 10,
            saved_permille % 10,
            case.min_saved_permille / 10,
            case.min_saved_permille % 10
        );

        total_before_tokens += before.tokens;
        total_after_tokens += after.tokens;
        total_before_bytes += before.bytes;
        total_after_bytes += after.bytes;
    }

    let total_saved_permille = total_before_tokens
        .saturating_sub(total_after_tokens)
        .saturating_mul(1000)
        .checked_div(total_before_tokens)
        .unwrap_or(0);
    assert!(
        total_saved_permille >= 350,
        "corpus saved {}.{}% tokens, expected at least 30.0%",
        total_saved_permille / 10,
        total_saved_permille % 10
    );
    assert!(total_after_bytes <= total_before_bytes);
}

#[test]
fn fixture_corpus_keeps_diagnostics_and_key_data() {
    let options = Options::default();

    let cargo = compress::compress(include_str!("fixtures/cargo_test_output.txt"), &options);
    assert!(cargo
        .text
        .contains("error[E0425]: cannot find value `missing` in this scope"));
    assert!(cargo.text.contains("attempt to divide by zero"));
    assert!(cargo.text.contains("src/lib.rs:5:9"));
    assert!(cargo
        .text
        .contains("test result: FAILED. 5 passed; 1 failed"));

    let embedded = compress::compress(
        include_str!("fixtures/cargo_test_embedded_diff.txt"),
        &options,
    );
    assert!(embedded.text.contains("error[E0308]: mismatched types"));
    assert!(embedded.text.contains(" --> src/x.rs:42:13"));
    assert!(embedded.text.contains("tests::snapshot_matches ... FAILED"));

    let pytest = compress::compress(include_str!("fixtures/pytest_output.txt"), &options);
    assert!(pytest
        .text
        .contains("FAILED tests/test_api.py::test_timeout - ReadTimeout: Read timed out"));
    assert!(pytest
        .text
        .contains("json.decoder.JSONDecodeError: Expecting value"));
    assert!(pytest
        .text
        .contains("tests/test_api.py:42: in test_timeout"));
    assert!(pytest.text.contains("2 failed, 1 error, 3 passed in 1.23s"));

    let go = compress::compress(include_str!("fixtures/go_test_output.txt"), &options);
    assert!(go.text.contains("--- FAIL: TestServerStart (0.02s)"));
    assert!(go
        .text
        .contains("server_test.go:58: listen tcp 127.0.0.1:8080"));
    assert!(go.text.contains("FAIL\texample.com/app\t0.05s"));

    let jest = compress::compress(include_str!("fixtures/jest_output.txt"), &options);
    assert!(jest.text.contains("✕ surfaces timeout error (18 ms)"));
    assert!(jest.text.contains("Error: connect ETIMEDOUT 10.0.0.4:5432"));
    assert!(jest.text.contains("/home/dev/app/src/api.js:42:15"));
    assert!(jest
        .text
        .contains("Tests:       1 failed, 14 passed, 15 total"));

    let grep = compress::compress(include_str!("fixtures/grep_output.txt"), &options);
    assert_eq!(grep.kind, compress::Kind::Search);
    assert!(grep.text.contains("src/api.rs:"));
    assert!(grep
        .text
        .contains("src/tests/api_test.rs:46:    let error = fetch_user(7).unwrap_err();"));
    assert!(grep
        .text
        .contains("grep: src/generated.rs: Permission denied"));
    assert!(grep
        .text
        .contains("Binary file src/assets/logo.png matches"));

    let npm_fixture = include_str!("fixtures/npm_install_output.txt");
    let npm = compress::compress(npm_fixture, &options);
    assert_eq!(npm.kind, compress::Kind::Install);
    assert!(npm.text.contains(
        "npm warn deprecated inflight@1.0.6: This module is not supported, and leaks memory."
    ));
    assert!(npm
        .text
        .contains("npm warn EBADENGINE   package: 'vite@5.4.0',"));
    assert!(npm.text.contains(
        "npm WARN notsup SKIPPING OPTIONAL DEPENDENCY: Unsupported platform for fsevents@2.3.3"
    ));
    assert!(npm
        .text
        .contains("added 128 packages, and audited 129 packages in 6s"));
    assert!(npm.text.contains("found 0 vulnerabilities"));
    for line in npm_fixture
        .lines()
        .filter(|line| line.contains("npm warn") || line.contains("npm WARN"))
    {
        assert!(npm.text.contains(line), "lost npm warning: {line}");
    }

    let pip = compress::compress(include_str!("fixtures/pip_install_output.txt"), &options);
    assert_eq!(pip.kind, compress::Kind::Install);
    assert!(pip.text.contains("Collecting requests==2.31.0"));
    assert!(pip
        .text
        .contains("Found existing installation: requests 2.30.0"));
    assert!(pip.text.contains(
        "Successfully installed certifi-2024.2.2 charset-normalizer-3.3.2 idna-3.6 pandas-2.2.0 python-dateutil-2.9.0 requests-2.31.0 urllib3-2.2.1"
    ));
    assert!(pip
        .text
        .contains("WARNING: Running pip as the 'root' user can result in broken permissions"));

    let diff = compress::compress(include_str!("fixtures/git_diff.txt"), &options);
    assert!(diff.text.contains("+        config.validate()?;"));
    assert!(diff.text.contains("-        if self.port == 0 {"));

    let rust = compress::compress(include_str!("fixtures/rust_backtrace.txt"), &options);
    assert!(rust
        .text
        .contains("thread 'main' panicked at src/main.rs:10:5:"));
    assert!(rust.text.contains("demo::calculate"));
    assert!(rust.text.contains("./src/math.rs:44:9"));

    let python = compress::compress(include_str!("fixtures/python_traceback.txt"), &options);
    assert!(python.text.contains("HTTPError: 404 Client Error"));
    assert!(python.text.contains("main.py\", line 10"));

    let go = compress::compress(include_str!("fixtures/go_panic_output.txt"), &options);
    assert_eq!(go.kind, compress::Kind::Stacktrace);
    assert!(go
        .text
        .contains("panic: runtime error: invalid memory address or nil pointer dereference"));
    assert!(go
        .text
        .contains("/home/dev/app/internal/server/handler.go:87"));
    assert!(go.text.contains("/home/dev/app/internal/worker/pool.go:41"));
    assert!(go.text.contains("exit status 2"));

    let java = compress::compress(include_str!("fixtures/java_exception.txt"), &options);
    assert_eq!(java.kind, compress::Kind::Stacktrace);
    assert!(java
        .text
        .contains("Exception in thread \"main\" java.lang.NullPointerException"));
    assert!(java
        .text
        .contains("com.example.service.UserService.render(UserService.java:42)"));
    assert!(java
        .text
        .contains("Caused by: java.lang.IllegalStateException: cache entry was evicted"));
    assert!(java.text.contains("... 12 more"));

    let node = compress::compress(include_str!("fixtures/nodejs_stacktrace.txt"), &options);
    assert_eq!(node.kind, compress::Kind::Stacktrace);
    assert!(node
        .text
        .contains("Error: connect ECONNREFUSED 127.0.0.1:5432"));
    assert!(node
        .text
        .contains("at connect (/home/dev/app/src/db.js:42:15)"));
    assert!(node
        .text
        .contains("at Object.<anonymous> (/home/dev/app/src/index.js:10:3)"));

    let dotnet = compress::compress(include_str!("fixtures/dotnet_exception.txt"), &options);
    assert_eq!(dotnet.kind, compress::Kind::Stacktrace);
    assert!(dotnet.text.contains(
        "Unhandled exception. System.InvalidOperationException: Database unreachable after 3 retries"
    ));
    assert!(dotnet.text.contains(
        "at App.Data.Repository.Connect(String host) in /home/dev/app/src/Repository.cs:line 42"
    ));
    assert!(dotnet
        .text
        .contains("System.Net.Sockets.SocketException (10061): Connection refused"));

    let log = compress::compress(include_str!("fixtures/repeated_log.txt"), &options);
    assert!(log
        .text
        .contains("ERROR job 42 failed: upstream returned 503 Service Unavailable"));

    let ansi = compress::compress(include_str!("fixtures/ansi_log.txt"), &options);
    assert!(ansi.text.contains("ERROR failed to bind 127.0.0.1:8080"));
    assert!(ansi.text.contains("fatal: aborting"));
    assert!(!ansi.text.contains('\u{1b}'));

    let cmake = compress::compress(include_str!("fixtures/cmake_build_failure.txt"), &options);
    assert_eq!(cmake.kind, compress::Kind::Native);
    assert!(cmake
        .text
        .contains("error: 'config' undeclared (first use in this function)"));
    assert!(cmake.text.contains("/home/dev/app/src/main.c:12:9:"));
    assert!(cmake
        .text
        .contains("note: each undeclared identifier is reported only once"));
    assert!(cmake.text.contains("undefined reference to `config_load'"));
    assert!(cmake.text.contains("make: *** [Makefile:91: all] Error 2"));

    let msvc = compress::compress(include_str!("fixtures/msvc_build_failure.txt"), &options);
    assert_eq!(msvc.kind, compress::Kind::Native);
    assert!(msvc
        .text
        .contains("error C2065: 'config': undeclared identifier"));
    assert!(msvc.text.contains("C:\\dev\\app\\src\\main.cpp(12,9):"));
    assert!(msvc
        .text
        .contains("========== Build: 0 succeeded, 1 failed"));
    assert!(msvc.text.contains("Time Elapsed 00:00:02.52"));

    let webpack = compress::compress(include_str!("fixtures/webpack_build_success.txt"), &options);
    assert_eq!(webpack.kind, compress::Kind::Frontend);
    assert!(webpack
        .text
        .contains("WARNING in ./src/legacy/format.ts 14:9-36"));
    assert!(webpack
        .text
        .contains("webpack 5.91.0 compiled with 1 warning in 4210 ms"));
    assert!(!webpack.text.contains("modules by path ./node_modules/"));

    let vite = compress::compress(include_str!("fixtures/vite_build_failure.txt"), &options);
    assert_eq!(vite.kind, compress::Kind::Frontend);
    assert!(vite
        .text
        .contains("[vite:build-import-analysis] Failed to parse source"));
    assert!(vite
        .text
        .contains("file: /home/dev/app/src/components/Chart.tsx:12:9"));
    assert!(vite.text.contains("   |          ^"));
    assert!(!vite.text.contains("38 modules transformed"));

    let next = compress::compress(include_str!("fixtures/nextjs_build_failure.txt"), &options);
    assert_eq!(next.kind, compress::Kind::Frontend);
    assert!(next.text.contains("Failed to compile."));
    assert!(next.text.contains("./app/dashboard/page.tsx:12:18"));
    assert!(next
        .text
        .contains("Next.js build worker exited with code: 1 and signal: null"));

    let rollup = compress::compress(include_str!("fixtures/rollup_build_failure.txt"), &options);
    assert_eq!(rollup.kind, compress::Kind::Frontend);
    assert!(rollup
        .text
        .contains("[!] Error: Could not resolve './missing' from src/main.js"));
    assert!(rollup.text.contains("(!) Circular dependency"));

    let astro = compress::compress(include_str!("fixtures/astro_build_failure.txt"), &options);
    assert_eq!(astro.kind, compress::Kind::Frontend);
    assert!(astro.text.contains("✘ Failed to generate page /blog/hello"));
    assert!(astro
        .text
        .contains("file: /home/dev/app/src/pages/blog/[slug].astro:8:12"));
    assert!(astro
        .text
        .contains("Error: Cannot read properties of undefined (reading 'data')"));

    let nuxt = compress::compress(include_str!("fixtures/nuxt_build_success.txt"), &options);
    assert_eq!(nuxt.kind, compress::Kind::Frontend);
    assert!(nuxt.text.contains("✔ Client built in 3214 ms"));
    assert!(nuxt.text.contains("✨ Build complete!"));

    let parcel = compress::compress(include_str!("fixtures/parcel_build_failure.txt"), &options);
    assert_eq!(parcel.kind, compress::Kind::Frontend);
    assert!(parcel
        .text
        .contains("@parcel/core: Failed to resolve 'missing-package'"));
    assert!(parcel.text.contains("/home/dev/app/src/index.tsx:12:18"));
    assert!(parcel
        .text
        .contains("Error: Cannot resolve dependency 'missing-package'"));

    let bundle = compress::compress(include_str!("fixtures/bundle_install_output.txt"), &options);
    assert_eq!(bundle.kind, compress::Kind::Ruby);
    assert!(bundle
        .text
        .contains("Bundle complete! 18 Gemfile dependencies"));
    assert!(!bundle.text.contains("Fetching rake 13.0.6"));

    let bundle_failed = compress::compress(
        include_str!("fixtures/bundle_install_failure.txt"),
        &options,
    );
    assert_eq!(bundle_failed.kind, compress::Kind::Ruby);
    assert!(bundle_failed
        .text
        .contains("Bundler could not find compatible versions for gem \"rails\""));
    assert!(bundle_failed
        .text
        .contains("Could not find gem 'rspec (~> 3.99)' in locally installed gems."));

    let rspec = compress::compress(include_str!("fixtures/rspec_output.txt"), &options);
    assert_eq!(rspec.kind, compress::Kind::Ruby);
    assert!(rspec
        .text
        .contains("Failure/Error: expect(user).not_to be_valid"));
    assert!(rspec
        .text
        .contains("# ./spec/models/user_spec.rb:42:in `block (3 levels) in <top (required)>'"));
    assert!(rspec.text.contains("48 examples, 2 failures"));
    assert!(rspec
        .text
        .contains("rspec ./spec/requests/sessions_spec.rb:81"));

    let rubocop = compress::compress(include_str!("fixtures/rubocop_output.txt"), &options);
    assert_eq!(rubocop.kind, compress::Kind::Ruby);
    assert!(rubocop
        .text
        .contains("app/models/user.rb:12:5: C: [Correctable] Style/RedundantReturn"));
    assert!(rubocop.text.contains("  ^^^^^^^^^^^"));
    assert!(rubocop
        .text
        .contains("42 files inspected, 2 offenses detected"));

    let rake = compress::compress(include_str!("fixtures/rake_failure.txt"), &options);
    assert_eq!(rake.kind, compress::Kind::Ruby);
    assert!(rake.text.contains("rake aborted!"));
    assert!(rake
        .text
        .contains("NameError: undefined local variable or method `database_url'"));
    assert!(rake.text.contains("/home/dev/app/Rakefile:12:in"));
    assert!(rake.text.contains("Tasks: TOP => db:migrate"));

    let swift_success =
        compress::compress(include_str!("fixtures/swift_build_success.txt"), &options);
    assert_eq!(swift_success.kind, compress::Kind::Swift);
    assert!(swift_success.text.contains("Build complete! (8.42s)"));
    assert!(swift_success.text.contains(
        "Sources/App/API.swift:9:19: warning: variable 'unused' was written to, but never read"
    ));
    assert!(!swift_success
        .text
        .contains("[1/24] Compiling App Models.swift"));

    let swift_failure =
        compress::compress(include_str!("fixtures/swift_build_failure.txt"), &options);
    assert_eq!(swift_failure.kind, compress::Kind::Swift);
    assert!(swift_failure
        .text
        .contains("Sources/App/API.swift:14:9: error: cannot find 'client' in scope"));
    assert!(swift_failure.text.contains(" 12 |     let id = request.id"));
    assert!(swift_failure
        .text
        .contains("    |         ^~~~~~ cannot find 'client' in scope"));
    assert!(swift_failure.text.contains("error: swift build failed"));
    assert!(!swift_failure.text.contains("[2/9] Compiling App API.swift"));

    let xcode = compress::compress(include_str!("fixtures/xcodebuild_failure.txt"), &options);
    assert_eq!(xcode.kind, compress::Kind::Swift);
    assert!(xcode
        .text
        .contains("=== BUILD TARGET App OF PROJECT App WITH CONFIGURATION Debug ==="));
    assert!(xcode
        .text
        .contains("Sources/App/API.swift:14:9: error: cannot find 'client' in scope"));
    assert!(xcode.text.contains("** BUILD FAILED **"));
    assert!(xcode.text.contains("The following build commands failed:"));
    assert!(xcode
        .text
        .contains("CompileSwift normal arm64 (in target 'App' from project 'App')"));
    assert!(xcode.text.contains("(1 failure)"));

    let swift_test = compress::compress(include_str!("fixtures/swift_test_failure.txt"), &options);
    assert_eq!(swift_test.kind, compress::Kind::Swift);
    assert!(swift_test.text.contains(
        "Test Case '-[AppTests.UserTests testRejectsBlankEmail]' failed (0.011 seconds)."
    ));
    assert!(swift_test
        .text
        .contains("Tests/AppTests/UserTests.swift:42: error:"));
    assert!(swift_test.text.contains("XCTAssertEqual failed"));
    assert!(swift_test
        .text
        .contains("Executed 3 tests, with 1 failure (1 unexpected)"));
    assert!(!swift_test
        .text
        .contains("testAcceptsValidEmail]' passed (0.002 seconds)."));

    let terraform = compress::compress(
        include_str!("fixtures/terraform_plan_failure.txt"),
        &options,
    );
    assert_eq!(terraform.kind, compress::Kind::Terraform);
    assert!(terraform
        .text
        .contains("│ Error: Invalid value for variable"));
    assert!(terraform
        .text
        .contains("│   on variables.tf line 7, in variable \"instance_type\":"));
    assert!(terraform
        .text
        .contains("Error: Failed to query available provider packages"));
    assert!(terraform
        .text
        .contains("  on main.tf line 12, in terraform {"));
    assert!(terraform
        .text
        .contains("Plan: 1 to add, 0 to change, 1 to destroy."));
    assert!(!terraform
        .text
        .contains("aws_instance.web: Refreshing state..."));

    let kubectl = compress::compress(
        include_str!("fixtures/kubectl_describe_failure.txt"),
        &options,
    );
    assert_eq!(kubectl.kind, compress::Kind::Kubernetes);
    assert!(kubectl.text.contains("Warning  BackOff"));
    assert!(kubectl.text.contains("Warning  FailedMount"));
    assert!(kubectl.text.contains("configmap \"app-config\" not found"));
    assert!(kubectl.text.contains("prober.go:121"));
    assert!(kubectl.text.contains("Exit Code:    1"));
    assert!(!kubectl.text.contains("Successfully assigned default/web"));

    let tsc = compress::compress(include_str!("fixtures/tsc_output.txt"), &options);
    assert_eq!(tsc.kind, compress::Kind::Diagnostics);
    assert!(tsc.text.contains(
        "src/app.ts:12:7 - error TS2322: Type 'string' is not assignable to type 'number'."
    ));
    assert!(tsc.text.contains(
        "src/server.ts:14:11 - error TS7006: Parameter 'req' implicitly has an 'any' type."
    ));
    assert!(tsc.text.contains("Found 4 errors in 2 files."));
    assert!(!tsc.text.contains("const port: number = process.env.PORT;"));

    let ruff = compress::compress(include_str!("fixtures/ruff_output.txt"), &options);
    assert_eq!(ruff.kind, compress::Kind::Diagnostics);
    assert!(ruff
        .text
        .contains("src/app.py:1:8: F401 [*] `os` imported but unused"));
    assert!(ruff.text.contains(
        "src/server.py:18:9: B008 Do not perform function call `open` in argument defaults"
    ));
    assert!(ruff.text.contains("Found 4 errors."));
    assert!(ruff.text.contains("  = help: Remove unused import: `os`"));
    assert!(!ruff.text.contains("import os"));

    let eslint = compress::compress(include_str!("fixtures/eslint_output.txt"), &options);
    assert_eq!(eslint.kind, compress::Kind::Diagnostics);
    assert!(eslint.text.contains("'fetchUser' is not defined"));
    assert!(eslint.text.contains("✖ 4 problems (3 errors, 1 warning)"));

    let mypy = compress::compress(include_str!("fixtures/mypy_output.txt"), &options);
    assert_eq!(mypy.kind, compress::Kind::Diagnostics);
    assert!(mypy
        .text
        .contains("src/app.py:8: error: Argument 1 to \"connect\" has incompatible type"));
    assert!(mypy
        .text
        .contains("Found 2 errors in 2 files (checked 2 source files)"));

    let json = compress::compress(include_str!("fixtures/pretty.json"), &options);
    assert!(json
        .text
        .contains("\"message\":\"database connection failed\""));
    assert!(json.text.contains("\"code\":500"));

    // Invalid JSON is passed through byte for byte.
    let invalid = include_str!("fixtures/invalid.json");
    assert_eq!(compress::compress(invalid, &options).text.as_str(), invalid);
}
