//! Compressor for unified/`git diff` output.
//!
//! Every added and removed line is kept, as are file headers, hunk headers
//! (which carry line numbers) and all non-diff text. Only long runs of
//! unchanged context lines are shortened, keeping a few lines on each side of
//! a change so the reader still sees what surrounds it.

use super::util;
use super::Options;

/// Number of context lines kept at each side of an omitted run.
const KEEP_CONTEXT: usize = 2;

#[cfg(test)]
fn compress(text: &str) -> String {
    compress_with_options(text, &Options::default())
}

/// Compress a unified diff using the selected lossy filters.
pub fn compress_with_options(text: &str, options: &Options) -> String {
    let normalized = util::normalize_carriage_returns(text);
    let lines = util::lines(&normalized);
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut in_hunk = false;
    let mut i = 0usize;

    while i < lines.len() {
        let line = &lines[i];

        if line.starts_with("diff --git ") {
            in_hunk = false;
            out.push(line.clone());
            i += 1;
            continue;
        }
        if line.starts_with("@@") {
            in_hunk = true;
            out.push(line.clone());
            i += 1;
            continue;
        }
        if !in_hunk {
            out.push(line.clone());
            i += 1;
            continue;
        }

        if line.starts_with(' ') {
            let start = i;
            while i < lines.len() && lines[i].starts_with(' ') {
                i += 1;
            }
            let run = &lines[start..i];
            let min_omittable = 2 * KEEP_CONTEXT + 2;
            if !options.elide_diff_context || run.len() < min_omittable {
                out.extend(run.iter().cloned());
            } else {
                // Keep the edges plus any context line that carries an error
                // signal, so a diagnostic quoted in unchanged code survives.
                let mut keep = vec![false; run.len()];
                for slot in keep.iter_mut().take(KEEP_CONTEXT) {
                    *slot = true;
                }
                for slot in keep.iter_mut().skip(run.len() - KEEP_CONTEXT) {
                    *slot = true;
                }
                for (index, context) in run.iter().enumerate() {
                    if util::must_keep(context) {
                        keep[index] = true;
                    }
                }

                let mut index = 0usize;
                while index < run.len() {
                    if keep[index] {
                        out.push(run[index].clone());
                        index += 1;
                    } else {
                        let gap_start = index;
                        while index < run.len() && !keep[index] {
                            index += 1;
                        }
                        out.push(util::omitted(index - gap_start, "diff context line(s)"));
                    }
                }
            }
            continue;
        }

        // Changed line, "\ No newline at end of file", or anything else in
        // the hunk. Keep it verbatim.
        out.push(line.clone());
        i += 1;
    }

    out.join("\n")
}

/// Heuristic detection of unified diff output.
pub fn looks_like(text: &str) -> bool {
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let Some(first) = lines.next() else {
        return false;
    };
    if first.starts_with("diff --git ") {
        return true;
    }
    if !first.starts_with("--- ") {
        return false;
    }
    let has_plus = lines.next().is_some_and(|line| line.starts_with("+++ "));
    has_plus && lines.any(|line| line.starts_with("@@ "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_diffs() {
        assert!(looks_like(
            "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n"
        ));
        assert!(looks_like("\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n"));
        assert!(!looks_like("just a normal log line\n"));
        assert!(!looks_like(
            "running 1 test\ndiff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n"
        ));
        assert!(!looks_like(
            "snapshot follows\n--- expected\n+++ actual\n@@ -1 +1 @@\n-a\n+b\n"
        ));
    }

    #[test]
    fn keeps_changed_lines_and_file_names() {
        let input = "\
diff --git a/src/main.rs b/src/main.rs
index 1234567..89abcde 100644
--- a/src/main.rs
+++ b/src/main.rs
@@ -1,3 +1,3 @@
 fn main() {
-    println!(\"old\");
+    println!(\"new\");
 }
";
        let out = compress(input);
        assert!(out.contains("diff --git a/src/main.rs b/src/main.rs"));
        assert!(out.contains("-    println!(\"old\");"));
        assert!(out.contains("+    println!(\"new\");"));
    }

    #[test]
    fn short_context_runs_are_kept_verbatim() {
        let input = "\
--- a/x
+++ b/x
@@ -1,4 +1,4 @@
 a
 b
-old
+new
";
        let out = compress(input);
        assert!(!out.contains("context line(s) omitted"));
        assert!(out.contains(" a\n b\n-old\n+new"));
    }

    #[test]
    fn long_context_runs_are_shortened_with_a_count() {
        let mut input = String::from("--- a/x\n+++ b/x\n@@ -1,12 +1,12 @@\n");
        for n in 1..=10 {
            input.push_str(&format!(" line {n}\n"));
        }
        input.push_str("-old\n+new\n");
        let out = compress(&input);
        assert!(out.contains("diff context line(s) omitted"));
        assert!(out.contains(" line 1\n"));
        assert!(out.contains(" line 10\n"));
        assert!(!out.contains(" line 5\n"));
        assert!(out.contains("-old\n+new"));
    }

    #[test]
    fn context_elision_can_be_disabled() {
        let mut input = String::from("--- a/x\n+++ b/x\n@@ -1,12 +1,12 @@\n");
        for n in 1..=10 {
            input.push_str(&format!(" line {n}\n"));
        }
        input.push_str("-old\n+new\n");
        let out = compress_with_options(
            &input,
            &Options {
                elide_diff_context: false,
                ..Options::default()
            },
        );
        assert_eq!(out, input);
        assert!(!out.contains("diff context line(s) omitted"));
    }

    #[test]
    fn error_like_context_lines_are_never_elided() {
        let mut input = String::from("--- a/x\n+++ b/x\n@@ -1,12 +1,12 @@\n");
        for n in 1..=10 {
            if n == 5 {
                input.push_str(" error: retry budget exhausted\n");
            } else {
                input.push_str(&format!(" line {n}\n"));
            }
        }
        input.push_str("-old\n+new\n");
        let out = compress(&input);
        assert!(out.contains(" error: retry budget exhausted"));
        assert!(!out.contains(" line 4\n"));
    }

    #[test]
    fn diagnostic_context_lines_are_never_elided() {
        let mut input = String::from("--- a/x\n+++ b/x\n@@ -1,12 +1,12 @@\n");
        for n in 1..=12 {
            match n {
                4 => input.push_str("  --> src/x.rs:9:5\n"),
                5 => input.push_str(" 9 |     let value = wrong;\n"),
                6 => input.push_str("   |             ^^^^^ help: fix this value\n"),
                _ => input.push_str(&format!(" line {n}\n")),
            }
        }
        input.push_str("-old\n+new\n");
        let out = compress(&input);
        assert!(out.contains("--> src/x.rs:9:5"));
        assert!(out.contains("9 |     let value = wrong;"));
        assert!(out.contains("|             ^^^^^ help: fix this value"));
        assert!(out.contains("diff context line(s) omitted"));
    }

    #[test]
    fn stack_frames_in_context_are_never_elided() {
        let mut input = String::from("--- a/x\n+++ b/x\n@@ -1,14 +1,14 @@\n");
        for n in 1..=14 {
            match n {
                4 => input.push_str("    2: demo::render::render_page\n"),
                5 => input.push_str("              at ./src/render.rs:88:21\n"),
                6 => input.push_str(
                    "    File \"/home/dev/app/lib/python/helpers.py\", line 27, in load\n",
                ),
                _ => input.push_str(&format!(" line {n}\n")),
            }
        }
        input.push_str("-old\n+new\n");
        let out = compress(&input);
        assert!(out.contains("2: demo::render::render_page"));
        assert!(out.contains("at ./src/render.rs:88:21"));
        assert!(out.contains("/home/dev/app/lib/python/helpers.py\", line 27"));
        assert!(out.contains("diff context line(s) omitted"));
    }

    #[test]
    fn no_newline_marker_survives() {
        let input = "\
--- a/x
+++ b/x
@@ -1 +1 @@
-a
+b
\\ No newline at end of file
";
        let out = compress(input);
        assert!(out.contains("\\ No newline at end of file"));
    }
}
