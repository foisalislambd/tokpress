//! Compressor for package-manager install logs.
//!
//! `npm install`, `pip install`, `yarn install` and `pnpm install` print a lot
//! of transient progress: registry fetches, cache hits, download meters, step
//! banners, release notices and spinner frames. None of that explains the
//! result, but it can dominate a tool result.
//!
//! Only those progress lines are removed. Everything that a failure report
//! needs is kept: `npm WARN`/`npm ERR!` lines, pip `ERROR`/`WARNING` lines,
//! deprecation and peer-dependency warnings, packages being collected or
//! uninstalled, existing installations, resolved dependency lists, lockfile
//! changes and the final summary (`added 128 packages`, `Successfully
//! installed ...`, `Done in ...`). Removed runs leave a counted marker, and a
//! network fetch that returned an HTTP error is treated as diagnostic and kept.
//!
//! Detection is deliberately strict: a strong ecosystem marker (for example
//! `npm http fetch`, `Requirement already satisfied:` or
//! `[1/4] Resolving packages`) plus at least two removable progress lines.
//! A generic log that merely mentions "downloading" is left to the log
//! compressor.
//!
//! A traceback that survives the progress cleanup is compressed with the
//! stack-trace rules, so a crashed pip install still drops standard-library
//! frames while keeping user frames.

use super::{log, stacktrace, util, Options};

#[cfg(test)]
fn compress(text: &str) -> String {
    compress_with_options(text, &Options::default())
}

/// Whether `text` looks like a package-manager install log.
pub fn looks_like(text: &str) -> bool {
    let mut strong_marker = false;
    let mut noise = 0usize;

    for line in text.lines().take(4000) {
        let t = line.trim();
        if t.starts_with("npm http fetch ")
            || t.starts_with("npm WARN")
            || t.starts_with("npm warn")
            || t.starts_with("Requirement already satisfied:")
            || t.starts_with("Looking in indexes:")
            || t.starts_with("Successfully installed ")
            || t.starts_with("Installing collected packages:")
            || t.starts_with("yarn install v")
            || t.starts_with("[1/4] Resolving packages")
            || t.starts_with("Progress: resolved ")
        {
            strong_marker = true;
        }
        if is_noise(line) {
            noise += 1;
        }
    }

    strong_marker && noise >= 2
}

/// Compress a package-manager install log using the selected lossy filters.
pub fn compress_with_options(text: &str, options: &Options) -> String {
    let normalized = util::normalize_carriage_returns(text);
    let mut out: Vec<String> = Vec::with_capacity(normalized.lines().count());
    let mut omitted = 0usize;

    for line in normalized.split('\n') {
        if is_noise(line) {
            omitted += 1;
            continue;
        }
        flush(&mut out, &mut omitted);
        out.push(line.to_string());
    }
    flush(&mut out, &mut omitted);

    let out = util::collapse_blank_lines(out);
    let out = if options.collapse_repeats {
        util::collapse_repeats(out, 3)
    } else {
        out
    };
    let joined = out.join("\n");

    if stacktrace::looks_like(&joined) {
        stacktrace::compress_with_options(&joined, options)
    } else {
        joined
    }
}

fn flush(out: &mut Vec<String>, omitted: &mut usize) {
    if *omitted > 0 {
        out.push(util::omitted(*omitted, "install progress line(s)"));
        *omitted = 0;
    }
}

/// Whether a line is transient install progress that can be replaced by a
/// counted marker. Diagnostics always win over the noise patterns.
fn is_noise(line: &str) -> bool {
    if util::must_keep(line) {
        return false;
    }
    let t = line.trim_start();
    if t.is_empty() {
        return false;
    }

    is_npm_noise(t)
        || is_pip_noise(t)
        || is_yarn_noise(t)
        || is_pnpm_noise(t)
        || log::is_progress_noise(line)
}

fn is_npm_noise(t: &str) -> bool {
    if t.starts_with("npm http fetch ") {
        // A failed registry fetch (4xx/5xx) is diagnostic context for the
        // error that follows; only successful fetches are dropped.
        return !npm_fetch_failed(t);
    }
    t.starts_with("npm timing ")
        || t.starts_with("npm sill ")
        || t.starts_with("npm verb ")
        || t.starts_with("npm notice ")
        || t.starts_with('⸨')
        || starts_with_braille(t)
}

/// Recognise `npm http fetch GET 200 https://...` and keep a non-2xx status.
fn npm_fetch_failed(t: &str) -> bool {
    let Some(rest) = t.strip_prefix("npm http fetch ") else {
        return false;
    };
    let mut parts = rest.split_whitespace();
    let _method = parts.next();
    parts
        .next()
        .and_then(|status| status.parse::<u16>().ok())
        .is_some_and(|status| status >= 400)
}

fn starts_with_braille(t: &str) -> bool {
    t.chars()
        .next()
        .is_some_and(|ch| ('\u{2800}'..='\u{28ff}').contains(&ch))
}

fn is_pip_noise(t: &str) -> bool {
    t.starts_with("Looking in indexes:")
        || t.starts_with("Looking in links:")
        || t.starts_with("Downloading ")
        || t.starts_with("File was already downloaded")
        || t.starts_with("Using cached ")
        || t.starts_with("Requirement already satisfied:")
        || t.starts_with("Preparing metadata ")
        || t.starts_with("Getting requirements to build wheel")
        || t.starts_with("Created wheel for ")
        || t.starts_with("Stored in directory:")
        || is_download_progress(t)
}

/// Download meters from pip's rich/tqdm progress bars, for example
/// `  0%|          | 0/58 [00:00<?, ?it/s]` or
/// `  100% ━━━━━━ 62.0/62.0 kB 1.2 MB/s eta 0:00:00`.
fn is_download_progress(t: &str) -> bool {
    if t.contains('━') {
        return true;
    }
    if t.contains("%|") && t.contains('|') {
        return true;
    }
    let starts_with_digit = t.chars().next().is_some_and(|ch| ch.is_ascii_digit());
    starts_with_digit && t.contains('%') && t.contains('|')
}

fn is_yarn_noise(t: &str) -> bool {
    const CLASSIC_STEPS: &[&str] = &[
        "[1/4] Resolving packages",
        "[2/4] Fetching packages",
        "[3/4] Linking dependencies",
        "[4/4] Building fresh packages",
    ];
    if CLASSIC_STEPS.iter().any(|step| t.starts_with(step)) {
        return true;
    }
    // Yarn Berry (v2+) step banners. The lines below a `│` banner contain the
    // dependency tree and are kept.
    t.starts_with("➤ YN0000: ┌ ")
        || t.starts_with("➤ YN0000: └ Completed")
        || t.starts_with("➤ YN0000: └ Finished")
}

fn is_pnpm_noise(t: &str) -> bool {
    t.starts_with("Progress: resolved ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const NPM: &str = include_str!("../../tests/fixtures/npm_install_output.txt");
    const PIP: &str = include_str!("../../tests/fixtures/pip_install_output.txt");

    #[test]
    fn detects_real_install_logs() {
        assert!(looks_like(NPM));
        assert!(looks_like(PIP));
    }

    #[test]
    fn generic_logs_and_plain_text_are_not_install_logs() {
        assert!(!looks_like(
            "INFO downloading updates\nINFO downloading models\n"
        ));
        assert!(!looks_like(
            "Downloading data...\nDownloading more data...\n"
        ));
        assert!(!looks_like("Compiling a v1.0.0\nCompiling b v1.0.0\n"));
        assert!(!looks_like("hello\nworld\n"));
        // A single npm warning is not enough to select this compressor.
        assert!(!looks_like("npm WARN optional dep failed, continuing\n"));
    }

    #[test]
    fn npm_drops_progress_and_keeps_warnings_and_summary() {
        let out = compress(NPM);
        // Transient progress is gone.
        assert!(!out.contains("npm http fetch GET 200"));
        assert!(!out.contains("npm timing"));
        assert!(!out.contains("idealTree"));
        assert!(out.contains("install progress line(s) omitted"));
        // Warnings, deprecations, engine mismatches and optional dependency
        // skips survive byte for byte.
        assert!(out.contains(
            "npm warn deprecated inflight@1.0.6: This module is not supported, and leaks memory."
        ));
        assert!(out.contains("npm warn EBADENGINE Unsupported engine {"));
        assert!(out.contains("package: 'vite@5.4.0',"));
        assert!(out.contains("required: { node: '^18.0.0 || >=20.0.0' },"));
        assert!(out.contains("npm WARN notsup SKIPPING OPTIONAL DEPENDENCY: Unsupported platform"));
        assert!(out.contains("added 128 packages, and audited 129 packages in 6s"));
        assert!(out.contains("12 packages are looking for funding"));
        assert!(out.contains("found 0 vulnerabilities"));
        // Release notices are irrelevant to the install result.
        assert!(!out.contains("New minor version of npm available"));
    }

    #[test]
    fn npm_failed_fetches_are_kept_as_diagnostics() {
        let input = "\
npm http fetch GET 200 https://registry.npmjs.org/a 20ms
npm http fetch GET 500 https://registry.npmjs.org/broken 30ms
npm http fetch GET 404 https://registry.npmjs.org/missing 40ms
";
        let out = compress(input);
        assert!(!out.contains("GET 200"));
        assert!(out.contains("npm http fetch GET 500 https://registry.npmjs.org/broken 30ms"));
        assert!(out.contains("npm http fetch GET 404 https://registry.npmjs.org/missing 40ms"));
    }

    #[test]
    fn npm_errors_are_never_dropped() {
        let input = "\
npm http fetch GET 200 https://registry.npmjs.org/react 20ms
npm http fetch GET 200 https://registry.npmjs.org/react-dom 21ms
npm ERR! code ERESOLVE
npm ERR! ERESOLVE unable to resolve dependency tree
npm ERR! While resolving: app@1.0.0
npm ERR! Found: react@18.2.0
npm ERR! node_modules/react
";
        let out = compress(input);
        assert!(out.contains("npm ERR! code ERESOLVE"));
        assert!(out.contains("npm ERR! ERESOLVE unable to resolve dependency tree"));
        assert!(out.contains("npm ERR! Found: react@18.2.0"));
        assert!(util::must_keep("npm ERR! code ERESOLVE"));
    }

    #[test]
    fn pip_drops_download_and_cache_noise_and_keeps_results() {
        let out = compress(PIP);
        assert!(!out.contains("Looking in indexes:"));
        assert!(!out.contains("Downloading requests-2.31.0"));
        assert!(!out.contains("Using cached idna-3.6"));
        assert!(!out.contains("Requirement already satisfied: six>=1.5"));
        assert!(!out.contains("Preparing metadata"));
        assert!(!out.contains("Stored in directory:"));
        assert!(!out.contains("0%|"));
        assert!(!out.contains("━━━━"));
        assert!(out.contains("install progress line(s) omitted"));

        // Every collected package, the install plan, uninstall context and the
        // final summary survive.
        assert!(out.contains("Collecting requests==2.31.0"));
        assert!(out.contains("Collecting certifi>=2017.4.17 (from requests==2.31.0)"));
        assert!(out.contains("Installing collected packages: urllib3, idna,"));
        assert!(out.contains("Found existing installation: requests 2.30.0"));
        assert!(out.contains("Successfully uninstalled requests-2.30.0"));
        assert!(out.contains(
            "Successfully installed certifi-2024.2.2 charset-normalizer-3.3.2 idna-3.6 pandas-2.2.0 python-dateutil-2.9.0 requests-2.31.0 urllib3-2.2.1"
        ));
        assert!(out.contains("WARNING: Running pip as the 'root' user"));
    }

    #[test]
    fn pip_failure_details_survive() {
        let input = "\
Looking in indexes: https://pypi.org/simple
Downloading https://files.pythonhosted.org/packages/a/b/c/old.whl (10 kB)
Requirement already satisfied: six in /usr/lib/python3/dist-packages (1.16.0)
Collecting missing-package==9.9.9
  Downloading missing_package-9.9.9-py3-none-any.whl (12 kB)
ERROR: Could not find a version that satisfies the requirement missing-package==9.9.9 (from versions: none)
ERROR: No matching distribution found for missing-package==9.9.9
";
        let out = compress(input);
        assert!(out.contains("Collecting missing-package==9.9.9"));
        assert!(out.contains(
            "ERROR: Could not find a version that satisfies the requirement missing-package==9.9.9 (from versions: none)"
        ));
        assert!(out.contains("ERROR: No matching distribution found for missing-package==9.9.9"));
        assert!(out.contains("install progress line(s) omitted"));
    }

    #[test]
    fn yarn_progress_steps_are_dropped_and_warnings_kept() {
        let input = "\
yarn install v1.22.22
[1/4] Resolving packages...
[2/4] Fetching packages...
warning \"eslint > @typescript-eslint/parser@6.21.0\" has unmet peer dependency \"eslint@^8.0.0\".
[3/4] Linking dependencies...
[4/4] Building fresh packages...
success Saved lockfile.
Done in 14.32s.
";
        assert!(looks_like(input));
        let out = compress(input);
        assert!(!out.contains("[1/4] Resolving packages"));
        assert!(!out.contains("[2/4] Fetching packages"));
        assert!(!out.contains("[3/4] Linking dependencies"));
        assert!(!out.contains("[4/4] Building fresh packages"));
        assert!(out.contains(
            "warning \"eslint > @typescript-eslint/parser@6.21.0\" has unmet peer dependency"
        ));
        assert!(out.contains("success Saved lockfile."));
        assert!(out.contains("Done in 14.32s."));
    }

    #[test]
    fn pnpm_progress_lines_are_dropped_and_summary_kept() {
        let input = "\
Progress: resolved 1, reused 0, downloaded 0, added 0
Progress: resolved 24, reused 20, downloaded 4, added 4, done
Packages: +4
++++
dependencies:
+ express 4.18.2
+ pg 8.11.3
Done in 1.2s
";
        assert!(looks_like(input));
        let out = compress(input);
        assert!(!out.contains("Progress: resolved"));
        assert!(out.contains("Packages: +4"));
        assert!(out.contains("+ express 4.18.2"));
        assert!(out.contains("+ pg 8.11.3"));
        assert!(out.contains("Done in 1.2s"));
    }

    #[test]
    fn unknown_text_is_returned_unchanged() {
        let input = "hello\nworld\n";
        assert_eq!(compress(input), input);
    }

    #[test]
    fn repeat_collapsing_can_be_disabled() {
        let input = "\
npm http fetch GET 200 https://registry.npmjs.org/a 20ms
npm http fetch GET 200 https://registry.npmjs.org/b 21ms
note: using cache
note: using cache
note: using cache
";
        let out = compress_with_options(
            input,
            &Options {
                collapse_repeats: false,
                ..Options::default()
            },
        );
        assert!(!out.contains("npm http fetch"));
        assert_eq!(out.matches("note: using cache").count(), 3);
    }

    #[test]
    fn fixture_never_grows_in_tokens_or_bytes() {
        for fixture in [NPM, PIP] {
            let out = compress(fixture);
            assert!(crate::tokens::estimate(&out) < crate::tokens::estimate(fixture));
            assert!(out.len() < fixture.len());
        }
        assert_eq!(compress(""), "");
    }
}
