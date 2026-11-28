//! Compressor for stack traces.
//!
//! The error message, panic message, exception type and every location in the
//! user's own code must survive. What we drop is standard-library /
//! framework noise, and we always leave a marker with the number of removed
//! frames. Library frames are only dropped when at least one frame from the
//! user's application remains, so a trace made entirely of library frames is
//! never emptied.
//!
//! Supported layouts:
//! * Rust panic backtraces (`stack backtrace:` followed by `N: symbol` frames).
//! * Python tracebacks (`Traceback (most recent call last):`).
//! * Go panics, `fatal error:` dumps and goroutine stacks (`goroutine N [..]:`
//!   followed by a function line and a tab-indented `file.go:line` line).
//! * JVM (Java/Kotlin/Scala) exceptions (`Exception in thread`, `Caused by:`
//!   and `at package.Class.method(File.java:line)` frames).
//! * Node.js errors (`Error:`/`TypeError:` headers with `at fn (path:line:col)`
//!   frames).
//! * .NET exceptions (`Unhandled exception.`/`System.*Exception:` headers with
//!   `at Type.Method(...) in file.cs:line N` frames).

use super::util;
use super::Options;

/// Whether `text` looks like a stack trace we know how to compress.
pub fn looks_like(text: &str) -> bool {
    text.contains("stack backtrace:")
        || text.contains("Traceback (most recent call last)")
        || text.contains("panicked at ")
        || looks_like_go(text)
        || looks_like_jvm(text)
        || looks_like_node(text)
        || looks_like_dotnet(text)
}

#[cfg(test)]
fn compress(text: &str) -> String {
    compress_with_options(text, &Options::default())
}

/// Compress a stack trace using the selected lossy filters.
pub fn compress_with_options(text: &str, options: &Options) -> String {
    let normalized = util::normalize_carriage_returns(text);
    let s = normalized.as_ref();
    if s.contains("Traceback (most recent call last)") {
        compress_python(s, options)
    } else if s.contains("stack backtrace:") || s.contains("panicked at ") || has_rust_frame(s) {
        compress_rust(s, options)
    } else if looks_like_go(s) {
        compress_library_frames(s, options, go_frame_at)
    } else if looks_like_jvm(s) {
        compress_library_frames(s, options, jvm_frame_at)
    } else if looks_like_dotnet(s) {
        compress_library_frames(s, options, dotnet_frame_at)
    } else if looks_like_node(s) {
        compress_library_frames(s, options, node_frame_at)
    } else {
        s.to_string()
    }
}

fn has_rust_frame(text: &str) -> bool {
    text.lines().any(is_rust_frame_header)
}

fn compress_rust(text: &str, options: &Options) -> String {
    let lines = util::lines(text);
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut omitted = 0usize;
    let mut i = 0usize;

    while i < lines.len() {
        if !is_rust_frame_header(&lines[i]) {
            flush(&mut out, &mut omitted, "std frame(s)");
            out.push(lines[i].clone());
            i += 1;
            continue;
        }

        let start = i;
        i += 1;
        while i < lines.len() && !is_rust_frame_header(&lines[i]) && is_rust_frame_body(&lines[i]) {
            i += 1;
        }
        let mut end = i;
        while end > start + 1 && lines[end - 1].trim().is_empty() {
            end -= 1;
        }

        if options.drop_std_frames && is_stdlib_rust_frame(&lines[start..end]) {
            omitted += 1;
        } else {
            flush(&mut out, &mut omitted, "std frame(s)");
            out.extend(lines[start..end].iter().cloned());
        }
        i = end;
    }

    flush(&mut out, &mut omitted, "std frame(s)");
    util::collapse_blank_lines(out).join("\n")
}

fn compress_python(text: &str, options: &Options) -> String {
    let lines = util::lines(text);
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut omitted = 0usize;
    let mut i = 0usize;

    while i < lines.len() {
        if !is_python_frame_header(&lines[i]) {
            flush(&mut out, &mut omitted, "stdlib frame(s)");
            out.push(lines[i].clone());
            i += 1;
            continue;
        }

        let start = i;
        i += 1;
        while i < lines.len()
            && !is_python_frame_header(&lines[i])
            && is_python_frame_body(&lines[i])
        {
            i += 1;
        }
        let mut end = i;
        while end > start + 1 && lines[end - 1].trim().is_empty() {
            end -= 1;
        }

        let later_frame = lines[end..].iter().any(|l| is_python_frame_header(l));
        let stdlib = python_frame_path(&lines[start])
            .map(is_stdlib_path)
            .unwrap_or(false);

        // Drop library internals, but always keep the innermost frame because
        // that is where the exception actually happened.
        if options.drop_std_frames && stdlib && later_frame {
            omitted += 1;
        } else {
            flush(&mut out, &mut omitted, "stdlib frame(s)");
            out.extend(lines[start..end].iter().cloned());
        }
        i = end;
    }

    flush(&mut out, &mut omitted, "stdlib frame(s)");
    util::collapse_blank_lines(out).join("\n")
}

fn flush(out: &mut Vec<String>, omitted: &mut usize, what: &str) {
    if *omitted > 0 {
        out.push(util::omitted(*omitted, what));
        *omitted = 0;
    }
}

/// A recognised frame and whether it comes from a library rather than the
/// user's application.
#[derive(Clone, Copy, Debug)]
struct Frame {
    start: usize,
    end: usize,
    library: bool,
}

/// A frame detector returns the end offset of the frame at `start` and whether
/// the frame belongs to a library.
type FrameDetector = fn(&[String], usize) -> Option<(usize, bool)>;

/// Compress a trace whose frames are recognised one at a time.
///
/// Library frames are removed only when the trace also contains at least one
/// application frame. A trace made entirely of library frames is left intact,
/// because dropping every frame would remove the only location information the
/// reader has. Non-frame lines (error messages, `Caused by:` headers,
/// `... N more` markers, log prefixes) are always kept.
fn compress_library_frames(text: &str, options: &Options, detect: FrameDetector) -> String {
    let lines = util::lines(text);
    let mut frames: Vec<Frame> = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        match detect(&lines, i) {
            Some((end, library)) => {
                frames.push(Frame {
                    start: i,
                    end,
                    library,
                });
                i = end;
            }
            None => i += 1,
        }
    }

    let has_application_frame = frames.iter().any(|frame| !frame.library);
    let drop_library = options.drop_std_frames && has_application_frame;

    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut omitted = 0usize;
    let mut next_frame = 0usize;
    let mut i = 0usize;
    while i < lines.len() {
        let frame = frames
            .get(next_frame)
            .copied()
            .filter(|frame| frame.start == i);
        match frame {
            Some(frame) => {
                if drop_library && frame.library {
                    omitted += 1;
                } else {
                    flush(&mut out, &mut omitted, "stdlib frame(s)");
                    out.extend(lines[frame.start..frame.end].iter().cloned());
                }
                i = frame.end;
                next_frame += 1;
            }
            None => {
                flush(&mut out, &mut omitted, "stdlib frame(s)");
                out.push(lines[i].clone());
                i += 1;
            }
        }
    }

    flush(&mut out, &mut omitted, "stdlib frame(s)");
    util::collapse_blank_lines(out).join("\n")
}

fn go_frame_at(lines: &[String], i: usize) -> Option<(usize, bool)> {
    let header = lines.get(i)?;
    let body = lines.get(i + 1)?;
    if !is_go_frame_header(header) || !is_go_frame_body(body) {
        return None;
    }
    Some((i + 2, is_go_library_frame(header, body)))
}

fn jvm_frame_at(lines: &[String], i: usize) -> Option<(usize, bool)> {
    let line = lines.get(i)?;
    if !is_jvm_frame(line) {
        return None;
    }
    Some((i + 1, is_jvm_library_frame(line)))
}

fn node_frame_at(lines: &[String], i: usize) -> Option<(usize, bool)> {
    let line = lines.get(i)?;
    let location = node_location(line)?;
    Some((i + 1, is_node_library_location(location)))
}

fn dotnet_frame_at(lines: &[String], i: usize) -> Option<(usize, bool)> {
    let line = lines.get(i)?;
    if !is_dotnet_frame(line) {
        return None;
    }
    Some((i + 1, is_dotnet_library_frame(line)))
}

/// Go panic, fatal-error and goroutine dumps. A panic marker alone is not
/// enough: detection also requires a real frame pair, so a log line that merely
/// contains `panic:` is not reclassified.
fn looks_like_go(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    let marker = lines.iter().any(|line| {
        let t = line.trim_start();
        t.starts_with("panic: ")
            || t.starts_with("fatal error: ")
            || (t.starts_with("goroutine ") && t.ends_with(':'))
    });
    marker
        && lines
            .windows(2)
            .any(|pair| is_go_frame_header(pair[0]) && is_go_frame_body(pair[1]))
}

/// Go frame header: an unindented symbol ending in `)` (for example
/// `main.(*Server).Start(0xc0000140f0)`) or a `created by ...` line. The frame
/// body is checked separately, so ordinary prose ending in `)` is not a frame.
fn is_go_frame_header(line: &str) -> bool {
    if line.starts_with(' ') || line.starts_with('\t') {
        return false;
    }
    let t = line.trim_end();
    if t.is_empty() {
        return false;
    }
    if t.starts_with("created by ") {
        return true;
    }
    if !t.ends_with(')') {
        return false;
    }
    match t.find('(') {
        Some(open) => open > 0 && !t[..open].chars().any(char::is_whitespace),
        None => false,
    }
}

/// Go frame body: a tab-indented `path/file.go:line` or `path/file.s:line`
/// location, optionally followed by ` +0x...`.
fn is_go_frame_body(line: &str) -> bool {
    if !(line.starts_with('\t') || line.starts_with("    ")) {
        return false;
    }
    match go_frame_path(line) {
        Some(path) => path.ends_with(".go") || path.ends_with(".s") || path == "<autogenerated>",
        None => false,
    }
}

fn go_frame_path(line: &str) -> Option<&str> {
    let t = line.trim();
    if t.is_empty() {
        return None;
    }
    let location = match t.split_once(" +0x") {
        Some((location, _)) => location,
        None => t,
    };
    let (path, number) = location.rsplit_once(':')?;
    if path.is_empty() || number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(path)
}

fn is_go_library_frame(header: &str, body: &str) -> bool {
    let symbol = header
        .split_once('(')
        .map_or(header.trim(), |(symbol, _)| symbol.trim());
    if symbol.starts_with("runtime.")
        || symbol.starts_with("runtime/")
        || symbol.starts_with("internal/")
        || symbol.starts_with("reflect.")
        || symbol.starts_with("sync.")
        || symbol.starts_with("syscall.")
    {
        return true;
    }

    let Some(path) = go_frame_path(body) else {
        return false;
    };
    if path == "<autogenerated>" {
        return true;
    }
    let p = path.replace('\\', "/").to_ascii_lowercase();
    const GOROOT_MARKERS: &[&str] = &[
        "/usr/local/go/src/",
        "/usr/lib/go/src/",
        "/usr/lib/go-",
        "/opt/go/src/",
        "/snap/go/",
        "/usr/local/cellar/go/",
        "/usr/local/opt/go/",
        "program files/go/src/",
        "/go/pkg/mod/",
    ];
    GOROOT_MARKERS.iter().any(|marker| p.contains(marker))
}

/// JVM traces have `Exception in thread "main" ...`, `Caused by: ...`,
/// `Suppressed: ...` or a bare `package.Exception: message` header plus at least
/// one `at package.Class.method(File.java:line)` frame.
fn looks_like_jvm(text: &str) -> bool {
    let mut header = false;
    let mut frame = false;
    for line in text.lines() {
        if is_jvm_exception_header(line) {
            header = true;
        }
        if is_jvm_frame(line) {
            frame = true;
        }
    }
    header && frame
}

fn is_jvm_exception_header(line: &str) -> bool {
    let t = line.trim_start();
    if t.starts_with("Exception in thread \"")
        || t.starts_with("Caused by: ")
        || t.starts_with("Suppressed: ")
    {
        return true;
    }
    let class = t.split(':').next().unwrap_or(t).trim();
    let last = class.rsplit('.').next().unwrap_or(class);
    class.contains('.')
        && (last.ends_with("Exception") || last.ends_with("Error") || last.ends_with("Throwable"))
}

fn is_jvm_frame(line: &str) -> bool {
    let t = line.trim_start();
    let Some(rest) = t.strip_prefix("at ") else {
        return false;
    };
    let rest = rest.trim_end();
    if !rest.ends_with(')') {
        return false;
    }
    let Some(open) = rest.rfind('(') else {
        return false;
    };
    if open == 0 {
        return false;
    }
    is_jvm_location(&rest[open + 1..rest.len() - 1])
}

fn is_jvm_location(location: &str) -> bool {
    if matches!(
        location,
        "Native Method" | "Unknown Source" | "Compiled Code"
    ) {
        return true;
    }
    let Some((file, line)) = location.rsplit_once(':') else {
        return false;
    };
    !line.is_empty()
        && line.bytes().all(|b| b.is_ascii_digit())
        && [".java", ".kt", ".scala", ".groovy"]
            .iter()
            .any(|extension| file.ends_with(extension))
}

fn is_jvm_library_frame(line: &str) -> bool {
    let t = line.trim_start();
    let Some(rest) = t.strip_prefix("at ") else {
        return false;
    };
    let class = rest
        .rsplit_once('(')
        .map_or(rest, |(class, _)| class)
        .trim();
    // JDK frames may carry a module prefix such as `java.base/`.
    let class = class.rsplit('/').next().unwrap_or(class);
    const LIBRARY_PREFIXES: &[&str] = &[
        "java.",
        "javax.",
        "jdk.",
        "sun.",
        "com.sun.",
        "kotlin.",
        "kotlinx.",
        "scala.",
        "groovy.",
        "org.springframework.",
        "org.apache.",
        "com.fasterxml.",
        "io.netty.",
        "org.junit.",
        "org.mockito.",
        "reactor.",
    ];
    LIBRARY_PREFIXES
        .iter()
        .any(|prefix| class.starts_with(prefix))
}

/// Node.js traces have an error header and at least one `at ...` frame whose
/// location is `path:line:column` or a `node:` built-in.
fn looks_like_node(text: &str) -> bool {
    let mut header = false;
    let mut frame = false;
    for line in text.lines() {
        if is_node_error_header(line) {
            header = true;
        }
        if node_location(line).is_some() {
            frame = true;
        }
    }
    header && frame
}

fn is_node_error_header(line: &str) -> bool {
    let t = line.trim_start();
    if t.starts_with("UnhandledPromiseRejection") {
        return true;
    }
    const NAMES: &[&str] = &[
        "Error",
        "TypeError",
        "RangeError",
        "ReferenceError",
        "SyntaxError",
        "EvalError",
        "URIError",
        "AggregateError",
        "AssertionError",
    ];
    NAMES.iter().any(|name| {
        t.strip_prefix(name)
            .map(|rest| rest.starts_with(':') || rest.starts_with(" ["))
            .unwrap_or(false)
    })
}

fn node_location(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let rest = t.strip_prefix("at ")?.trim_end();
    if rest.is_empty() {
        return None;
    }
    let location = if rest.ends_with(')') {
        let open = rest.rfind(" (")?;
        &rest[open + 2..rest.len() - 1]
    } else {
        rest
    };
    is_node_location(location).then_some(location)
}

fn is_node_location(location: &str) -> bool {
    if location.starts_with("node:") || location.starts_with("internal/") {
        return true;
    }
    let mut parts = location.rsplitn(3, ':');
    let (Some(column), Some(line), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !path.is_empty()
        && !line.is_empty()
        && line.bytes().all(|b| b.is_ascii_digit())
        && !column.is_empty()
        && column.bytes().all(|b| b.is_ascii_digit())
}

fn is_node_library_location(location: &str) -> bool {
    if location.starts_with("node:") || location.starts_with("internal/") {
        return true;
    }
    let p = location.replace('\\', "/").to_ascii_lowercase();
    p.contains("/node_modules/")
}

/// .NET traces have an `Unhandled exception.` or `System.*Exception:` header
/// and at least one `at Type.Method(...)` frame.
fn looks_like_dotnet(text: &str) -> bool {
    let mut header = false;
    let mut frame = false;
    for line in text.lines() {
        if is_dotnet_exception_header(line) {
            header = true;
        }
        if is_dotnet_frame(line) {
            frame = true;
        }
    }
    header && frame
}

fn is_dotnet_exception_header(line: &str) -> bool {
    let t = line.trim_start();
    if t.starts_with("Unhandled exception.") {
        return true;
    }
    let class = t.split(':').next().unwrap_or(t).trim();
    let last = class.rsplit('.').next().unwrap_or(class);
    class.contains('.') && last.ends_with("Exception")
}

fn is_dotnet_frame(line: &str) -> bool {
    let t = line.trim_start();
    let Some(rest) = t.strip_prefix("at ") else {
        return false;
    };
    let rest = rest.trim_end();
    if !rest.contains('(') || !rest.contains(')') {
        return false;
    }
    rest.ends_with(')') || rest.contains(" in ")
}

fn is_dotnet_library_frame(line: &str) -> bool {
    let t = line.trim_start();
    let Some(rest) = t.strip_prefix("at ") else {
        return false;
    };
    let class = rest.split_once('(').map_or(rest, |(class, _)| class).trim();
    const LIBRARY_PREFIXES: &[&str] = &[
        "System.",
        "Microsoft.",
        "MS.",
        "mscorlib",
        "netstandard",
        "Newtonsoft.",
    ];
    LIBRARY_PREFIXES
        .iter()
        .any(|prefix| class.starts_with(prefix))
}

/// Rust frame header: indented `N: symbol` (for example `   2: demo::main`).
fn is_rust_frame_header(line: &str) -> bool {
    let t = line.trim_start();
    let Some(colon) = t.find(':') else {
        return false;
    };
    if colon == 0 || !t[..colon].bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let rest = &t[colon + 1..];
    rest.is_empty() || rest.starts_with(' ')
}

/// Rust frame body: the indented `at path:line:col` line.
fn is_rust_frame_body(line: &str) -> bool {
    let indented = line.starts_with(' ') || line.starts_with('\t');
    let t = line.trim_start();
    indented && (t.is_empty() || t.starts_with("at "))
}

fn is_stdlib_rust_frame(frame: &[String]) -> bool {
    let header = frame
        .first()
        .map(|line| line.trim_start())
        .unwrap_or_default();
    let symbol = header
        .split_once(':')
        .map_or(header, |(_, rest)| rest.trim());
    let runtime_symbol = symbol.starts_with("rust_begin_unwind")
        || symbol.starts_with("__rust_begin_short_backtrace")
        || symbol.starts_with("__libc_start_main")
        || symbol.starts_with("core::panicking::")
        || symbol.starts_with("std::panicking::")
        || symbol.starts_with("std::rt::lang_start");

    runtime_symbol
        || frame.iter().any(|line| {
            line.contains("/rustc/")
                || line.contains("\\rustc\\")
                || line.contains("library/std/src/")
                || line.contains("library/core/src/")
                || line.contains("library/alloc/src/")
                || line.contains("library\\std\\src\\")
                || line.contains("library\\core\\src\\")
                || line.contains("library\\alloc\\src\\")
        })
}

/// Python frame header: `  File "path", line N, in name`.
fn is_python_frame_header(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("File \"") && t.contains("\", line ")
}

fn is_python_frame_body(line: &str) -> bool {
    line.starts_with(' ') || line.starts_with('\t')
}

fn python_frame_path(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let rest = t.strip_prefix("File \"")?;
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn is_stdlib_path(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.contains("/site-packages/")
        || p.contains("/dist-packages/")
        || p.contains("\\site-packages\\")
        || p.contains("\\dist-packages\\")
        || p.contains("<frozen")
        || has_versioned_python_path(&p, "/lib/python", '/')
        || has_versioned_python_path(&p, "\\lib\\python", '\\')
}

/// Match `lib/pythonX.Y/` without treating an application directory such as
/// `lib/python/helpers.py` as the Python standard library.
fn has_versioned_python_path(path: &str, marker: &str, separator: char) -> bool {
    path.match_indices(marker).any(|(index, _)| {
        let tail = &path[index + marker.len()..];
        let Some((version, _)) = tail.split_once(separator) else {
            return false;
        };
        let Some((major, minor)) = version.split_once('.') else {
            return false;
        };
        !major.is_empty()
            && !minor.is_empty()
            && major.bytes().all(|byte| byte.is_ascii_digit())
            && minor.bytes().all(|byte| byte.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_known_trace_formats() {
        assert!(looks_like("stack backtrace:\n   0: foo\n"));
        assert!(looks_like("Traceback (most recent call last):\n"));
        assert!(looks_like("thread 'main' panicked at src/main.rs:1:1:\n"));
        assert!(looks_like(include_str!(
            "../../tests/fixtures/go_panic_output.txt"
        )));
        assert!(looks_like(include_str!(
            "../../tests/fixtures/java_exception.txt"
        )));
        assert!(looks_like(include_str!(
            "../../tests/fixtures/nodejs_stacktrace.txt"
        )));
        assert!(looks_like(include_str!(
            "../../tests/fixtures/dotnet_exception.txt"
        )));
        assert!(!looks_like("INFO listening on 127.0.0.1:8080"));
        assert!(!looks_like(
            "panic: not a stack trace, just a log line\nnext line\n"
        ));
    }

    #[test]
    fn go_panic_keeps_message_and_user_frames() {
        let input = include_str!("../../tests/fixtures/go_panic_output.txt");
        let out = compress(input);

        assert!(
            out.contains("panic: runtime error: invalid memory address or nil pointer dereference")
        );
        assert!(out.contains("[signal SIGSEGV: segmentation violation code=0x1"));
        assert!(out.contains("goroutine 1 [running]:"));
        assert!(out.contains("main.(*Server).handleRequest"));
        assert!(out.contains("/home/dev/app/internal/server/handler.go:87"));
        assert!(out.contains("/home/dev/app/internal/server/server.go:64"));
        assert!(out.contains("/home/dev/app/internal/worker/pool.go:41"));
        assert!(out.contains("/home/dev/app/main.go:18"));
        assert!(out.contains("exit status 2"));
        assert!(out.contains("stdlib frame(s) omitted"));
        assert!(!out.contains("/usr/local/go/src/"));
        assert!(!out.contains("runtime.gopark"));
        assert!(out.len() < input.len(), "output must be smaller");
    }

    #[test]
    fn jvm_exception_keeps_causes_and_user_frames() {
        let input = include_str!("../../tests/fixtures/java_exception.txt");
        let out = compress(input);

        assert!(out.contains(
            "Exception in thread \"main\" java.lang.NullPointerException: Cannot invoke"
        ));
        assert!(out.contains("com.example.service.UserService.render(UserService.java:42)"));
        assert!(out.contains("com.example.http.RequestHandler.route(RequestHandler.java:15)"));
        assert!(out.contains("Caused by: java.lang.IllegalStateException: cache entry was evicted"));
        assert!(out.contains("com.example.cache.CacheLookup.get(CacheLookup.java:88)"));
        assert!(out.contains("... 12 more"));
        assert!(out.contains("stdlib frame(s) omitted"));
        assert!(!out.contains("java.base/java.lang.reflect.Method"));
        assert!(!out.contains("org.springframework"));
        assert!(out.len() < input.len(), "output must be smaller");
    }

    #[test]
    fn node_stacktrace_keeps_error_and_user_frames() {
        let input = include_str!("../../tests/fixtures/nodejs_stacktrace.txt");
        let out = compress(input);

        assert!(out.contains("Error: connect ECONNREFUSED 127.0.0.1:5432"));
        assert!(out.contains("at connect (/home/dev/app/src/db.js:42:15)"));
        assert!(out.contains("at Object.<anonymous> (/home/dev/app/src/index.js:10:3)"));
        assert!(out.contains("stdlib frame(s) omitted"));
        assert!(!out.contains("node:internal/"));
        assert!(!out.contains("node:net:"));
        assert!(!out.contains("node_modules/pg-pool"));
        assert!(out.len() < input.len(), "output must be smaller");
    }

    #[test]
    fn dotnet_exception_keeps_inner_exception_and_user_frames() {
        let input = include_str!("../../tests/fixtures/dotnet_exception.txt");
        let out = compress(input);

        assert!(out.contains(
            "Unhandled exception. System.InvalidOperationException: Database unreachable after 3 retries"
        ));
        assert!(out.contains(
            "at App.Data.Repository.Connect(String host) in /home/dev/app/src/Repository.cs:line 42"
        ));
        assert!(out.contains("at App.Api.UserController.Get(Int32 id)"));
        assert!(out.contains("--- End of inner exception stack trace ---"));
        assert!(out.contains("System.Net.Sockets.SocketException (10061): Connection refused"));
        assert!(out.contains("in /home/dev/app/src/Repository.cs:line 40"));
        assert!(out.contains("stdlib frame(s) omitted"));
        assert!(!out.contains("System.Threading.Tasks.Task.Run"));
        assert!(!out.contains("Microsoft.Extensions.Hosting"));
        assert!(out.len() < input.len(), "output must be smaller");
    }

    #[test]
    fn new_trace_layouts_respect_the_std_frame_opt_out() {
        let options = Options {
            drop_std_frames: false,
            ..Options::default()
        };
        for input in [
            include_str!("../../tests/fixtures/go_panic_output.txt"),
            include_str!("../../tests/fixtures/java_exception.txt"),
            include_str!("../../tests/fixtures/nodejs_stacktrace.txt"),
            include_str!("../../tests/fixtures/dotnet_exception.txt"),
        ] {
            assert_eq!(compress_with_options(input, &options), input);
        }
    }

    #[test]
    fn a_library_only_trace_is_not_emptied() {
        let input = "\
Exception in thread \"main\" java.lang.IllegalStateException: broken
\tat java.base/java.lang.Thread.run(Thread.java:840)
\tat java.base/jdk.internal.misc.CarrierThread.run(CarrierThread.java:165)
";
        assert_eq!(compress(input), input);
    }

    #[test]
    fn rust_keeps_user_frames_and_removes_std_frames() {
        let input = "\
thread 'main' panicked at src/main.rs:10:5:
attempt to divide by zero
stack backtrace:
   0: rust_begin_unwind
             at /rustc/90c8f3a/library/std/src/panicking.rs:647:5
   1: core::panicking::panic_fmt
             at /rustc/90c8f3a/library/core/src/panicking.rs:72:14
   2: demo::main
             at ./src/main.rs:10:5
   3: demo::helper
             at ./src/util.rs:44:9
note: Some details are omitted
";
        let out = compress(input);
        assert!(out.contains("attempt to divide by zero"));
        assert!(out.contains("src/main.rs:10:5"));
        assert!(out.contains("src/util.rs:44:9"));
        assert!(!out.contains("/rustc/"));
        assert!(!out.contains("rust_begin_unwind"));
        assert!(out.contains("2 std frame(s) omitted"));
        assert!(out.contains("note: Some details are omitted"));
    }

    #[test]
    fn stdlib_frame_removal_can_be_disabled() {
        let rust = "\
thread 'main' panicked at src/main.rs:10:5:
attempt to divide by zero
stack backtrace:
   0: rust_begin_unwind
             at /rustc/90c8f3a/library/std/src/panicking.rs:647:5
   1: demo::main
             at ./src/main.rs:10:5
";
        let python = "\
Traceback (most recent call last):
  File \"/usr/lib/python3.11/runpy.py\", line 198, in _run_module_as_main
    return _run_code(code, main_globals)
  File \"/home/dev/app/main.py\", line 10, in <module>
    run()
ValueError: bad setting
";
        let options = Options {
            drop_std_frames: false,
            ..Options::default()
        };
        assert_eq!(compress_with_options(rust, &options), rust);
        assert_eq!(compress_with_options(python, &options), python);
    }

    #[test]
    fn python_keeps_user_frames_and_the_innermost_library_frame() {
        let input = "\
Traceback (most recent call last):
  File \"/home/dev/app/main.py\", line 10, in <module>
    run()
  File \"/usr/lib/python3.11/site-packages/requests/api.py\", line 59, in get
    return request(\"get\", url)
  File \"/usr/lib/python3.11/site-packages/requests/api.py\", line 73, in request
    resp = session.request(*args)
  File \"/home/dev/app/client.py\", line 42, in fetch
    resp.raise_for_status()
requests.exceptions.HTTPError: 404 Client Error: Not Found
";
        let out = compress(input);
        assert!(out.contains("main.py\", line 10"));
        assert!(out.contains("client.py\", line 42"));
        assert!(out.contains("HTTPError: 404 Client Error"));
        assert!(out.contains("2 stdlib frame(s) omitted"));
        assert!(!out.contains("requests/api.py\", line 59"));
        assert!(!out.contains("requests/api.py\", line 73"));
    }

    #[test]
    fn python_application_lib_directory_is_not_stdlib() {
        let input = "\
Traceback (most recent call last):
  File \"/usr/lib/python3.11/runpy.py\", line 198, in _run_module_as_main
    return _run_code(code, main_globals)
  File \"/home/dev/app/lib/python/helpers.py\", line 27, in load
    raise ValueError(\"bad application setting\")
ValueError: bad application setting
";
        let out = compress(input);
        assert!(out.contains("1 stdlib frame(s) omitted"));
        assert!(out.contains("/home/dev/app/lib/python/helpers.py\", line 27"));
        assert!(out.contains("ValueError: bad application setting"));
        assert!(!out.contains("/usr/lib/python3.11/runpy.py"));
    }

    #[test]
    fn python_stdlib_paths_require_a_known_layout() {
        assert!(!is_stdlib_path("/home/dev/app/lib/python/helpers.py"));
        assert!(!is_stdlib_path("/home/dev/app/lib/python3/helpers.py"));
        assert!(!is_stdlib_path("/home/dev/app/lib/python3.11"));
        assert!(is_stdlib_path("/usr/lib/python3.11/runpy.py"));
        assert!(is_stdlib_path("/usr/lib/python3.11/site-packages/pkg.py"));
        assert!(is_stdlib_path("/usr/lib/python3.11/dist-packages/pkg.py"));
        assert!(is_stdlib_path(
            "C:\\Users\\dev\\venv\\Lib\\site-packages\\pkg.py"
        ));
        assert!(is_stdlib_path("<frozen importlib._bootstrap>"));
    }

    #[test]
    fn unknown_text_is_returned_unchanged() {
        let input = "hello\nworld\n";
        assert_eq!(compress(input), input);
    }
}
