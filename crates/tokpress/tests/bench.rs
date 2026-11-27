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
        total_saved_permille >= 150,
        "corpus saved {}.{}% tokens, expected at least 15.0%",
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

    let log = compress::compress(include_str!("fixtures/repeated_log.txt"), &options);
    assert!(log
        .text
        .contains("ERROR job 42 failed: upstream returned 503 Service Unavailable"));

    let ansi = compress::compress(include_str!("fixtures/ansi_log.txt"), &options);
    assert!(ansi.text.contains("ERROR failed to bind 127.0.0.1:8080"));
    assert!(ansi.text.contains("fatal: aborting"));
    assert!(!ansi.text.contains('\u{1b}'));

    let json = compress::compress(include_str!("fixtures/pretty.json"), &options);
    assert!(json
        .text
        .contains("\"message\":\"database connection failed\""));
    assert!(json.text.contains("\"code\":500"));

    // Invalid JSON is passed through byte for byte.
    let invalid = include_str!("fixtures/invalid.json");
    assert_eq!(compress::compress(invalid, &options).text.as_str(), invalid);
}
