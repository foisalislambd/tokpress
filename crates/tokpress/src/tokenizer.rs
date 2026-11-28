//! Optional exact token counting through a local tokenizer command.
//!
//! `tokpress` keeps its documented heuristic as the default: it is fast, has no
//! model data, and is good enough for before/after comparisons. Some users need
//! a model-exact count, though, and bundling every tokenizer vocabulary would
//! make the binary large and stale.
//!
//! This module is the opt-in bridge. The user names a local executable; tokpress
//! writes the UTF-8 text to its stdin, closes stdin, and reads one non-negative
//! integer from stdout. The command is executed directly (never through a
//! shell), receives no arguments, and its stderr is discarded so it cannot leak
//! the text or a secret into a terminal. A small timeout and output cap keep a
//! broken command from hanging the CLI or filling memory.
//!
//! The feature is deliberately limited to `tokpress count`. Running a
//! subprocess for every proxy request or every compressor safety check would be
//! slow and could make an otherwise safe request fail, so those paths stay on
//! the in-process heuristic.

use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(unix)]
extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
}

/// Default limit for a tokenizer command to finish.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// Largest stdout payload accepted from a tokenizer command.
pub const MAX_OUTPUT_BYTES: usize = 64 * 1024;

/// Count tokens in `text` by running `program`.
///
/// `program` is a path to an executable, not a shell command line. Use a small
/// wrapper script if the tokenizer needs arguments.
pub fn count(program: &str, text: &str) -> Result<usize, String> {
    count_with_timeout(program, text, DEFAULT_TIMEOUT)
}

fn count_with_timeout(program: &str, text: &str, timeout: Duration) -> Result<usize, String> {
    if program.trim().is_empty() {
        return Err("tokenizer command is empty".to_string());
    }
    if program.contains('\0') {
        return Err("tokenizer command contains a NUL byte".to_string());
    }

    let mut command = Command::new(program);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // Never forward the child's stderr: it may contain input text or
        // credentials that the user did not ask us to print.
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Put the command in its own process group so a timeout can stop
        // helper processes it started, not only the direct child.
        command.process_group(0);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot start tokenizer command `{program}`: {error}"))?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| format!("cannot open stdin for tokenizer command `{program}`"))?;
    let input = text.as_bytes().to_vec();
    let writer = std::thread::spawn(move || {
        // A command may exit before reading; a broken pipe is not an error.
        let _ = stdin.write_all(&input);
    });

    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("cannot open stdout for tokenizer command `{program}`"))?;
    let reader = std::thread::spawn(move || -> Result<Vec<u8>, String> {
        let mut output = Vec::new();
        stdout
            .by_ref()
            .take((MAX_OUTPUT_BYTES + 1) as u64)
            .read_to_end(&mut output)
            .map_err(|error| format!("cannot read tokenizer output: {error}"))?;
        if output.len() > MAX_OUTPUT_BYTES {
            return Err(format!(
                "tokenizer command wrote more than {MAX_OUTPUT_BYTES} bytes"
            ));
        }
        Ok(output)
    });

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if started.elapsed() >= timeout {
                    terminate(&mut child);
                    let _ = writer.join();
                    let _ = reader.join();
                    return Err(format!(
                        "tokenizer command `{program}` timed out after {} ms",
                        timeout.as_millis()
                    ));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => {
                terminate(&mut child);
                let _ = writer.join();
                let _ = reader.join();
                return Err(format!(
                    "cannot wait for tokenizer command `{program}`: {error}"
                ));
            }
        }
    };

    let _ = writer.join();
    let output = reader
        .join()
        .map_err(|_| format!("tokenizer command `{program}` reader thread panicked"))??;

    if !status.success() {
        return Err(format!(
            "tokenizer command `{program}` failed with {status}"
        ));
    }
    parse_count(&output).map_err(|error| format!("tokenizer command `{program}` {error}"))
}

fn terminate(child: &mut Child) {
    #[cfg(unix)]
    {
        // The command was started as its own process-group leader. A negative
        // pid targets that whole group, including a shell's `sleep` helper.
        let pid = child.id() as i32;
        // SAFETY: `kill` is a standard POSIX call; the pid is our own child.
        unsafe {
            kill(-pid, 9);
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn parse_count(output: &[u8]) -> Result<usize, String> {
    let text = std::str::from_utf8(output)
        .map_err(|_| "printed non-UTF-8 output".to_string())?
        .trim();
    if text.is_empty() {
        return Err("printed no token count".to_string());
    }
    if text.lines().count() != 1 {
        return Err("printed more than one line".to_string());
    }
    text.parse::<usize>()
        .map_err(|_| "did not print a non-negative integer".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    #[cfg(unix)]
    fn script(label: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;

        let dir =
            std::env::temp_dir().join(format!("tokpress-tokenizer-{}-{label}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("tokenizer.sh");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write script");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).expect("chmod script");
        path
    }

    #[test]
    fn parses_one_non_negative_integer() {
        assert_eq!(parse_count(b"0\n"), Ok(0));
        assert_eq!(parse_count(b" 42 \r\n"), Ok(42));
        assert!(parse_count(b"").unwrap_err().contains("no token count"));
        assert!(parse_count(b"nope").unwrap_err().contains("non-negative"));
        assert!(parse_count(b"-1").unwrap_err().contains("non-negative"));
        assert!(parse_count(b"1\n2").unwrap_err().contains("more than one"));
        assert!(parse_count(&[0xff]).unwrap_err().contains("non-UTF-8"));
    }

    #[cfg(unix)]
    #[test]
    fn runs_a_local_command_with_text_on_stdin() {
        let path = script("bytes", "wc -c | tr -d ' '");
        assert_eq!(count(path.to_str().unwrap(), "hello"), Ok(5));
        assert_eq!(count(path.to_str().unwrap(), ""), Ok(0));
    }

    #[cfg(unix)]
    #[test]
    fn command_failures_are_clear_and_do_not_echo_input_or_stderr() {
        let path = script(
            "failure",
            "cat >/dev/null; echo 'sk-fake-secret' >&2; exit 7",
        );
        let error = count(path.to_str().unwrap(), "input-secret-marker").unwrap_err();
        assert!(error.contains("failed with"), "{error}");
        assert!(!error.contains("sk-fake-secret"), "{error}");
        assert!(!error.contains("input-secret-marker"), "{error}");

        let missing = count("/definitely/not/a/tokpress-tokenizer", "text").unwrap_err();
        assert!(missing.contains("cannot start"), "{missing}");
        assert!(!missing.contains("text"), "{missing}");
    }

    #[cfg(unix)]
    #[test]
    fn invalid_and_oversized_output_is_rejected() {
        let invalid = script("invalid", "cat >/dev/null; printf 'two tokens'");
        assert!(count(invalid.to_str().unwrap(), "x")
            .unwrap_err()
            .contains("non-negative"));

        let multiline = script("multiline", "cat >/dev/null; printf '1\\n2\\n'");
        assert!(count(multiline.to_str().unwrap(), "x")
            .unwrap_err()
            .contains("more than one"));

        let huge = script("huge", "cat >/dev/null; yes x | head -c 70000");
        assert!(count(huge.to_str().unwrap(), "x")
            .unwrap_err()
            .contains("more than"));
    }

    #[cfg(unix)]
    #[test]
    fn a_hanging_command_is_killed_after_the_timeout() {
        let path = script("timeout", "cat >/dev/null; sleep 5");
        let started = Instant::now();
        let error = count_with_timeout(path.to_str().unwrap(), "x", Duration::from_millis(100))
            .unwrap_err();
        assert!(error.contains("timed out"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn empty_program_is_rejected_without_spawning() {
        assert!(count("", "x").unwrap_err().contains("empty"));
        assert!(count("  ", "x").unwrap_err().contains("empty"));
    }
}
