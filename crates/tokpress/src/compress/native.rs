//! Compressor for native C/C++ build logs (CMake, Ninja/Meson and MSVC).
//!
//! A cold native build spends most of its output on configure probes,
//! compiler-identification lines and one progress row per compiled object or
//! linked target. On a real project those rows dominate the tool result even
//! when the build failed after a few seconds.
//!
//! Only that transient progress is removed. Everything needed to understand or
//! fix the result is kept verbatim:
//!
//! * every compiler diagnostic (GCC/Clang `error:`/`warning:`/`note:` lines,
//!   MSVC `error Cxxxx`/`warning Cxxxx`), its source excerpt and caret,
//!   `file:line:column` and `file(line,column)` locations,
//! * linker errors such as `undefined reference to ...`, `collect2: error:`
//!   and the failing `make`/`ninja` rows,
//! * CMake configure results and dependency findings (`-- Configuring done`,
//!   `-- Generating done`, `-- Build files have been written to:`, `-- Found
//!   ...`, `-- Could NOT find ...`),
//! * MSVC result and summary rows (`Build FAILED.`, `Build succeeded.`,
//!   `========== Build: ... ==========`, `Time Elapsed ...`).
//!
//! Detection needs a real CMake/Meson/Ninja/MSVC marker plus at least two
//! removable progress lines, so an application log that merely mentions a
//! compiler or prints a `[ 10%]` row stays with the generic log compressor.
//! Removed lines are reported by one counted marker at the top, because these
//! tools interleave progress between retained diagnostics.

use super::{log, stacktrace, util, Options};

#[cfg(test)]
fn compress(text: &str) -> String {
    compress_with_options(text, &Options::default())
}

/// Whether `text` looks like CMake, Ninja/Meson or MSVC build output.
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

/// Compress native build output using the selected lossy filters.
pub fn compress_with_options(text: &str, options: &Options) -> String {
    let normalized = util::normalize_carriage_returns(text);
    let mut out: Vec<String> = Vec::with_capacity(normalized.lines().count());
    let mut omitted = 0usize;

    for line in normalized.split('\n') {
        if is_noise(line, options.drop_native_progress) {
            omitted += 1;
            continue;
        }
        // Blank lines around removed progress belong to the same run. Folding
        // them in keeps the output tight instead of preserving the gap left by
        // a block of configure or compile rows.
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
        out.insert(0, util::omitted(omitted, "native build progress line(s)"));
    }
    let joined = out.join("\n");

    // A configure script or a test run can print a Python/JVM/Node traceback
    // inside an otherwise normal native build. Reuse the stack-frame cleanup;
    // user frames, exception headers and source locations survive there.
    if stacktrace::looks_like(&joined) {
        stacktrace::compress_with_options(&joined, options)
    } else {
        joined
    }
}

/// A tool marker strong enough that two progress lines confirm the format.
/// These phrases are printed by the build tools themselves, not by apps.
fn is_strong_marker(t: &str) -> bool {
    // CMake configure/build output.
    t.starts_with("-- The C compiler identification is ")
        || t.starts_with("-- The CXX compiler identification is ")
        || t.starts_with("-- Configuring done")
        || t.starts_with("-- Generating done")
        || t.starts_with("-- Build files have been written to:")
        // Meson/Ninja output.
        || t == "The Meson build system"
        || t.starts_with("ninja: Entering directory")
        // MSVC output.
        || t.starts_with("Microsoft (R) Build Engine version ")
        || t.starts_with("------ Build started: Project:")
        || t.starts_with("========== Build: ")
        || t.starts_with("Build FAILED.")
        || t.starts_with("Build succeeded.")
}

/// Configure results and build summaries that contain no generic error word
/// but must still survive verbatim.
fn must_keep_native_line(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("-- Configuring done")
        || t.starts_with("-- Generating done")
        || t.starts_with("-- Build files have been written to:")
        || t.starts_with("-- Found ")
        || t.starts_with("-- Could NOT find ")
        || t.starts_with("-- Could not find ")
        || t.starts_with("-- Configuring incomplete")
        || t.starts_with("ninja: no work to do.")
        || t.starts_with("[100%] Built target ")
        || t.starts_with("Build targets in project:")
        || t.starts_with("========== Build: ")
        || t.starts_with("========== Build completed at ")
        || t.starts_with("Build FAILED.")
        || t.starts_with("Build succeeded.")
        || t.starts_with("Time Elapsed ")
        || t.starts_with("Done building project ")
}

/// Whether a line is transient native-build progress that can be replaced by
/// the counted marker. Diagnostics always win over the progress patterns.
fn is_noise(line: &str, drop_progress: bool) -> bool {
    if !drop_progress || util::must_keep(line) || must_keep_native_line(line) {
        return false;
    }
    let t = line.trim_start();
    if t.is_empty() {
        return false;
    }

    is_cmake_noise(t)
        || is_meson_noise(t)
        || is_ninja_step(t)
        || is_msvc_noise(t)
        || log::is_progress_noise(line)
}

/// CMake configure probes and per-object build rows. The final
/// `[100%] Built target ...` row is kept as the success summary.
fn is_cmake_noise(t: &str) -> bool {
    t.starts_with("-- The C compiler identification is ")
        || t.starts_with("-- The CXX compiler identification is ")
        || t.starts_with("-- Detecting C compiler ABI info")
        || t.starts_with("-- Detecting CXX compiler ABI info")
        || t.starts_with("-- Check for working C compiler:")
        || t.starts_with("-- Check for working CXX compiler:")
        || t.starts_with("-- Detecting C compile features")
        || t.starts_with("-- Detecting CXX compile features")
        || t.starts_with("-- Looking for ")
        || t.starts_with("-- Performing Test ")
        || t.starts_with("-- Check size of ")
        || t.starts_with("-- Check include file ")
        || t.starts_with("-- Check if the system is big endian")
        || is_cmake_percent_step(t)
}

/// `[ 10%] Building C object ...` and the other CMake build rows. Percent
/// values are padded, so only the digits and `%] ` shape are required.
fn is_cmake_percent_step(t: &str) -> bool {
    let Some(rest) = t.strip_prefix('[') else {
        return false;
    };
    let Some(close) = rest.find("%] ") else {
        return false;
    };
    let percent = &rest[..close];
    if percent.trim().is_empty() || !percent.trim().bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    let tail = &rest[close + 3..];
    // Keep the final success row; intermediate `Built target` rows are
    // progress for the overall build.
    if percent.trim() == "100" && tail.starts_with("Built target ") {
        return false;
    }
    tail.starts_with("Building ")
        || tail.starts_with("Linking ")
        || tail.starts_with("Built target ")
        || tail.starts_with("Generating ")
        || tail.starts_with("Copying ")
        || tail.starts_with("Running ")
        || tail.starts_with("Creating ")
        || tail.starts_with("Automatic MOC ")
        || tail.starts_with("Automatic RCC ")
        || tail.starts_with("Automatic UIC ")
        || tail.starts_with("Consolidate compiler generated dependencies of target ")
}

/// Meson's configure preamble. Dependency findings are kept as configuration
/// results, and the build-target count is kept as a summary.
fn is_meson_noise(t: &str) -> bool {
    t == "The Meson build system"
        || t.starts_with("Version: ")
        || t.starts_with("Source dir: ")
        || t.starts_with("Build dir: ")
        || t.starts_with("Build type: ")
        || t.starts_with("Project name: ")
        || t.starts_with("Project version: ")
        || t.starts_with("C compiler for the host machine:")
        || t.starts_with("C linker for the host machine:")
        || t.starts_with("C++ compiler for the host machine:")
        || t.starts_with("C++ linker for the host machine:")
        || t.starts_with("Host machine cpu family:")
        || t.starts_with("Host machine cpu:")
        || (t.starts_with("Program ") && t.contains(" found: "))
        || (t.starts_with("Run-time dependency ") && t.contains(" found: "))
        || t.starts_with("Found pkg-config:")
        || t.starts_with("Found ninja-")
        || t.starts_with("ninja: Entering directory")
        || t == "Subprojects"
        || t == "none"
        || is_project_version_header(t)
}

/// A Meson project banner such as `telemetry 0.3.1`.
fn is_project_version_header(t: &str) -> bool {
    let mut parts = t.split_whitespace();
    let Some(name) = parts.next() else {
        return false;
    };
    let Some(version) = parts.next() else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        && version.split('.').count() >= 2
        && version
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
}

/// Ninja's `[1/8] Compiling C object ...` rows.
fn is_ninja_step(t: &str) -> bool {
    let Some(rest) = t.strip_prefix('[') else {
        return false;
    };
    let Some(close) = rest.find("] ") else {
        return false;
    };
    let counter = &rest[..close];
    let Some((done, total)) = counter.split_once('/') else {
        return false;
    };
    if done.is_empty()
        || total.is_empty()
        || !done.bytes().all(|byte| byte.is_ascii_digit())
        || !total.bytes().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    let tail = &rest[close + 2..];
    tail.starts_with("Compiling ")
        || tail.starts_with("Linking ")
        || tail.starts_with("Generating ")
        || tail.starts_with("Building ")
        || tail.starts_with("Running ")
        || tail.starts_with("Copying ")
        || tail.starts_with("Creating ")
        || tail.starts_with("Regenerating ")
        || tail.starts_with("Custom command ")
}

/// MSVC/MSBuild banner, per-project start and compile-progress rows. The
/// `1>  main.cpp` source-name rows are progress; actual diagnostics contain
/// `error`/`warning` and are protected by `util::must_keep`.
fn is_msvc_noise(t: &str) -> bool {
    t.starts_with("Microsoft (R) Build Engine version ")
        || t.starts_with("Copyright (C) Microsoft Corporation")
        || t.starts_with("Build started ")
        || (t.starts_with("Project \"") && t.contains(" on node "))
        || t == "Checking if the project is up to date."
        || t.starts_with("------ Build started: Project:")
        || t.starts_with("1>Compiling...")
        || t.starts_with("1>  Generating Code...")
        || t.starts_with("1>  Link:")
        || is_msvc_source_progress(t)
}

/// A `1>  main.cpp`-style source-name row printed before compiling it.
fn is_msvc_source_progress(t: &str) -> bool {
    let Some((prefix, rest)) = t.split_once('>') else {
        return false;
    };
    if prefix.is_empty() || !prefix.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    let name = rest.trim();
    if name.is_empty() || name.contains(' ') {
        return false;
    }
    [".c", ".cc", ".cpp", ".cxx", ".h", ".hh", ".hpp", ".hxx"]
        .iter()
        .any(|extension| name.ends_with(extension))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMAKE_SUCCESS: &str = include_str!("../../tests/fixtures/cmake_build_output.txt");
    const CMAKE_FAILURE: &str = include_str!("../../tests/fixtures/cmake_build_failure.txt");
    const NINJA: &str = include_str!("../../tests/fixtures/ninja_build_output.txt");
    const MSVC_FAILURE: &str = include_str!("../../tests/fixtures/msvc_build_failure.txt");

    #[test]
    fn detects_cmake_ninja_and_msvc_output() {
        assert!(looks_like(CMAKE_SUCCESS));
        assert!(looks_like(CMAKE_FAILURE));
        assert!(looks_like(NINJA));
        assert!(looks_like(MSVC_FAILURE));
    }

    #[test]
    fn application_logs_that_mention_native_tools_are_not_reclassified() {
        let log = "\
INFO compiling with cmake in the background
INFO ninja finished
INFO server started on port 3000
";
        assert!(!looks_like(log));

        // A bare progress-looking row without a real tool marker stays with
        // the generic log compressor.
        let app = "\
[ 10%] Building cache
[ 20%] Building index
INFO server started
";
        assert!(!looks_like(app));
    }

    #[test]
    fn cmake_success_drops_probes_and_compile_rows_but_keeps_results() {
        let out = compress(CMAKE_SUCCESS);
        assert!(out.contains("native build progress line(s) omitted"));
        assert!(!out.contains("-- The C compiler identification is GNU"));
        assert!(!out.contains("-- Detecting C compiler ABI info"));
        assert!(!out.contains("[ 10%] Building C object"));
        assert!(!out.contains("[ 40%] Linking C executable app"));
        assert!(!out.contains("[ 50%] Built target app"));
        assert!(out.contains("-- Found ZLIB:"));
        assert!(out.contains("-- Configuring done (0.4s)"));
        assert!(out.contains("-- Generating done (0.1s)"));
        assert!(out.contains("-- Build files have been written to: /home/dev/app/build"));
        assert!(out.contains("[100%] Built target tests"));
        // A compiler warning and its source/caret excerpt survive.
        assert!(out.contains("warning: unused variable 'index' [-Wunused-variable]"));
        assert!(out.contains("/home/dev/app/src/parser.c:44:12:"));
        assert!(out.contains("   44 |     int index = 0;"));
        assert!(out.contains("      |         ^~~~~"));
        assert!(out.len() < CMAKE_SUCCESS.len());
    }

    #[test]
    fn cmake_failure_keeps_errors_notes_linker_errors_and_make_failures() {
        let out = compress(CMAKE_FAILURE);
        assert!(out.contains("native build progress line(s) omitted"));
        assert!(!out.contains("[ 20%] Building C object"));
        assert!(out.contains("error: 'config' undeclared (first use in this function)"));
        assert!(out.contains("/home/dev/app/src/main.c:12:9:"));
        assert!(out.contains("   12 |     if (config->port == 0) {"));
        assert!(out.contains("note: each undeclared identifier is reported only once"));
        assert!(out.contains("error: unknown type name 'config_t'"));
        assert!(out.contains("undefined reference to `config_load'"));
        assert!(out.contains("collect2: error: ld returned 1 exit status"));
        assert!(out.contains("make[2]: *** [CMakeFiles/app.dir/build.make:98: app] Error 1"));
        assert!(out.contains("make: *** [Makefile:91: all] Error 2"));
        assert!(out.len() < CMAKE_FAILURE.len());
    }

    #[test]
    fn meson_ninja_output_drops_preamble_and_steps_but_keeps_warnings() {
        let out = compress(NINJA);
        assert!(out.contains("native build progress line(s) omitted"));
        assert!(!out.contains("The Meson build system"));
        assert!(!out.contains("Source dir: /home/dev/app"));
        assert!(!out.contains("C compiler for the host machine:"));
        assert!(!out.contains("Found ninja-1.11.1"));
        assert!(!out.contains("ninja: Entering directory"));
        assert!(!out.contains("[1/8] Compiling C object"));
        assert!(!out.contains("[8/8] Linking target telemetry_tests"));
        assert!(out.contains("Build targets in project: 2"));
        assert!(out.contains("warning: variable 'len' set but not used"));
        assert!(out.contains("../src/codec.c:27:9:"));
        assert!(out.contains("   27 |     int len = 0;"));
        assert!(out.contains("      |         ^~~"));
        assert!(out.len() < NINJA.len());
    }

    #[test]
    fn msvc_failure_keeps_errors_and_summary_but_drops_build_progress() {
        let out = compress(MSVC_FAILURE);
        assert!(out.contains("native build progress line(s) omitted"));
        assert!(!out.contains("Microsoft (R) Build Engine version"));
        assert!(!out.contains("Build started 11/28/2026"));
        assert!(!out.contains("Checking if the project is up to date."));
        assert!(!out.contains("------ Build started: Project: app"));
        assert!(!out.contains("1>Compiling..."));
        assert!(!out.contains("1>  main.cpp"));
        assert!(!out.contains("1>  Generating Code..."));
        assert!(out.contains("error C2065: 'config': undeclared identifier"));
        assert!(out.contains("C:\\dev\\app\\src\\main.cpp(12,9):"));
        assert!(out.contains("error C2143: syntax error: missing ';' before '->'"));
        assert!(out.contains("Done building project \"app.vcxproj\" -- FAILED."));
        assert!(out.contains(
            "========== Build: 0 succeeded, 1 failed, 0 up-to-date, 0 skipped =========="
        ));
        assert!(out.contains("0 Warning(s)"));
        assert!(out.contains("3 Error(s)"));
        assert!(out.contains("Time Elapsed 00:00:02.52"));
        assert!(out.len() < MSVC_FAILURE.len());
    }

    #[test]
    fn progress_can_be_kept_byte_for_byte() {
        let options = Options {
            drop_native_progress: false,
            ..Options::default()
        };
        let out = compress_with_options(CMAKE_SUCCESS, &options);
        assert!(out.contains("-- The C compiler identification is GNU"));
        assert!(out.contains("[ 10%] Building C object"));
        assert!(!out.contains("native build progress line(s) omitted"));
        // The default pipeline shrinks the same input.
        assert!(compress(CMAKE_SUCCESS).len() < out.len());
    }

    #[test]
    fn diagnostic_source_lines_that_look_like_progress_survive() {
        let out = compress(
            "-- The C compiler identification is GNU 13.2.0\n\
             -- Check for working C compiler: /usr/bin/cc - skipped\n\
             [ 10%] Building C object app.dir/src/main.c.o\n\
             /home/dev/app/src/main.c:12:9: error: 'config' undeclared\n\
                12 |     if (config->port == 0) {\n\
                   |         ^~~~~~\n\
             [100%] Built target app\n",
        );
        assert!(out.contains("error: 'config' undeclared"));
        assert!(out.contains("12 |     if (config->port == 0) {"));
        assert!(out.contains("^~~~~~"));
        assert!(!out.contains("[ 10%] Building"));
    }

    #[test]
    fn a_native_build_with_a_traceback_gets_stack_frame_cleanup() {
        let out = compress(
            "-- The C compiler identification is GNU 13.2.0\n\
             -- Check for working C compiler: /usr/bin/cc - skipped\n\
             [ 10%] Building C object app.dir/src/main.c.o\n\
             Traceback (most recent call last):\n\
               File \"/usr/lib/python3.11/runpy.py\", line 198, in _run_module_as_main\n\
                 return _run_code(code, main_globals, None)\n\
               File \"/home/dev/app/tools/gen.py\", line 7, in <module>\n\
                 main()\n\
             OSError: missing build dir\n\
             CMake Error at CMakeLists.txt:4 (message):\n\
               configure failed\n",
        );
        assert!(out.contains("Traceback (most recent call last):"));
        assert!(out.contains("File \"/home/dev/app/tools/gen.py\", line 7, in <module>"));
        assert!(out.contains("OSError: missing build dir"));
        assert!(out.contains("CMake Error at CMakeLists.txt:4 (message):"));
        assert!(!out.contains("/usr/lib/python3.11/runpy.py"));
        assert!(out.contains("stdlib frame(s) omitted"));
    }
}
