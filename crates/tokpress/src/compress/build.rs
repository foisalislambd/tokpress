//! Compressor for JVM build-tool logs (Gradle, Maven, sbt).
//!
//! Cold Gradle, Maven and sbt builds print a large amount of transient
//! progress: wrapper/daemon startup, dependency downloads, artifact transforms,
//! configuration-cache bookkeeping, per-task/per-goal execution and compiler
//! progress. On a real project that noise can dominate the tool result even
//! though it says nothing about whether the build worked.
//!
//! Only that transient progress is removed. Everything a failure report or a
//! follow-up action needs is kept:
//!
//! * every diagnostic: Kotlin `e:`/`w:` lines, Java compiler errors and their
//!   source excerpts, Maven `[ERROR]`/`[WARNING]` lines, sbt `[error]`/`[warn]`
//!   lines, stack traces and every `file:line` location inside them,
//! * Gradle `FAILURE:`, `* What went wrong:`, `Execution failed for task ...`,
//!   `* Try:`, `Could not resolve ...` and the failing `> Task ... FAILED` line,
//! * Maven `BUILD FAILURE`, `Failed to execute goal ...`, `Reactor Summary` and
//!   surefire `Tests run:` lines,
//! * sbt failed-test lines (`*** FAILED ***`), `Failed: Total ...` summaries and
//!   the final `Total time` line,
//! * successful summaries too: `BUILD SUCCESSFUL in ...`, `BUILD SUCCESS`,
//!   `[success] Total time: ...` and the actionable-task count.
//!
//! Removed lines are reported by one counted marker at the top, because Gradle
//! interleaves progress between retained diagnostics and a marker per run would
//! spend most of the saving. Detection needs a real tool marker plus at least
//! two removable progress lines, so an application log that merely mentions
//! Gradle or Maven stays with the generic log compressor.

use super::{log, stacktrace, util, Options};

#[cfg(test)]
fn compress(text: &str) -> String {
    compress_with_options(text, &Options::default())
}

/// Whether `text` looks like Gradle, Maven or sbt output.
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

/// Compress JVM build output using the selected lossy filters.
pub fn compress_with_options(text: &str, options: &Options) -> String {
    let normalized = util::normalize_carriage_returns(text);
    let mut out: Vec<String> = Vec::with_capacity(normalized.lines().count());
    let mut omitted = 0usize;

    for line in normalized.split('\n') {
        if is_noise(line, options.drop_passing_tests) {
            omitted += 1;
            continue;
        }
        // Blank lines around removed progress belong to the same run. Folding
        // them in keeps the output tight instead of preserving the gap left by
        // a block of task/download lines.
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
        out.insert(0, util::omitted(omitted, "build progress line(s)"));
    }
    let joined = out.join("\n");

    // A failed build can print a JVM/Node/Python traceback. Apply the same
    // stack-frame cleanup as the other log compressors; user frames, exception
    // headers and source locations are protected there.
    if stacktrace::looks_like(&joined) {
        stacktrace::compress_with_options(&joined, options)
    } else {
        joined
    }
}

/// A build-tool marker strong enough that two progress lines confirm the
/// format. These strings do not normally appear in application logs.
fn is_strong_marker(t: &str) -> bool {
    // Gradle wrapper, daemon and task output.
    t.starts_with("> Task :")
        || t.starts_with("> Configure project :")
        || t.starts_with("Welcome to Gradle ")
        || t.starts_with("Starting a Gradle Daemon")
        || t.starts_with("BUILD SUCCESSFUL in ")
        || t.starts_with("BUILD FAILED in ")
        || t.starts_with("FAILURE: Build failed with an exception.")
        || t.starts_with("Downloading https://services.gradle.org/distributions/")
        // Maven lifecycle output. `[INFO] ---` alone is deliberately not
        // enough: it is a common application-log shape.
        || t.starts_with("[INFO] Scanning for projects...")
        || t.starts_with("[INFO] BUILD SUCCESS")
        || t.starts_with("[INFO] BUILD FAILURE")
        || t.starts_with("[INFO] Reactor Summary")
        || t.starts_with("[ERROR] Failed to execute goal ")
        // sbt launcher and result lines.
        || t.starts_with("[info] welcome to sbt ")
        || t.starts_with("[info] Loading project definition from ")
        || t.starts_with("[success] Total time:")
        || t.starts_with("[error] Total time:")
}

/// Whether a line is transient build progress that can be replaced by the
/// counted marker. Diagnostics always win over the noise patterns.
fn is_noise(line: &str, drop_passing_tests: bool) -> bool {
    if util::must_keep(line) || must_keep_build_line(line) {
        return false;
    }
    let t = line.trim_start();
    if t.is_empty() {
        return false;
    }

    is_gradle_noise(t)
        || is_maven_noise(t, drop_passing_tests)
        || is_sbt_noise(t, drop_passing_tests)
        || log::is_progress_noise(line)
}

/// Build summaries and failure context that contain no generic error word but
/// must still survive verbatim.
fn must_keep_build_line(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("BUILD SUCCESSFUL in ")
        || t.starts_with("BUILD FAILED in ")
        || t.starts_with("FAILURE: Build failed with an exception.")
        || t.starts_with("* What went wrong:")
        || t.starts_with("* Try:")
        || t.starts_with("> Run with --stacktrace")
        || t.starts_with("> Run with --info")
        || t.starts_with("> Run with --scan")
        || t.starts_with("> Get more help at ")
        || t.starts_with("Could not resolve ")
        || t.starts_with("Could not download ")
        || t.starts_with("Could not find ")
        || t.starts_with("A problem occurred ")
        || t.starts_with("There were failing tests.")
        || t.starts_with("See the report at:")
        || t.starts_with("Deprecated Gradle features were used")
        || t.contains(" actionable tasks: ")
        // Kotlin compiler diagnostics use these short prefixes and do not
        // contain the words "error" or "warning".
        || t.starts_with("e: ")
        || t.starts_with("w: ")
        // Maven result and test summaries.
        || t.starts_with("[INFO] BUILD SUCCESS")
        || t.starts_with("[INFO] Reactor Summary")
        || t.starts_with("[INFO] Total time:")
        || t.starts_with("[INFO] Finished at:")
        || t.starts_with("[INFO] Tests run:")
        || t.starts_with("[INFO] No tests to run")
        || t.starts_with("[INFO] Building jar:")
        || t.starts_with("[INFO] Installing ")
        || t.starts_with("[INFO] Nothing to compile")
        // sbt result and test summaries.
        || t.starts_with("[success] Total time:")
        || t.starts_with("[info] Tests: succeeded")
        || t.starts_with("[info] Passed: Total")
        || t.starts_with("[info] All tests passed")
        || t.starts_with("[info] Total number of tests run:")
}

/// Gradle progress: wrapper/daemon startup, task execution, transforms,
/// dependency downloads and configuration-cache bookkeeping.
fn is_gradle_noise(t: &str) -> bool {
    t.starts_with("> Task :")
        || t.starts_with("> Configure project :")
        || t.starts_with("> Transform ")
        || t.starts_with("Downloading https://")
        || t.starts_with("Download https://")
        || t.starts_with("Starting a Gradle Daemon")
        || t.starts_with("Welcome to Gradle ")
        || t.starts_with("Daemon will be stopped at the end of the build")
        || t.starts_with("Reusing configuration cache.")
        || t.starts_with("Configuration cache entry stored.")
        || t.starts_with("Configuration cache entry reused.")
        || t.starts_with("Configuration cache entry discarded")
        || t.starts_with("Calculating task graph as ")
        || t.starts_with("Type-safe project accessors is an incubating feature.")
        || t.starts_with("Build cache key for task ")
        || t.starts_with("Stored cache entry for task ")
        || t.starts_with("Loaded cache entry for task ")
        || t.starts_with("Skipping task ")
        || t.starts_with("Watching the file system is ")
        || t.starts_with("Watched directory hierarchies: ")
        || t.starts_with("Invalidating configuration cache")
}

/// Maven progress: project scanning, artifact downloads, compiler/resource
/// copying progress and surefire's per-class start lines. Passing test-class
/// starts are tied to `drop_passing_tests`, like other test runners.
fn is_maven_noise(t: &str, drop_passing_tests: bool) -> bool {
    if drop_passing_tests && t.starts_with("[INFO] Running ") {
        return true;
    }
    t.starts_with("[INFO] Scanning for projects...")
        || t.starts_with("[INFO] Downloading from ")
        || t.starts_with("[INFO] Downloaded from ")
        || t.starts_with("[INFO] Progress (")
        || t.starts_with("[INFO] Compiling ") && t.contains(" source files to ")
        || t.starts_with("[INFO] Nothing to compile - all classes are up to date")
        || t.starts_with("[INFO] Changes detected - recompiling the module!")
        || t.starts_with("[INFO] Copying ") && t.contains(" resource")
        || t.starts_with("[INFO] Using '") && t.contains("encoding to copy filtered resources")
        || t.starts_with("[INFO] skip non existing resourceDirectory ")
        || t.starts_with("[INFO] Using auto detected provider ")
        || t.starts_with("[INFO] T E S T S")
}

/// sbt progress: launcher/loading output, dependency resolution, compilation
/// and passing ScalaTest rows. Passing test rows are tied to
/// `drop_passing_tests`, like other test runners.
fn is_sbt_noise(t: &str, drop_passing_tests: bool) -> bool {
    if drop_passing_tests && t.starts_with("[info] - ") {
        return true;
    }
    t.starts_with("[info] welcome to sbt ")
        || t.starts_with("[info] [launcher] ")
        || t.starts_with("[info] Loading settings for project ")
        || t.starts_with("[info] loading settings for project ")
        || t.starts_with("[info] Loading project definition from ")
        || t.starts_with("[info] loading settings from ")
        || t.starts_with("[info] set current project to ")
        || t.starts_with("[info] Set current project to ")
        || t.starts_with("[info] Defining ")
        || t.starts_with("[info] The new value will be ")
        || t.starts_with("[info] Reapplying settings")
        || t.starts_with("[info] Updating ")
        || t.starts_with("[info] Done updating.")
        || t.starts_with("[info] Fetching ")
        || t.starts_with("[info] Resolving ")
        || t.starts_with("[info] compiling ")
        || t.starts_with("[info] Compiling ") && t.contains(" Scala source")
        || t.starts_with("[info] done compiling")
        || t.starts_with("[info] Non-compiled module ")
        || t.starts_with("[info] Copying ")
        || t.starts_with("[info] copying ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRADLE_SUCCESS: &str = include_str!("../../tests/fixtures/gradle_build_output.txt");
    const GRADLE_FAILURE: &str = include_str!("../../tests/fixtures/gradle_build_failure.txt");
    const MAVEN_SUCCESS: &str = include_str!("../../tests/fixtures/maven_build_output.txt");
    const MAVEN_FAILURE: &str = include_str!("../../tests/fixtures/maven_build_failure.txt");
    const SBT: &str = include_str!("../../tests/fixtures/sbt_build_output.txt");

    #[test]
    fn detects_gradle_maven_and_sbt_output() {
        assert!(looks_like(GRADLE_SUCCESS));
        assert!(looks_like(GRADLE_FAILURE));
        assert!(looks_like(MAVEN_SUCCESS));
        assert!(looks_like(MAVEN_FAILURE));
        assert!(looks_like(SBT));
    }

    #[test]
    fn application_logs_that_mention_build_tools_are_not_reclassified() {
        let log = "\
INFO downloading updates from https://example.com/releases
INFO downloaded updates
INFO gradle build finished in the background
";
        assert!(!looks_like(log));

        // Maven-style `[INFO]` rows without a Maven lifecycle marker stay with
        // the generic log compressor.
        let app = "\
[INFO] Downloading from cache
[INFO] Downloaded from cache
[INFO] server started on port 3000
";
        assert!(!looks_like(app));
    }

    #[test]
    fn gradle_success_drops_progress_and_keeps_the_summary() {
        let out = compress(GRADLE_SUCCESS);
        assert!(out.contains("build progress line(s) omitted"));
        assert!(!out.contains("> Task :app:compileJava"));
        assert!(!out.contains("Starting a Gradle Daemon"));
        assert!(!out.contains("Downloading https://services.gradle.org"));
        assert!(!out.contains("Reusing configuration cache."));
        assert!(out.contains("BUILD SUCCESSFUL in 12s"));
        assert!(out.contains("7 actionable tasks: 7 executed"));
        assert!(out.contains("Deprecated Gradle features were used"));
        assert!(out.len() < GRADLE_SUCCESS.len());
    }

    #[test]
    fn gradle_failure_keeps_every_diagnostic_and_location() {
        let out = compress(GRADLE_FAILURE);
        assert!(out.contains("BUILD FAILED in 3s"));
        assert!(out.contains("FAILURE: Build failed with an exception."));
        assert!(out.contains("* What went wrong:"));
        assert!(out.contains("Execution failed for task ':app:compileKotlin'."));
        assert!(out.contains("* Try:"));
        assert!(out.contains("> Run with --stacktrace"));
        assert!(out.contains(
            "e: file:///home/dev/app/src/main/kotlin/com/example/App.kt:12:5 Unresolved reference: missing"
        ));
        assert!(out.contains("w: file:///home/dev/app/src/main/kotlin/com/example/App.kt:18:9 Parameter 'unused' is never used"));
        assert!(out.contains("> Task :app:compileKotlin FAILED"));
        assert!(!out.contains("> Task :app:compileJava"));
        assert!(!out.contains("Reusing configuration cache."));
        assert!(out.len() < GRADLE_FAILURE.len());
    }

    #[test]
    fn javac_diagnostics_and_unresolved_dependencies_survive() {
        let input = "\
> Task :app:compileJava
> Task :app:compileTestJava
/home/dev/app/src/main/java/com/example/App.java:12: error: cannot find symbol
        int total = missing + 1;
                    ^
  symbol:   variable missing
  location: class com.example.App
2 errors
Could not resolve all files for configuration ':app:compileClasspath'.
> Could not find com.example:missing-lib:1.0.
BUILD FAILED in 1s
";
        let out = compress(input);
        assert!(out.contains("error: cannot find symbol"));
        assert!(out.contains("App.java:12:"));
        assert!(out.contains("int total = missing + 1;"));
        assert!(out.contains("^"));
        assert!(out.contains("symbol:   variable missing"));
        assert!(out.contains("location: class com.example.App"));
        assert!(out.contains("2 errors"));
        assert!(
            out.contains("Could not resolve all files for configuration ':app:compileClasspath'.")
        );
        assert!(out.contains("Could not find com.example:missing-lib:1.0."));
        assert!(out.contains("BUILD FAILED in 1s"));
        assert!(!out.contains("> Task :app:compileJava"));
    }

    #[test]
    fn maven_success_drops_downloads_and_compile_progress() {
        let out = compress(MAVEN_SUCCESS);
        assert!(out.contains("build progress line(s) omitted"));
        assert!(!out.contains("[INFO] Downloading from central:"));
        assert!(!out.contains("[INFO] Downloaded from central:"));
        assert!(!out.contains("[INFO] Scanning for projects..."));
        assert!(!out.contains("[INFO] Compiling 42 source files"));
        assert!(!out.contains("[INFO] Running com.example.AppTest"));
        assert!(out.contains(
            "[INFO] --- maven-compiler-plugin:3.11.0:compile (default-compile) @ app ---"
        ));
        assert!(out.contains("[INFO] Tests run: 4, Failures: 0, Errors: 0, Skipped: 0"));
        assert!(out.contains("[INFO] BUILD SUCCESS"));
        assert!(out.contains("[INFO] Total time:"));
        assert!(out.len() < MAVEN_SUCCESS.len());
    }

    #[test]
    fn maven_reactor_summary_and_success_marker_are_kept() {
        let input = "\
[INFO] Scanning for projects...
[INFO] Downloading from central: https://repo.example/a.jar
[INFO] Downloaded from central: https://repo.example/a.jar (12 kB at 90 kB/s)
[INFO] Reactor Summary for parent 1.0.0:
[INFO] app ............................................... SUCCESS [  2.1 s]
[INFO] BUILD SUCCESS
[INFO] Total time:  3.004 s
";
        let out = compress(input);
        assert!(out.contains("[INFO] Reactor Summary for parent 1.0.0:"));
        assert!(out.contains("app ............................................... SUCCESS"));
        assert!(out.contains("[INFO] BUILD SUCCESS"));
        assert!(!out.contains("[INFO] Downloading from central:"));
    }

    #[test]
    fn maven_compile_failure_keeps_error_details_and_location() {
        let input = "\
[INFO] Scanning for projects...
[INFO] Downloading from central: https://repo.example/compiler.jar
[INFO] Downloaded from central: https://repo.example/compiler.jar (28 kB at 190 kB/s)
[INFO] BUILD FAILURE
[ERROR] Failed to execute goal org.apache.maven.plugins:maven-compiler-plugin:3.11.0:compile (default-compile) on project app: Compilation failure
[ERROR] /home/dev/app/src/main/java/com/example/App.java:[12,5] cannot find symbol
[ERROR]   symbol:   variable missing
[ERROR]   location: class com.example.App
[ERROR] -> [Help 1]
";
        let out = compress(input);
        assert!(out.contains("[INFO] BUILD FAILURE"));
        assert!(out.contains("[ERROR] Failed to execute goal"));
        assert!(out.contains(
            "[ERROR] /home/dev/app/src/main/java/com/example/App.java:[12,5] cannot find symbol"
        ));
        assert!(out.contains("[ERROR]   symbol:   variable missing"));
        assert!(out.contains("[ERROR]   location: class com.example.App"));
        assert!(!out.contains("[INFO] Downloading from central:"));
    }

    #[test]
    fn maven_failure_keeps_errors_and_test_details() {
        let out = compress(MAVEN_FAILURE);
        assert!(out.contains("[INFO] BUILD FAILURE"));
        assert!(out.contains("[ERROR] Failed to execute goal"));
        assert!(out.contains("[ERROR] Tests run: 4, Failures: 1, Errors: 0, Skipped: 0"));
        assert!(out.contains("org.opentest4j.AssertionFailedError: expected: <4> but was: <5>"));
        assert!(out.contains("at com.example.AppTest.addsNumbers(AppTest.java:15)"));
        assert!(!out.contains("[INFO] Downloading from central:"));
        assert!(out.len() < MAVEN_FAILURE.len());
    }

    #[test]
    fn sbt_output_drops_loading_and_passing_tests_but_keeps_failures() {
        let out = compress(SBT);
        assert!(out.contains("build progress line(s) omitted"));
        assert!(!out.contains("[info] welcome to sbt"));
        assert!(!out.contains("[info] loading settings for project"));
        assert!(!out.contains("[info] compiling 3 Scala sources"));
        assert!(!out.contains("[info] - adds numbers"));
        assert!(out.contains("[info] - handles missing values *** FAILED ***"));
        assert!(out.contains("java.lang.AssertionError: expected 4 but got 5 (AppSpec.scala:14)"));
        assert!(out.contains("at com.example.AppSpec.$anonfun$new$2(AppSpec.scala:14)"));
        assert!(out.contains("[error] Failed: Total 4, Failed 1, Errors 0, Passed 3"));
        assert!(out.contains("[error] Total time:"));
        assert!(out.len() < SBT.len());
    }

    #[test]
    fn passing_task_and_test_lines_can_be_kept() {
        let options = Options {
            drop_passing_tests: false,
            ..Options::default()
        };
        let out = compress_with_options(SBT, &options);
        assert!(out.contains("[info] - adds numbers"));
        assert!(out.contains("[info] - handles missing values *** FAILED ***"));

        // Gradle task lines are build progress, like cargo's `Compiling`
        // lines, so they stay removed regardless of the passing-test switch.
        let gradle = compress_with_options(GRADLE_SUCCESS, &options);
        assert!(!gradle.contains("> Task :app:compileJava"));
    }

    #[test]
    fn repeated_build_lines_can_be_kept() {
        let input = "\
> Task :app:compileJava
> Task :app:processResources
[INFO] Scanning for projects...
[INFO] Downloading from central: https://repo.example/a.jar
[INFO] Downloaded from central: https://repo.example/a.jar
[INFO] BUILD SUCCESS
";
        let kept = compress_with_options(
            input,
            &Options {
                collapse_repeats: false,
                ..Options::default()
            },
        );
        assert!(!kept.contains("> Task :app:compileJava"));
        assert!(kept.contains("[INFO] BUILD SUCCESS"));
    }

    #[test]
    fn a_task_line_that_mentions_an_error_is_kept() {
        let out = compress(
            "> Task :app:compileJava\n\
             > Task :app:errorProne\n\
             > Task :app:test\n\
             BUILD SUCCESSFUL in 1s\n",
        );
        assert!(!out.contains("> Task :app:compileJava"));
        assert!(out.contains("> Task :app:errorProne"));
        assert!(out.contains("BUILD SUCCESSFUL in 1s"));
    }

    #[test]
    fn a_failed_task_line_is_never_removed() {
        let out = compress(
            "> Task :app:compileJava\n\
             > Task :app:compileJava FAILED\n\
             BUILD FAILED in 1s\n",
        );
        assert!(out.contains("> Task :app:compileJava FAILED"));
        assert!(out.contains("BUILD FAILED in 1s"));
    }

    #[test]
    fn jvm_traceback_inside_a_failed_build_drops_stdlib_frames_only() {
        let out = compress(MAVEN_FAILURE);
        assert!(out.contains("at com.example.AppTest.addsNumbers(AppTest.java:15)"));
        assert!(!out.contains("org.junit.platform.engine.support.hierarchical.NodeTestTask"));
        assert!(out.contains("stdlib frame(s) omitted"));
    }
}
