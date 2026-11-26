//! Compressor for stack traces.
//!
//! The error message, panic message, exception type and every location in the
//! user's own code must survive. What we drop is standard-library /
//! site-packages noise, and we always leave a marker with the number of
//! removed frames.
//!
//! Supported layouts:
//! * Rust panic backtraces (`stack backtrace:` followed by `N: symbol` frames).
//! * Python tracebacks (`Traceback (most recent call last):`).

use super::util;
use super::Options;

/// Whether `text` looks like a stack trace we know how to compress.
pub fn looks_like(text: &str) -> bool {
    text.contains("stack backtrace:")
        || text.contains("Traceback (most recent call last)")
        || text.contains("panicked at ")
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
        assert!(!looks_like("INFO listening on 127.0.0.1:8080"));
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
