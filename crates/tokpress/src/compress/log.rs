//! Generic log compressor.
//!
//! Removes terminal progress noise (spinner frames, progress bars), collapses
//! runs of blank lines and repeated identical lines. Lines that mention errors,
//! warnings, panics or failures are never treated as noise, and every removed
//! run leaves a marker with its count.

use super::util;
use super::Options;

#[cfg(test)]
fn compress(text: &str) -> String {
    compress_with_options(text, &Options::default())
}

/// Compress a generic log using the selected lossy filters.
pub fn compress_with_options(text: &str, options: &Options) -> String {
    let normalized = util::normalize_carriage_returns(text);
    let mut out: Vec<String> = Vec::new();
    let mut omitted = 0usize;

    for line in normalized.split('\n') {
        if is_progress_noise(line) {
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
    out.join("\n")
}

pub(crate) fn is_progress_noise(line: &str) -> bool {
    if util::is_error_like(line) {
        return false;
    }
    let t = line.trim();
    if t.is_empty() {
        return false;
    }
    // Spinner frames such as "-", "\\", "|", "/".
    if t.len() <= 3 && t.chars().all(|c| matches!(c, '-' | '\\' | '|' | '/' | '.')) {
        return true;
    }
    // Progress bars: "[====>     ] 45%" or "[#####] 3/10".
    if t.len() <= 240
        && t.contains('[')
        && t.contains(']')
        && (t.contains('%') || t.contains("==>") || t.contains("=>"))
    {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_spinner_and_progress_bars() {
        let input = "starting\n-\n\\\n|\n/\n[=====>    ] 45%\n[=========>] 90%\ndone\n";
        let out = compress(input);
        assert!(!out.contains("45%"));
        assert!(!out.contains("90%"));
        assert!(out.contains("progress line(s) omitted"));
        assert!(out.contains("starting"));
        assert!(out.contains("done"));
    }

    #[test]
    fn progress_that_mentions_an_error_survives() {
        let out = compress("[=====>] 45% error: connection lost\n");
        assert!(out.contains("error: connection lost"));
    }

    #[test]
    fn collapses_repeated_lines_with_a_count() {
        let input = "retrying\nretrying\nretrying\nretrying\nfinal status: failed\n";
        let out = compress(input);
        assert!(out.contains("[tokpress: 3 repeated line(s) omitted]"));
        assert!(out.contains("final status: failed"));
    }

    #[test]
    fn repeat_collapsing_can_be_disabled() {
        let input = "retrying\nretrying\nretrying\nretrying\nfinal status: failed\n";
        let out = compress_with_options(
            input,
            &Options {
                collapse_repeats: false,
                ..Options::default()
            },
        );
        assert_eq!(out, input);
        assert!(!out.contains("repeated line(s) omitted"));
    }

    #[test]
    fn keeps_errors_and_warnings() {
        let input = "error: disk full\nwarning: cache cold\ninfo: retrying\n";
        let out = compress(input);
        assert!(out.contains("error: disk full"));
        assert!(out.contains("warning: cache cold"));
        assert!(out.contains("info: retrying"));
    }

    #[test]
    fn tiny_input_is_not_changed() {
        assert_eq!(compress("hi\n"), "hi\n");
    }
}
