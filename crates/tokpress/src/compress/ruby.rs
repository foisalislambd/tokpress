//! Compressor for Ruby toolchain output: Bundler, RSpec, RuboCop and Rake.
//!
//! A cold `bundle install`, a failing RSpec suite or a RuboCop run prints a
//! progress line per gem, example or inspected file. Those lines dominate an
//! agent's tool result even when the command failed.
//!
//! Only that progress is removed. Everything needed to understand the result
//! stays verbatim:
//!
//! * Bundler resolution failures and the `Bundle complete!` summary,
//! * RSpec's `Failures:` / `Failed examples:` blocks, every `Failure/Error:`,
//!   failing example, backtrace frame with `file:line`, and the summary,
//! * RuboCop's offending `path.rb:line:column: C: ...` headers, message, source
//!   excerpt, caret and the `files inspected` summary,
//! * Rake's `rake aborted!`, exception, task frames and `Tasks: TOP =>` summary.
//!
//! Detection needs a real Ruby tool marker plus at least two removable progress
//! lines, so an application log that merely mentions RSpec or Bundler stays
//! with the generic log compressor. A counted marker at the top reports the
//! total number of removed lines.

use super::{log, stacktrace, util, Options};

#[cfg(test)]
fn compress(text: &str) -> String {
    compress_with_options(text, &Options::default())
}

/// Whether `text` looks like Bundler, RSpec, RuboCop or Rake output.
pub fn looks_like(text: &str) -> bool {
    let mut strong_marker = false;
    let mut noise = 0usize;

    for line in text.lines().take(4000) {
        let t = line.trim();
        if is_strong_marker(t) {
            strong_marker = true;
        }
        if is_noise(line, true) {
            noise += 1;
        }
    }

    strong_marker && noise >= 2
}

/// Compress Ruby tool output using the selected lossy filters.
pub fn compress_with_options(text: &str, options: &Options) -> String {
    let normalized = util::normalize_carriage_returns(text);
    let mut out: Vec<String> = Vec::with_capacity(normalized.lines().count());
    let mut omitted = 0usize;

    for line in normalized.split('\n') {
        if is_noise(line, options.drop_ruby_progress) {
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
        out.insert(0, util::omitted(omitted, "ruby progress line(s)"));
    }
    let joined = out.join("\n");

    // A Ruby tool can embed a traceback (for example a failing Rake task that
    // shells out to Python or Node). Reuse the existing stack-frame cleanup;
    // user frames and source locations survive there.
    if stacktrace::looks_like(&joined) {
        stacktrace::compress_with_options(&joined, options)
    } else {
        joined
    }
}

/// A marker printed by the tool itself, not by an application. Two removable
/// progress lines confirm the format.
fn is_strong_marker(t: &str) -> bool {
    (t.starts_with("Fetching gem metadata from ") && t.contains("rubygems"))
        || t.starts_with("Bundle complete!")
        || t.starts_with("Bundler could not find")
        || t.starts_with("Bundler::")
        || t.starts_with("Failed examples:")
        || t.starts_with("rspec ./")
        || is_rspec_summary(t)
        || t.starts_with("Inspecting ") && t.ends_with(" files")
        || t.starts_with("Offenses:")
        || t.starts_with("rake aborted!")
        || t.starts_with("Tasks: TOP =>")
}

/// Results, diagnostics and summaries that share a prefix with removable
/// progress but must survive verbatim. Diagnostics always win over progress.
fn must_keep_ruby_line(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("Failures:")
        || t.starts_with("Failed examples:")
        || t.starts_with("Failure/Error:")
        || t.starts_with("rspec ./")
        || t.starts_with("Bundle complete!")
        || t.starts_with("Bundler could not find")
        || t.starts_with("Bundler::")
        || is_rspec_summary(t)
        || t.starts_with("Offenses:")
        || is_rubocop_offense(t)
        || t.contains(" files inspected,")
        || t.starts_with("rake aborted!")
        || t.starts_with("Tasks: TOP =>")
        || (t.starts_with("# ./") && t.contains(".rb:"))
        || (t.starts_with("from ") && t.contains(".rb:"))
}

/// RSpec's `48 examples, 2 failures` result line (with or without the
/// `Finished in ... (files took ...)` timing prefix).
fn is_rspec_summary(t: &str) -> bool {
    if t.starts_with("Finished in ") {
        return t.contains(" examples,") && t.contains(" failures");
    }
    let Some((count, rest)) = t.split_once(" examples,") else {
        return false;
    };
    !count.is_empty()
        && count.bytes().all(|b| b.is_ascii_digit())
        && rest.trim_start().starts_with(|c: char| c.is_ascii_digit())
        && rest.contains(" failure")
}

/// A RuboCop diagnostic header: `path/file.rb:12:5: C: Cop/Name: message`.
fn is_rubocop_offense(t: &str) -> bool {
    let Some((path, rest)) = t.split_once(':') else {
        return false;
    };
    if !path.ends_with(".rb") && !path.ends_with(".rake") {
        return false;
    }
    let mut parts = rest.splitn(4, ':');
    let Some(line) = parts.next() else {
        return false;
    };
    let Some(column) = parts.next() else {
        return false;
    };
    let Some(severity) = parts.next() else {
        return false;
    };
    line.bytes().all(|b| b.is_ascii_digit())
        && column.bytes().all(|b| b.is_ascii_digit())
        && matches!(severity.trim(), "C" | "W" | "E" | "F" | "R" | "I")
}

/// Whether a line is transient Ruby-tool progress that the counted marker can
/// replace.
fn is_noise(line: &str, drop_progress: bool) -> bool {
    if !drop_progress || util::must_keep(line) || must_keep_ruby_line(line) {
        return false;
    }
    let t = line.trim_start();
    if t.is_empty() {
        return false;
    }

    is_dot_progress(t)
        || is_bundler_noise(t)
        || is_rspec_noise(t)
        || is_rubocop_noise(t)
        || is_rake_noise(t)
        || log::is_progress_noise(line)
}

/// RSpec's progress line (`....F....*...`) and RuboCop's inspection line
/// (`....C.....W`). Each character is just a per-item result already spelled
/// out in the retained failure/offense details and summary.
fn is_dot_progress(t: &str) -> bool {
    t.len() >= 3
        && t.chars()
            .all(|c| matches!(c, '.' | 'F' | 'f' | '*' | ',' | 'C' | 'W' | 'E'))
        && t.contains('.')
}

/// Bundler's per-gem fetch/install/use rows and resolution banner. Failures
/// such as `Could not find gem ...` are protected by `util::must_keep` above.
fn is_bundler_noise(t: &str) -> bool {
    (t.starts_with("Fetching gem metadata from ") && t.contains("rubygems"))
        || t == "Resolving dependencies..."
        || t.starts_with("Fetching ")
        || t.starts_with("Installing ")
        || t.starts_with("Using ")
}

/// RSpec's timing preamble. The `N examples, M failures` result is retained.
fn is_rspec_noise(t: &str) -> bool {
    t.starts_with("Finished in ") && t.contains("files took") && t.contains(" seconds")
}

/// RuboCop's `Inspecting N files` banner.
fn is_rubocop_noise(t: &str) -> bool {
    t.starts_with("Inspecting ") && t.ends_with(" files")
}

/// Rake's `--trace` task invocation/execution rows. `rake aborted!`, the
/// exception and `Tasks: TOP =>` are retained.
fn is_rake_noise(t: &str) -> bool {
    t.starts_with("** Invoke ") || t.starts_with("** Execute ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens;

    const BUNDLE_SUCCESS: &str = include_str!("../../tests/fixtures/bundle_install_output.txt");
    const BUNDLE_FAILURE: &str = include_str!("../../tests/fixtures/bundle_install_failure.txt");
    const RSPEC: &str = include_str!("../../tests/fixtures/rspec_output.txt");
    const RUBOCOP: &str = include_str!("../../tests/fixtures/rubocop_output.txt");
    const RAKE: &str = include_str!("../../tests/fixtures/rake_failure.txt");

    #[test]
    fn detects_ruby_tool_output_formats() {
        for fixture in [BUNDLE_SUCCESS, BUNDLE_FAILURE, RSPEC, RUBOCOP, RAKE] {
            assert!(looks_like(fixture), "Ruby tool output was not detected");
        }
    }

    #[test]
    fn application_logs_that_mention_ruby_tools_are_not_reclassified() {
        let app = "\
INFO building frontend with rspec
INFO bundle finished
INFO inspecting files
INFO server started
";
        assert!(!looks_like(app));

        // A stray progress-looking row without a real tool marker stays generic.
        let rows = "\
...................
INFO server started
";
        assert!(!looks_like(rows));
    }

    #[test]
    fn bundle_success_drops_gem_progress_but_keeps_the_summary() {
        let out = compress(BUNDLE_SUCCESS);
        assert!(out.contains("ruby progress line(s) omitted"));
        assert!(!out.contains("Fetching gem metadata from"));
        assert!(!out.contains("Resolving dependencies..."));
        assert!(!out.contains("Fetching rake 13.0.6"));
        assert!(!out.contains("Installing rake 13.0.6"));
        assert!(!out.contains("Using bundler 2.4.22"));
        assert!(out.contains("Bundle complete! 18 Gemfile dependencies, 62 gems now installed."));
        assert!(out.contains("bundle info [gemname]"));
        assert!(out.len() < BUNDLE_SUCCESS.len());
    }

    #[test]
    fn bundle_failure_keeps_resolution_errors() {
        let out = compress(BUNDLE_FAILURE);
        assert!(out.contains("ruby progress line(s) omitted"));
        assert!(!out.contains("Fetching gem metadata from"));
        assert!(!out.contains("Installing rspec 3.12.0"));
        assert!(out.contains("Bundler could not find compatible versions for gem \"rails\""));
        assert!(out.contains("rails (~> 7.1)"));
        assert!(out.contains("Could not find gem 'rspec (~> 3.99)' in locally installed gems."));
        assert!(
            out.contains("ERROR: Could not find a valid gem 'rspec' (>= 3.99) in any repository")
        );
        assert!(out.len() < BUNDLE_FAILURE.len());
    }

    #[test]
    fn rspec_failure_keeps_failures_locations_and_failed_examples() {
        let out = compress(RSPEC);
        assert!(out.contains("ruby progress line(s) omitted"));
        assert!(!out.contains("....F"));
        assert!(!out.contains("Finished in 0.42 seconds"));
        assert!(out.contains("Failures:"));
        assert!(out.contains("1) User#validate rejects a blank email"));
        assert!(out.contains("Failure/Error: expect(user).not_to be_valid"));
        assert!(out.contains("expected a valid user to be invalid, but the record was saved"));
        assert!(out
            .contains("# ./spec/models/user_spec.rb:42:in `block (3 levels) in <top (required)>'"));
        assert!(out.contains("# ./app/models/user.rb:18:in `valid?'"));
        assert!(out.contains("2) SessionsController#create rejects expired tokens FAILURE"));
        assert!(out.contains("48 examples, 2 failures"));
        assert!(out.contains("Failed examples:"));
        assert!(out
            .contains("rspec ./spec/models/user_spec.rb:38 # User#validate rejects a blank email"));
        assert!(out.contains("rspec ./spec/requests/sessions_spec.rb:81"));
        assert!(out.len() < RSPEC.len());
    }

    #[test]
    fn rubocop_keeps_offenses_locations_and_summary() {
        let out = compress(RUBOCOP);
        assert!(out.contains("ruby progress line(s) omitted"));
        assert!(!out.contains("Inspecting 42 files"));
        assert!(!out.contains("....C"));
        assert!(out.contains("Offenses:"));
        assert!(out.contains("app/models/user.rb:12:5: C: [Correctable] Style/RedundantReturn: Avoid redundant return."));
        assert!(out.contains("  return user"));
        assert!(out.contains("  ^^^^^^^^^^^"));
        assert!(out.contains("spec/models/user_spec.rb:42:11: W: Lint/UselessAssignment"));
        assert!(out.contains("42 files inspected, 2 offenses detected, 0 offenses corrected"));
        assert!(out.len() < RUBOCOP.len());
    }

    #[test]
    fn rake_failure_keeps_exception_frames_and_task_summary() {
        let out = compress(RAKE);
        assert!(out.contains("ruby progress line(s) omitted"));
        assert!(!out.contains("** Invoke db:migrate"));
        assert!(!out.contains("** Execute db:load_config"));
        assert!(out.contains("rake aborted!"));
        assert!(out.contains("NameError: undefined local variable or method `database_url'"));
        assert!(out.contains("/home/dev/app/Rakefile:12:in `block in <top (required)>'"));
        assert!(out.contains("Tasks: TOP => db:migrate => db:load_config"));
        assert!(out.len() < RAKE.len());
    }

    #[test]
    fn the_lossy_step_can_be_disabled() {
        let options = Options {
            drop_ruby_progress: false,
            collapse_repeats: false,
            ..Options::default()
        };
        for fixture in [BUNDLE_SUCCESS, BUNDLE_FAILURE, RSPEC, RUBOCOP, RAKE] {
            let out = compress_with_options(fixture, &options);
            assert_eq!(
                out, fixture,
                "fixture changed byte for byte with the step off"
            );
        }
    }

    #[test]
    fn never_grows_and_keeps_diagnostics() {
        for input in [BUNDLE_SUCCESS, BUNDLE_FAILURE, RSPEC, RUBOCOP, RAKE] {
            let out = compress(input);
            assert!(out.len() < input.len(), "fixture did not shrink");
            assert!(tokens::estimate_with(&out, 4) < tokens::estimate_with(input, 4));
        }
    }
}
