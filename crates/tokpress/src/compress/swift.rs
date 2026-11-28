//! Compressor for SwiftPM and Xcode build/test output.
//!
//! A cold `swift build` or `xcodebuild` prints a progress row per compiled
//! source, a resolution line per package and a `started`/`passed` line per
//! XCTest case. Those lines dominate an agent's tool result even when the
//! build or the test run failed.
//!
//! Only that progress is removed. Everything needed to understand the result
//! stays verbatim:
//!
//! * Swift compiler errors, warnings, notes, `file.swift:line:column`
//!   locations and source/caret excerpts,
//! * `** BUILD FAILED **` / `** BUILD SUCCEEDED **`, `=== BUILD TARGET ... ===`
//!   and the `The following build commands failed:` block,
//! * XCTest failing cases, their `file.swift:line: error:` assertions and the
//!   `Executed N tests, with M failures ...` summary,
//! * `Build complete!` and package-resolution summaries.
//!
//! Detection needs a real Swift/Xcode marker plus at least two removable
//! progress lines, so an application log that merely mentions Swift stays with
//! the generic log compressor. A counted marker at the top reports the total
//! number of removed lines.

use super::{log, stacktrace, util, Options};

#[cfg(test)]
fn compress(text: &str) -> String {
    compress_with_options(text, &Options::default())
}

/// Whether `text` looks like SwiftPM, `xcodebuild` or XCTest output.
pub fn looks_like(text: &str) -> bool {
    let mut strong_marker = false;
    let mut noise = 0usize;
    let mut in_failure_list = false;

    for line in text.lines().take(4000) {
        let t = line.trim();
        if is_strong_marker(t) {
            strong_marker = true;
        }
        if t.starts_with("The following build commands failed:") {
            in_failure_list = true;
        }
        if is_noise(line, true, in_failure_list) {
            noise += 1;
        }
    }

    strong_marker && noise >= 2
}

/// Compress Swift/Xcode output using the selected lossy filters.
pub fn compress_with_options(text: &str, options: &Options) -> String {
    let normalized = util::normalize_carriage_returns(text);
    let mut out: Vec<String> = Vec::with_capacity(normalized.lines().count());
    let mut omitted = 0usize;
    let mut in_failure_list = false;

    for line in normalized.split('\n') {
        if line
            .trim_start()
            .starts_with("The following build commands failed:")
        {
            in_failure_list = true;
        }
        if is_noise(line, options.drop_swift_progress, in_failure_list) {
            omitted += 1;
            continue;
        }
        // Blank lines next to removed progress belong to the same run; dropping
        // them avoids leaving a gap where a progress block used to be.
        if line.trim().is_empty() && omitted > 0 {
            continue;
        }
        out.push(line.to_string());
    }

    let mut out = util::collapse_blank_lines(out);
    if options.collapse_repeats {
        out = util::collapse_repeats(out, 3);
    }
    if omitted > 0 {
        out.insert(0, util::omitted(omitted, "swift progress line(s)"));
    }
    let joined = out.join("\n");

    // A Swift build step can embed a Python/Node/JVM traceback (for example a
    // Swift package plugin that shells out). Reuse the existing stack-frame
    // cleanup; user frames and source locations survive there.
    if stacktrace::looks_like(&joined) {
        stacktrace::compress_with_options(&joined, options)
    } else {
        joined
    }
}

/// A marker printed by the tool itself, not by an application. Two removable
/// progress lines confirm the format.
fn is_strong_marker(t: &str) -> bool {
    t.starts_with("Build complete!")
        || t == "** BUILD SUCCEEDED **"
        || t == "** BUILD FAILED **"
        || t.starts_with("=== BUILD TARGET ")
        || t.starts_with("=== BUILD AGENT TARGET ")
        || t.starts_with("Test Suite '")
        || t.starts_with("Test Case '-[")
        || (t.starts_with("Executed ") && t.contains(" tests, with "))
        || (t.starts_with("Sources/")
            && t.contains(".swift:")
            && (t.contains(": error:") || t.contains(": warning:")))
        || t.starts_with("error: swift build failed")
}

/// Results, diagnostics and summaries that share a prefix with removable
/// progress but must survive verbatim. Diagnostics always win over progress.
fn must_keep_swift_line(t: &str) -> bool {
    t.starts_with("Command line invocation:")
        || t.starts_with("Build settings from command line:")
        || t.starts_with("=== BUILD TARGET ")
        || t.starts_with("=== BUILD AGENT TARGET ")
        || t == "** BUILD SUCCEEDED **"
        || t == "** BUILD FAILED **"
        || t.starts_with("The following build commands failed:")
        || t.contains("(in target '")
        || t.contains("(in project '")
        || (t.starts_with("Executed ") && t.contains(" tests, with "))
        || t.starts_with("Build complete!")
}

/// Whether a line is transient Swift/Xcode progress that the counted marker
/// can replace. Lines in the failed-command block are always kept, because
/// they are the commands the build tool reported as failing.
fn is_noise(line: &str, drop_progress: bool, in_failure_list: bool) -> bool {
    if !drop_progress
        || in_failure_list
        || util::must_keep(line)
        || must_keep_swift_line(line.trim_start())
    {
        return false;
    }
    let t = line.trim_start();
    if t.is_empty() {
        return false;
    }

    is_step_noise(t)
        || is_package_noise(t)
        || is_build_noise(t)
        || is_test_noise(t)
        || log::is_progress_noise(line)
}

/// SwiftPM's `[n/m] Compiling/Emitting/Linking ...` rows. A row that carries a
/// diagnostic is protected by `util::must_keep` before this check.
fn is_step_noise(t: &str) -> bool {
    let Some((counter, rest)) = t.split_once(']') else {
        return false;
    };
    let Some((done, total)) = counter.strip_prefix('[').and_then(|s| s.split_once('/')) else {
        return false;
    };
    if done.is_empty()
        || !done.bytes().all(|b| b.is_ascii_digit())
        || total.is_empty()
        || !total.bytes().all(|b| b.is_ascii_digit())
    {
        return false;
    }
    rest.trim_start()
        .starts_with(|c: char| c.is_ascii_uppercase())
}

/// SwiftPM package-fetch and version-resolution chatter. The `Resolved N
/// packages in ...` result is a summary and is deliberately kept.
fn is_package_noise(t: &str) -> bool {
    t.starts_with("Fetching https://")
        || t.starts_with("Cloning https://")
        || t.starts_with("Computing version for ")
}

/// xcodebuild's per-step command banners. The commands printed in the
/// `The following build commands failed:` block are kept by the caller.
fn is_build_noise(t: &str) -> bool {
    t.starts_with("Building for ")
        || t == "Check dependencies"
        || t.starts_with("CreateBuildDirectory ")
        || t.starts_with("CompileSwiftSources ")
        || t.starts_with("SwiftEmitModule ")
        || t.starts_with("CompileAssetCatalog ")
        || t.starts_with("ProcessInfoPlistFile ")
        || t.starts_with("WriteAuxiliaryFile ")
        || t.starts_with("GenerateDSYMFile ")
        || t.starts_with("CpResource ")
        || t.starts_with("Ditto ")
        || t.starts_with("Touch ")
        || t.starts_with("MkDir ")
        || t.starts_with("SymLink ")
        || t.starts_with("CodeSign ")
        || t.starts_with("Ld ")
}

/// XCTest's `started`/`passed` rows and Swift Testing's green check rows. The
/// corresponding `failed` rows, assertion locations and summaries are kept.
fn is_test_noise(t: &str) -> bool {
    t.starts_with("Test Suite '") && (t.contains(" started at ") || t.contains(" passed at "))
        || t.starts_with("Test Case '-[") && (t.ends_with(" started.") || t.contains(" passed ("))
        || t.starts_with("✓ ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens;

    const SWIFT_SUCCESS: &str = include_str!("../../tests/fixtures/swift_build_success.txt");
    const SWIFT_FAILURE: &str = include_str!("../../tests/fixtures/swift_build_failure.txt");
    const XCODE_FAILURE: &str = include_str!("../../tests/fixtures/xcodebuild_failure.txt");
    const SWIFT_TEST: &str = include_str!("../../tests/fixtures/swift_test_failure.txt");

    #[test]
    fn detects_swift_and_xcode_output_formats() {
        for fixture in [SWIFT_SUCCESS, SWIFT_FAILURE, XCODE_FAILURE, SWIFT_TEST] {
            assert!(looks_like(fixture), "Swift/Xcode output was not detected");
        }
    }

    #[test]
    fn application_logs_that_mention_swift_are_not_reclassified() {
        let app = "\
INFO building frontend with swift
INFO swift build finished
INFO compiling files
INFO server started
";
        assert!(!looks_like(app));

        // A stray progress-looking row without a real tool marker stays generic.
        let rows = "\
[1/3] Compiling Something.swift
INFO server started
";
        assert!(!looks_like(rows));
    }

    #[test]
    fn swift_build_success_drops_compile_progress_but_keeps_warning_and_summary() {
        let out = compress(SWIFT_SUCCESS);
        assert!(out.contains("swift progress line(s) omitted"));
        assert!(!out.contains("Fetching https://github.com/apple/swift-log.git"));
        assert!(!out.contains("[1/24] Compiling App Models.swift"));
        assert!(!out.contains("[24/24] Linking App"));
        assert!(out.contains("Resolved 12 packages in 2.31s"));
        assert!(out.contains(
            "Sources/App/API.swift:9:19: warning: variable 'unused' was written to, but never read"
        ));
        assert!(out.contains("Build complete! (8.42s)"));
        assert!(out.len() < SWIFT_SUCCESS.len());
    }

    #[test]
    fn swift_build_failure_keeps_error_location_caret_and_note() {
        let out = compress(SWIFT_FAILURE);
        assert!(out.contains("swift progress line(s) omitted"));
        assert!(!out.contains("[2/9] Compiling App API.swift"));
        assert!(out.contains("Sources/App/API.swift:14:9: error: cannot find 'client' in scope"));
        assert!(out.contains(" 12 |     let id = request.id"));
        assert!(out.contains("    |         ^~~~~~ cannot find 'client' in scope"));
        assert!(out.contains("Sources/App/API.swift:14:21: note: did you mean 'self.client'?"));
        assert!(out.contains("error: swift build failed"));
        assert!(out.len() < SWIFT_FAILURE.len());
    }

    #[test]
    fn xcodebuild_failure_keeps_build_error_and_failed_command_list() {
        let out = compress(XCODE_FAILURE);
        assert!(out.contains("swift progress line(s) omitted"));
        assert!(!out.contains("Check dependencies"));
        assert!(!out.contains("CreateBuildDirectory "));
        assert!(!out.contains("CompileAssetCatalog "));
        assert!(out.contains("=== BUILD TARGET App OF PROJECT App WITH CONFIGURATION Debug ==="));
        assert!(out.contains("Sources/App/API.swift:14:9: error: cannot find 'client' in scope"));
        assert!(out.contains("** BUILD FAILED **"));
        assert!(out.contains("The following build commands failed:"));
        assert!(
            out.contains("CompileSwiftSources normal arm64 com.apple.xcode.tools.swift.compiler")
        );
        assert!(out.contains("CompileSwift normal arm64 (in target 'App' from project 'App')"));
        assert!(out.contains("(1 failure)"));
        assert!(out.len() < XCODE_FAILURE.len());
    }

    #[test]
    fn swift_test_failure_keeps_failing_case_location_and_summary() {
        let out = compress(SWIFT_TEST);
        assert!(out.contains("swift progress line(s) omitted"));
        assert!(!out.contains("Test Case '-[AppTests.UserTests testAcceptsValidEmail]' started."));
        assert!(!out.contains("testAcceptsValidEmail]' passed (0.002 seconds)."));
        assert!(!out.contains("testHandlesTimeout]' passed (0.003 seconds)."));
        assert!(out.contains(
            "Test Case '-[AppTests.UserTests testRejectsBlankEmail]' failed (0.011 seconds)."
        ));
        assert!(out.contains("Tests/AppTests/UserTests.swift:42: error:"));
        assert!(out.contains("XCTAssertEqual failed"));
        assert!(out.contains("Test Suite 'AppTests.xctest' failed at 2026-11-28 10:12:33.456."));
        assert!(out.contains("Executed 3 tests, with 1 failure (1 unexpected)"));
        assert!(out.len() < SWIFT_TEST.len());
    }

    #[test]
    fn the_lossy_step_can_be_disabled() {
        let options = Options {
            drop_swift_progress: false,
            collapse_repeats: false,
            ..Options::default()
        };
        for fixture in [SWIFT_SUCCESS, SWIFT_FAILURE, XCODE_FAILURE, SWIFT_TEST] {
            let out = compress_with_options(fixture, &options);
            assert_eq!(
                out, fixture,
                "fixture changed byte for byte with the step off"
            );
        }
    }

    #[test]
    fn never_grows_and_keeps_diagnostics() {
        for input in [SWIFT_SUCCESS, SWIFT_FAILURE, XCODE_FAILURE, SWIFT_TEST] {
            let out = compress(input);
            assert!(out.len() < input.len(), "fixture did not shrink");
            assert!(tokens::estimate_with(&out, 4) < tokens::estimate_with(input, 4));
        }
    }
}
