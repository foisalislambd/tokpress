//! Compressor for JavaScript/TypeScript bundler output.
//!
//! webpack, Vite, Next.js, Rollup, Astro, Nuxt and Parcel spend most of a build
//! on transient progress: tool banners, phase lines (`transforming...`,
//! `Collecting page data ...`), per-module inventories and timings. On a real
//! project those lines dominate the tool result even when the build failed.
//!
//! Only that progress is removed. Everything needed to understand or fix the
//! result is kept verbatim:
//!
//! * every bundler error and warning (`ERROR in ...`, `WARNING in ...`,
//!   `[vite:...] ...`, `[!] Error: ...`, `Failed to compile.`, `Type error:`),
//! * the source file, line, column and code frame that explain the failure,
//! * emitted asset tables and dist file sizes, Next.js route tables and the
//!   final build summaries (`webpack ... compiled ...`, `✓ built in ...`,
//!   `created ... in ...`, `✨ Built in ...`, `✔ Client built in ...`).
//!
//! Detection needs a real bundler marker plus at least two removable progress
//! lines, so an application log that merely mentions Vite or webpack stays with
//! the generic log compressor. A counted marker at the top reports the total
//! number of removed lines.

use super::{log, stacktrace, util, Options};

#[cfg(test)]
fn compress(text: &str) -> String {
    compress_with_options(text, &Options::default())
}

/// Whether `text` looks like JavaScript/TypeScript bundler output.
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

/// Compress bundler output using the selected lossy filters.
pub fn compress_with_options(text: &str, options: &Options) -> String {
    let normalized = util::normalize_carriage_returns(text);
    let mut out: Vec<String> = Vec::with_capacity(normalized.lines().count());
    let mut omitted = 0usize;

    for line in normalized.split('\n') {
        if is_noise(line, options.drop_frontend_progress) {
            omitted += 1;
            continue;
        }
        // Blank lines around removed progress belong to the same run. Folding
        // them in keeps the output tight instead of preserving the gap left by
        // a phase or module block.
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
        out.insert(0, util::omitted(omitted, "frontend build progress line(s)"));
    }
    let joined = out.join("\n");

    // A bundler plugin can print a Node.js traceback inside an otherwise normal
    // build. Reuse the stack-frame cleanup; user frames and source locations
    // survive there.
    if stacktrace::looks_like(&joined) {
        stacktrace::compress_with_options(&joined, options)
    } else {
        joined
    }
}

/// A tool marker strong enough that two progress lines confirm the format.
/// These phrases are printed by the bundlers themselves, not by applications.
fn is_strong_marker(t: &str) -> bool {
    (t.starts_with("vite v") && t.contains(" building "))
        || t.starts_with("▲ Next.js ")
        || (t.starts_with("webpack ") && t.contains(" compiled "))
        || t.starts_with("rollup v")
        || (t.starts_with("Nuxt ") && t.contains(" with Nitro "))
        || (t.starts_with("astro ") && t.contains("building for production"))
        || t.starts_with("@parcel/")
}

/// Results, diagnostics and output summaries that share a prefix with removable
/// progress but must survive verbatim. Diagnostics always win over progress.
fn must_keep_frontend_line(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("(!)")
        || t.starts_with("[!]")
        || t.starts_with("✘")
        || t.starts_with("[vite:")
        || t.starts_with("@parcel/")
        || t.starts_with("Build error occurred")
        || t.starts_with("Failed to compile")
        || t.starts_with("Type error:")
        || t.starts_with("Module not found:")
        || t.starts_with("Error:")
        || t.starts_with("error during build:")
        || t.starts_with("webpack ") && t.contains(" compiled ")
        || t.starts_with("asset ")
        || t.starts_with("Entrypoint ")
        || t.starts_with("dist/")
        || t.starts_with("created ")
        || t.starts_with("✓ built in")
        || t.starts_with("✨ Built in")
        || t.starts_with("✓ Completed in")
        || t.starts_with("✔ Client built in")
        || t.starts_with("✔ Server built in")
        || t.starts_with("✨ Build complete")
        || t.starts_with("Route (")
        || t.starts_with("First Load JS")
        || t.starts_with("+ First Load JS")
        || t.starts_with("┌")
        || t.starts_with("├")
        || t.starts_with("└")
}

/// Whether a line is transient bundler progress that can be replaced by the
/// counted marker.
fn is_noise(line: &str, drop_progress: bool) -> bool {
    if !drop_progress || util::must_keep(line) || must_keep_frontend_line(line) {
        return false;
    }
    let t = line.trim_start();
    if t.is_empty() {
        return false;
    }

    is_vite_noise(t)
        || is_next_noise(t)
        || is_webpack_noise(line, t)
        || is_rollup_noise(t)
        || is_astro_noise(t)
        || is_nuxt_noise(t)
        || is_parcel_noise(t)
        || log::is_progress_noise(line)
}

/// Vite's banner and phase lines. The emitted `dist/...` table and the final
/// `✓ built in ...` summary are kept.
fn is_vite_noise(t: &str) -> bool {
    (t.starts_with("vite v") && t.contains(" building "))
        || t == "transforming..."
        || t == "rendering chunks..."
        || t == "computing gzip size..."
        || t == "building for production..."
        || (t.starts_with("✓ ") && t.ends_with(" modules transformed."))
        || (t.starts_with("✓ ") && t.ends_with(" modules transformed"))
}

/// Next.js build phase lines. Checkmarked result lines (`✓ Compiled
/// successfully`, `✓ Generating static pages (5/5)`) are kept as summaries.
fn is_next_noise(t: &str) -> bool {
    t.starts_with("▲ Next.js ")
        || (!t.starts_with('✓') && t.starts_with("Creating an optimized production build"))
        || (!t.starts_with('✓') && t.starts_with("Linting and checking validity of types"))
        || (!t.starts_with('✓') && t.starts_with("Collecting page data"))
        || (!t.starts_with('✓') && t.starts_with("Generating static pages ("))
        || (!t.starts_with('✓') && t.starts_with("Finalizing page optimization"))
        || (!t.starts_with('✓') && t.starts_with("Collecting build traces"))
}

/// webpack metadata and the internal module inventory. Emitted assets and the
/// final `webpack ... compiled ...` summary are kept.
fn is_webpack_noise(line: &str, t: &str) -> bool {
    t.starts_with("Hash: ")
        || t.starts_with("Version: webpack ")
        || t.starts_with("Time: ")
        || t.starts_with("Built at: ")
        || t.starts_with("Environment: ")
        || t.starts_with("orphan modules ")
        || t.starts_with("runtime modules ")
        || t.starts_with("cacheable modules ")
        || t.starts_with("modules by path ")
        || t.starts_with("modules by identifier ")
        || t.starts_with("modules by layer ")
        || t.starts_with("built modules ")
        || (t.starts_with("external ") && t.contains("[built]"))
        || is_indented_webpack_module(line, t)
}

/// A `    ./src/index.tsx 1.2 KiB [built] [code generated]` inventory row.
fn is_indented_webpack_module(line: &str, t: &str) -> bool {
    (line.starts_with(' ') || line.starts_with('\t'))
        && (t.contains("[built]") || t.contains("[code generated]") || t.contains("[orphan]"))
}

/// Rollup's banner and bundle-start line. The `created ... in ...` result and
/// every warning/error block are kept.
fn is_rollup_noise(t: &str) -> bool {
    t.starts_with("rollup v") || t.starts_with("bundles ")
}

/// Astro's banner, per-page build rows and static-route generation progress.
fn is_astro_noise(t: &str) -> bool {
    (t.starts_with("astro ") && t.contains("building for production"))
        || t.starts_with("▶ ")
        || t == "generating static routes"
        || t == "generating static routes..."
        || t.starts_with("building client (vite)")
        || t.starts_with("building server (vite)")
}

/// Nuxt's banner and phase progress. The `✔ ... built in ...` and
/// `✨ Build complete!` summaries are kept.
fn is_nuxt_noise(t: &str) -> bool {
    (t.starts_with("Nuxt ") && t.contains(" with Nitro "))
        || t.starts_with("ℹ Building client")
        || t.starts_with("ℹ Building server")
        || t.starts_with("ℹ Vite client warming up")
        || t.starts_with("ℹ Vite server warming up")
        || t.starts_with("ℹ Compiled client")
        || t.starts_with("ℹ Compiled server")
}

/// Parcel's phase banners. Errors (`@parcel/...`) and the `✨ Built in ...`
/// summary are kept.
fn is_parcel_noise(t: &str) -> bool {
    matches!(
        t,
        "Building..." | "Bundling..." | "Optimizing..." | "Packaging..." | "Transforming..."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens;

    const WEBPACK: &str = include_str!("../../tests/fixtures/webpack_build_success.txt");
    const VITE_SUCCESS: &str = include_str!("../../tests/fixtures/vite_build_success.txt");
    const VITE_FAILURE: &str = include_str!("../../tests/fixtures/vite_build_failure.txt");
    const NEXT_FAILURE: &str = include_str!("../../tests/fixtures/nextjs_build_failure.txt");
    const ROLLUP_FAILURE: &str = include_str!("../../tests/fixtures/rollup_build_failure.txt");
    const ASTRO_FAILURE: &str = include_str!("../../tests/fixtures/astro_build_failure.txt");
    const NUXT_SUCCESS: &str = include_str!("../../tests/fixtures/nuxt_build_success.txt");
    const PARCEL_FAILURE: &str = include_str!("../../tests/fixtures/parcel_build_failure.txt");

    #[test]
    fn detects_bundler_output_formats() {
        for fixture in [
            WEBPACK,
            VITE_SUCCESS,
            VITE_FAILURE,
            NEXT_FAILURE,
            ROLLUP_FAILURE,
            ASTRO_FAILURE,
            NUXT_SUCCESS,
            PARCEL_FAILURE,
        ] {
            assert!(looks_like(fixture), "bundler output was not detected");
        }
    }

    #[test]
    fn application_logs_that_mention_bundlers_are_not_reclassified() {
        let app = "\
INFO building frontend with vite
INFO webpack finished
INFO transforming assets
INFO server started
";
        assert!(!looks_like(app));

        // A bare asset/module row without a real tool marker stays generic.
        let rows = "\
asset app.js 1.2 KiB [emitted]
modules by path ./src/ 1.2 KiB
INFO server started
";
        assert!(!looks_like(rows));
    }

    #[test]
    fn webpack_drops_metadata_and_module_inventory_but_keeps_assets_and_warnings() {
        let out = compress(WEBPACK);
        assert!(out.contains("frontend build progress line(s) omitted"));
        assert!(!out.contains("Hash: "));
        assert!(!out.contains("Version: webpack"));
        assert!(!out.contains("Time: "));
        assert!(!out.contains("Built at: "));
        assert!(!out.contains("orphan modules"));
        assert!(!out.contains("runtime modules"));
        assert!(!out.contains("cacheable modules"));
        assert!(!out.contains("modules by path"));
        assert!(!out.contains("node_modules/react/index.js"));
        assert!(out.contains("asset static/js/main.4f2a1c.js"));
        assert!(out.contains("asset index.html 1.42 KiB"));
        assert!(out.contains("WARNING in ./src/legacy/format.ts 14:9-36"));
        assert!(out.contains("export 'formatDate' (imported as 'formatDate') was not found"));
        assert!(out.contains(" @ ./src/components/Report.tsx 8:0-52 42:18-30"));
        assert!(out.contains("webpack 5.91.0 compiled with 1 warning in 4210 ms"));
        assert!(out.len() < WEBPACK.len());
    }

    #[test]
    fn vite_success_drops_phases_but_keeps_dist_sizes_and_summary() {
        let out = compress(VITE_SUCCESS);
        assert!(out.contains("frontend build progress line(s) omitted"));
        assert!(!out.contains("vite v5.4.8 building"));
        assert!(!out.contains("transforming..."));
        assert!(!out.contains("rendering chunks..."));
        assert!(!out.contains("computing gzip size..."));
        assert!(!out.contains("42 modules transformed"));
        assert!(out.contains("dist/index.html                   0.46 kB"));
        assert!(out.contains("dist/assets/index-9b3d7e.js     142.11 kB"));
        assert!(out.contains("✓ built in 1.42s"));
        assert!(out.len() < VITE_SUCCESS.len());
    }

    #[test]
    fn vite_failure_keeps_the_plugin_error_file_location_and_code_frame() {
        let out = compress(VITE_FAILURE);
        assert!(out.contains("frontend build progress line(s) omitted"));
        assert!(!out.contains("vite v5.4.8 building"));
        assert!(!out.contains("38 modules transformed"));
        assert!(out.contains("[vite:build-import-analysis] Failed to parse source"));
        assert!(out.contains("file: /home/dev/app/src/components/Chart.tsx:12:9"));
        assert!(out.contains("12 |     <svg viewBox=\"0 0 100 100\">"));
        assert!(out.contains("   |          ^"));
        assert!(out.contains("error during build:"));
        assert!(out.contains(
            "Error: Failed to parse source for import analysis because the content contains invalid JS syntax."
        ));
        assert!(out.len() < VITE_FAILURE.len());
    }

    #[test]
    fn nextjs_failure_keeps_type_error_location_source_and_worker_exit() {
        let out = compress(NEXT_FAILURE);
        assert!(out.contains("frontend build progress line(s) omitted"));
        assert!(!out.contains("▲ Next.js 14.2.3"));
        assert!(!out.contains("Creating an optimized production build"));
        assert!(!out.contains("Collecting page data"));
        assert!(!out.contains("Generating static pages (0/5)"));
        assert!(!out.contains("Finalizing page optimization"));
        assert!(!out.contains("Collecting build traces"));
        assert!(out.contains("✓ Compiled successfully"));
        assert!(out.contains("✓ Generating static pages (5/5)"));
        assert!(out.contains("Failed to compile."));
        assert!(out.contains("./app/dashboard/page.tsx:12:18"));
        assert!(out.contains("Type error: Property 'name' does not exist on type '{}'."));
        assert!(out.contains("> 12 |   return <h1>{user.name}</h1>;"));
        assert!(out.contains("     |                  ^"));
        assert!(out.contains("Next.js build worker exited with code: 1 and signal: null"));
        assert!(out.len() < NEXT_FAILURE.len());
    }

    #[test]
    fn rollup_failure_keeps_warnings_and_resolution_error() {
        let out = compress(ROLLUP_FAILURE);
        assert!(out.contains("frontend build progress line(s) omitted"));
        assert!(!out.contains("rollup v4.18.0"));
        assert!(!out.contains("bundles src/main.js"));
        assert!(out.contains("(!) Circular dependency"));
        assert!(out.contains("src/store/user.js -> src/store/index.js -> src/store/user.js"));
        assert!(out.contains("[!] Error: Could not resolve './missing' from src/main.js"));
        assert!(out.contains("Error: Could not resolve './missing' from src/main.js"));
        assert!(out.len() < ROLLUP_FAILURE.len());
    }

    #[test]
    fn astro_failure_keeps_the_failing_page_and_its_source_location() {
        let out = compress(ASTRO_FAILURE);
        assert!(out.contains("frontend build progress line(s) omitted"));
        assert!(!out.contains("astro v4.10.4 building for production"));
        assert!(!out.contains("generating static routes"));
        assert!(!out.contains("building client (vite)"));
        assert!(!out.contains("building server (vite)"));
        assert!(out.contains("✘ Failed to generate page /blog/hello"));
        assert!(out.contains("file: /home/dev/app/src/pages/blog/[slug].astro:8:12"));
        assert!(out.contains(" 8 | const post = await getEntry('blog', slug).data;"));
        assert!(out.contains("   |            ^"));
        assert!(out.contains("Error: Cannot read properties of undefined (reading 'data')"));
        assert!(out.contains("at getBlogEntry (/home/dev/app/src/lib/content.ts:21:11)"));
        assert!(out.len() < ASTRO_FAILURE.len());
    }

    #[test]
    fn nuxt_success_drops_phases_but_keeps_both_build_summaries() {
        let out = compress(NUXT_SUCCESS);
        assert!(out.contains("frontend build progress line(s) omitted"));
        assert!(!out.contains("Nuxt 3.11.2 with Nitro 2.9.6"));
        assert!(!out.contains("ℹ Building client"));
        assert!(!out.contains("ℹ Vite client warming up"));
        assert!(!out.contains("ℹ Compiled server"));
        assert!(out.contains("✔ Client built in 3214 ms"));
        assert!(out.contains("✔ Server built in 1842 ms"));
        assert!(out.contains("✨ Build complete!"));
        assert!(out.len() < NUXT_SUCCESS.len());
    }

    #[test]
    fn parcel_failure_keeps_module_errors_and_the_code_frame() {
        let out = compress(PARCEL_FAILURE);
        assert!(out.contains("frontend build progress line(s) omitted"));
        assert!(!out.contains("Building..."));
        assert!(!out.contains("Bundling..."));
        assert!(!out.contains("Optimizing..."));
        assert!(out.contains("@parcel/core: Failed to resolve 'missing-package'"));
        assert!(out.contains("@parcel/resolver-default: Cannot load module"));
        assert!(out.contains("/home/dev/app/src/index.tsx:12:18"));
        assert!(out.contains("> 12 | import { missing } from 'missing-package';"));
        assert!(out.contains("|                  ^^^^^^^^^^^^^^^^"));
        assert!(out.contains("Error: Cannot resolve dependency 'missing-package'"));
        assert!(out.contains("at Object.resolve (/home/dev/app/src/resolver.ts:42:9)"));
        assert!(out.len() < PARCEL_FAILURE.len());
    }

    #[test]
    fn the_lossy_step_can_be_disabled() {
        let options = Options {
            drop_frontend_progress: false,
            collapse_repeats: false,
            ..Options::default()
        };
        for fixture in [
            WEBPACK,
            VITE_SUCCESS,
            VITE_FAILURE,
            NEXT_FAILURE,
            ROLLUP_FAILURE,
            ASTRO_FAILURE,
            NUXT_SUCCESS,
            PARCEL_FAILURE,
        ] {
            let out = compress_with_options(fixture, &options);
            assert_eq!(
                out, fixture,
                "fixture changed byte for byte with the step off"
            );
        }
        let out = compress_with_options(WEBPACK, &options);
        assert!(out.contains("modules by path ./node_modules/"));
        assert!(out.contains("Version: webpack 5.91.0"));
        let out = compress_with_options(VITE_SUCCESS, &options);
        assert!(out.contains("vite v5.4.8 building for production..."));
    }

    #[test]
    fn never_grows_and_keeps_diagnostics() {
        for input in [
            WEBPACK,
            VITE_SUCCESS,
            VITE_FAILURE,
            NEXT_FAILURE,
            ROLLUP_FAILURE,
            ASTRO_FAILURE,
            NUXT_SUCCESS,
            PARCEL_FAILURE,
        ] {
            let out = compress(input);
            assert!(out.len() < input.len(), "fixture did not shrink");
            assert!(tokens::estimate_with(&out, 4) < tokens::estimate_with(input, 4));
        }
    }
}
