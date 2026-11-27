//! Command-line interface.
//!
//! Parsing is hand-written so the binary stays dependency-free. `run` takes
//! generic readers/writers, which keeps it testable without spawning a process.

use std::io::{self, Read, Write};

use crate::compress::{self, Kind, Options};
use crate::proxy::{self, CacheConfig, Proxy, ProxyConfig, PruneConfig};
use crate::tokens;
use crate::VERSION;

/// Maximum bytes read from stdin by `trim` or `count`.
const MAX_STDIN_BYTES: usize = 16 * 1024 * 1024;

const USAGE: &str = "\
USAGE:
  tokpress trim [--kind <kind>] [--no-ansi] [--stats]
  tokpress count [--json]
  tokpress serve [--listen <addr>] [--upstream <url>] [--no-compress]
                 [--max-body-bytes <n>] [--stats]
                 [--prune] [--keep-recent <n>] [--prune-min-bytes <n>]
                 [--max-kept-lines <n>] [--dedup-reads] [--dedup-min-bytes <n>]
                 [--protect-prefix-messages <n>] [--no-respect-cache-control]
  tokpress --help | --version

COMMANDS:
  trim    Read stdin, write compressed text to stdout.
  count   Read stdin, print the estimated token count.
  serve   Run the local OpenAI/Anthropic-compatible HTTP proxy.

TRIM OPTIONS:
  --kind <kind>   Force a compressor: auto, cargo, diff, json, stacktrace, log
                  (default: auto).
  --no-ansi       Keep ANSI escape sequences instead of stripping them.
  --no-drop-passing-tests
                  Keep passing `test ... ok` lines (default: drop them).
  --no-elide-diff-context
                  Keep all unchanged diff context (default: elide long runs).
  --no-drop-std-frames
                  Keep standard-library stack frames (default: drop them).
  --no-collapse-repeats
                  Keep consecutive repeated lines (default: collapse with counts).
  --stats         Print token and byte counts before/after to stderr.

COUNT OPTIONS:
  --json          Print {\"tokens\":N,\"chars\":N,\"bytes\":N,\"lines\":N}.

STDIN LIMIT:
  trim and count reject input larger than 16777216 bytes (16 MiB).

SERVE OPTIONS:
  --listen <addr>        Local address (default 127.0.0.1:8787; env TOKPRESS_LISTEN).
  --upstream <url>       Upstream base URL (default https://api.openai.com;
                         env TOKPRESS_UPSTREAM).
  --no-compress          Forward request bodies without compressing tool output.
  --max-body-bytes <n>   Reject larger request bodies with 413
                         (default 16777216; env TOKPRESS_MAX_BODY_BYTES).
  --stats                Log safe per-request token measurements to stderr.
  --prune                Replace old, large tool results with short stubs that
                         keep all diagnostics (default: off; env TOKPRESS_PRUNE).
  --keep-recent <n>      Tool results always kept verbatim (default 2;
                         env TOKPRESS_KEEP_RECENT).
  --prune-min-bytes <n>  Minimum result size before pruning (default 2048;
                         env TOKPRESS_PRUNE_MIN_BYTES).
  --max-kept-lines <n>   Leave a result intact instead of dropping diagnostics
                         beyond this many lines (default 32;
                         env TOKPRESS_MAX_KEPT_LINES).
  --dedup-reads          Replace repeated identical file reads with a reference
                         to the first read (default: off; env TOKPRESS_DEDUP_READS).
  --dedup-min-bytes <n>  Minimum read size before deduplication (default 256;
                         env TOKPRESS_DEDUP_MIN_BYTES).
  --protect-prefix-messages <n>
                         Never rewrite the first n messages/items, keeping the
                         prompt prefix stable for provider caching (default 0;
                         env TOKPRESS_PROTECT_PREFIX_MESSAGES).
  --no-respect-cache-control
                         Rewrite content before Anthropic cache_control markers
                         too (default: everything up to and including the last
                         marker is protected; env TOKPRESS_RESPECT_CACHE_CONTROL).

TOKEN ESTIMATE:
  ASCII text is estimated at about one token per four characters; each
  non-ASCII code point counts as one token. Approximate, deterministic, and
  good for comparing before/after sizes.
";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Trim(TrimArgs),
    Count(CountArgs),
    Serve(ServeArgs),
    Help,
    Version,
}

#[derive(Debug, PartialEq, Eq)]
struct TrimArgs {
    options: Options,
    stats: bool,
}

#[derive(Debug, PartialEq, Eq)]
struct CountArgs {
    json: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct PruneArgs {
    enabled: bool,
    dedup_reads: bool,
    keep_recent: Option<usize>,
    min_prune_bytes: Option<usize>,
    min_dedup_bytes: Option<usize>,
    max_kept_lines: Option<usize>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct CacheArgs {
    protect_prefix_messages: Option<usize>,
    respect_cache_control: Option<bool>,
}

#[derive(Debug, PartialEq, Eq)]
struct ServeArgs {
    listen: Option<String>,
    upstream: Option<String>,
    compress: bool,
    prune: PruneArgs,
    cache: CacheArgs,
    max_body_bytes: Option<usize>,
    stats: bool,
}

/// Entry point used by `main`.
pub fn main() -> i32 {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let stdin = io::stdin();
    let stdout = io::stdout();
    // Keep stderr unlocked between writes: `serve` runs indefinitely and its
    // worker threads must be able to emit secret-free request measurements.
    let mut stderr = io::stderr();
    run(&args, &mut stdin.lock(), &mut stdout.lock(), &mut stderr)
}

/// Run the CLI.
pub fn run<R: Read, W: Write, E: Write>(
    args: &[String],
    stdin: &mut R,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    match parse(args) {
        Ok(Command::Help) => write_text(stdout, &help_text()),
        Ok(Command::Version) => write_text(stdout, &format!("tokpress {VERSION}\n")),
        Ok(Command::Trim(args)) => run_trim(&args, stdin, stdout, stderr),
        Ok(Command::Count(args)) => run_count(&args, stdin, stdout, stderr),
        Ok(Command::Serve(args)) => run_serve(&args, stderr),
        Err(message) => {
            let _ = writeln!(stderr, "error: {message}");
            let _ = writeln!(stderr, "Try 'tokpress --help' for usage.");
            2
        }
    }
}

fn run_trim<R: Read, W: Write, E: Write>(
    args: &TrimArgs,
    stdin: &mut R,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    let raw = match read_all(stdin) {
        Ok(bytes) => bytes,
        Err(error) => {
            let _ = writeln!(stderr, "error: failed to read stdin: {error}");
            return 1;
        }
    };

    // Never corrupt non-UTF-8 input: pass the bytes through untouched.
    let Ok(input) = std::str::from_utf8(&raw) else {
        return match stdout.write_all(&raw) {
            Ok(()) => 0,
            Err(_) => 1,
        };
    };

    let outcome = compress::compress(input, &args.options);
    if stdout.write_all(outcome.text.as_bytes()).is_err() {
        return 1;
    }

    if args.stats {
        let before = tokens::measure(input);
        let after = tokens::measure(&outcome.text);
        let saved = before.tokens.saturating_sub(after.tokens);
        let percent = if before.tokens == 0 {
            0.0
        } else {
            saved as f64 * 100.0 / before.tokens as f64
        };
        let _ = writeln!(
            stderr,
            "tokpress: kind={} tokens {} -> {} ({percent:.1}% saved), bytes {} -> {}",
            outcome.kind.as_str(),
            before.tokens,
            after.tokens,
            before.bytes,
            after.bytes
        );
    }
    0
}

fn run_count<R: Read, W: Write, E: Write>(
    args: &CountArgs,
    stdin: &mut R,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    let raw = match read_all(stdin) {
        Ok(bytes) => bytes,
        Err(error) => {
            let _ = writeln!(stderr, "error: failed to read stdin: {error}");
            return 1;
        }
    };
    let Ok(text) = std::str::from_utf8(&raw) else {
        let _ = writeln!(stderr, "error: input is not valid UTF-8");
        return 1;
    };

    let estimate = tokens::measure(text);
    let result = if args.json {
        writeln!(
            stdout,
            "{{\"tokens\":{},\"chars\":{},\"bytes\":{},\"lines\":{}}}",
            estimate.tokens, estimate.chars, estimate.bytes, estimate.lines
        )
    } else {
        writeln!(stdout, "{}", estimate.tokens)
    };
    match result {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

fn run_serve<E: Write>(args: &ServeArgs, stderr: &mut E) -> i32 {
    let defaults = ProxyConfig::default();
    let listen = args
        .listen
        .clone()
        .or_else(|| std::env::var("TOKPRESS_LISTEN").ok())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(defaults.listen);
    let upstream = args
        .upstream
        .clone()
        .or_else(|| std::env::var("TOKPRESS_UPSTREAM").ok())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(defaults.upstream);
    let max_body_bytes = match args.max_body_bytes {
        Some(value) => value,
        None => match std::env::var("TOKPRESS_MAX_BODY_BYTES") {
            Ok(value) => match value.trim().parse::<usize>() {
                Ok(value) if value > 0 => value,
                _ => {
                    let _ = writeln!(
                        stderr,
                        "error: invalid TOKPRESS_MAX_BODY_BYTES (expected a positive integer)"
                    );
                    return 2;
                }
            },
            Err(_) => defaults.max_body_bytes,
        },
    };

    let prune = match prune_config(&args.prune) {
        Ok(prune) => prune,
        Err(message) => {
            let _ = writeln!(stderr, "error: {message}");
            return 2;
        }
    };
    let cache = match cache_config(&args.cache) {
        Ok(cache) => cache,
        Err(message) => {
            let _ = writeln!(stderr, "error: {message}");
            return 2;
        }
    };

    let config = ProxyConfig {
        listen,
        upstream: upstream.clone(),
        compress: args.compress,
        prune,
        cache,
        max_body_bytes,
        stats: args.stats,
        logger: None,
    };

    let proxy = match Proxy::bind(config) {
        Ok(proxy) => proxy,
        Err(error) => {
            let _ = writeln!(stderr, "error: {error}");
            return 1;
        }
    };

    let address = proxy.local_addr();
    let _ = writeln!(stderr, "tokpress {VERSION}: listening on http://{address}");
    let _ = writeln!(
        stderr,
        "tokpress: upstream {} (compression {}, pruning {}, read dedup {}, cache prefix {}, cache_control {})",
        proxy::display_url(&upstream),
        if args.compress { "on" } else { "off" },
        if prune.enabled { "on" } else { "off" },
        if prune.dedup_reads { "on" } else { "off" },
        cache.protect_prefix_messages,
        if cache.respect_cache_control {
            "respected"
        } else {
            "ignored"
        }
    );
    let _ = writeln!(
        stderr,
        "tokpress: client base URLs: OpenAI http://{address}/v1; Anthropic http://{address} (keys forwarded, never logged)"
    );
    let _ = stderr.flush();

    match proxy.run() {
        Ok(()) => 0,
        Err(error) => {
            let _ = writeln!(stderr, "error: proxy stopped: {error}");
            1
        }
    }
}

fn parse(args: &[String]) -> Result<Command, String> {
    let Some(first) = args.first() else {
        return Ok(Command::Help);
    };
    match first.as_str() {
        "-h" | "--help" | "help" => Ok(Command::Help),
        "-V" | "--version" | "version" => Ok(Command::Version),
        "trim" => parse_trim(&args[1..]),
        "count" => parse_count(&args[1..]),
        "serve" => parse_serve(&args[1..]),
        other => Err(format!("unknown command `{other}`")),
    }
}

fn parse_trim(args: &[String]) -> Result<Command, String> {
    let mut options = Options::default();
    let mut stats = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "--stats" => stats = true,
            "--no-ansi" => options.strip_ansi = false,
            "--no-drop-passing-tests" => options.drop_passing_tests = false,
            "--no-elide-diff-context" => options.elide_diff_context = false,
            "--no-drop-std-frames" => options.drop_std_frames = false,
            "--no-collapse-repeats" => options.collapse_repeats = false,
            "--kind" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "--kind requires a value".to_string())?;
                options.kind = parse_kind(value)?;
            }
            arg if arg.starts_with("--kind=") => {
                options.kind = parse_kind(&arg["--kind=".len()..])?;
            }
            other => return Err(format!("unknown option `{other}` for trim")),
        }
        i += 1;
    }
    Ok(Command::Trim(TrimArgs { options, stats }))
}

fn parse_count(args: &[String]) -> Result<Command, String> {
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "--json" => json = true,
            other => return Err(format!("unknown option `{other}` for count")),
        }
    }
    Ok(Command::Count(CountArgs { json }))
}

fn parse_serve(args: &[String]) -> Result<Command, String> {
    let mut listen = None;
    let mut upstream = None;
    let mut compress = true;
    let mut prune = PruneArgs::default();
    let mut cache = CacheArgs::default();
    let mut max_body_bytes = None;
    let mut stats = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Ok(Command::Help),
            "--no-compress" => compress = false,
            "--stats" => stats = true,
            "--prune" => prune.enabled = true,
            "--dedup-reads" => prune.dedup_reads = true,
            "--no-respect-cache-control" => cache.respect_cache_control = Some(false),
            "--respect-cache-control" => cache.respect_cache_control = Some(true),
            "--listen" => {
                i += 1;
                listen = Some(option_value(args, i, "--listen")?.to_string());
            }
            "--upstream" => {
                i += 1;
                upstream = Some(option_value(args, i, "--upstream")?.to_string());
            }
            "--max-body-bytes" => {
                i += 1;
                max_body_bytes = Some(parse_max_body(option_value(args, i, "--max-body-bytes")?)?);
            }
            "--keep-recent" => {
                i += 1;
                prune.keep_recent = Some(parse_usize(
                    option_value(args, i, "--keep-recent")?,
                    "--keep-recent",
                )?);
            }
            "--prune-min-bytes" => {
                i += 1;
                prune.min_prune_bytes = Some(parse_positive_usize(
                    option_value(args, i, "--prune-min-bytes")?,
                    "--prune-min-bytes",
                )?);
            }
            "--dedup-min-bytes" => {
                i += 1;
                prune.min_dedup_bytes = Some(parse_positive_usize(
                    option_value(args, i, "--dedup-min-bytes")?,
                    "--dedup-min-bytes",
                )?);
            }
            "--max-kept-lines" => {
                i += 1;
                prune.max_kept_lines = Some(parse_positive_usize(
                    option_value(args, i, "--max-kept-lines")?,
                    "--max-kept-lines",
                )?);
            }
            "--protect-prefix-messages" => {
                i += 1;
                cache.protect_prefix_messages = Some(parse_usize(
                    option_value(args, i, "--protect-prefix-messages")?,
                    "--protect-prefix-messages",
                )?);
            }
            _ if arg.starts_with("--listen=") => {
                listen = Some(arg["--listen=".len()..].to_string());
            }
            _ if arg.starts_with("--upstream=") => {
                upstream = Some(arg["--upstream=".len()..].to_string());
            }
            _ if arg.starts_with("--max-body-bytes=") => {
                max_body_bytes = Some(parse_max_body(&arg["--max-body-bytes=".len()..])?);
            }
            _ if arg.starts_with("--keep-recent=") => {
                prune.keep_recent = Some(parse_usize(
                    &arg["--keep-recent=".len()..],
                    "--keep-recent",
                )?);
            }
            _ if arg.starts_with("--prune-min-bytes=") => {
                prune.min_prune_bytes = Some(parse_positive_usize(
                    &arg["--prune-min-bytes=".len()..],
                    "--prune-min-bytes",
                )?);
            }
            _ if arg.starts_with("--dedup-min-bytes=") => {
                prune.min_dedup_bytes = Some(parse_positive_usize(
                    &arg["--dedup-min-bytes=".len()..],
                    "--dedup-min-bytes",
                )?);
            }
            _ if arg.starts_with("--max-kept-lines=") => {
                prune.max_kept_lines = Some(parse_positive_usize(
                    &arg["--max-kept-lines=".len()..],
                    "--max-kept-lines",
                )?);
            }
            _ if arg.starts_with("--protect-prefix-messages=") => {
                cache.protect_prefix_messages = Some(parse_usize(
                    &arg["--protect-prefix-messages=".len()..],
                    "--protect-prefix-messages",
                )?);
            }
            other => return Err(format!("unknown option `{other}` for serve")),
        }
        i += 1;
    }
    Ok(Command::Serve(ServeArgs {
        listen,
        upstream,
        compress,
        prune,
        cache,
        max_body_bytes,
        stats,
    }))
}

fn option_value<'a>(args: &'a [String], index: usize, name: &str) -> Result<&'a str, String> {
    args.get(index)
        .map(String::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("{name} requires a value"))
}

fn parse_max_body(value: &str) -> Result<usize, String> {
    parse_positive_usize(value, "--max-body-bytes")
}

fn parse_usize(value: &str, name: &str) -> Result<usize, String> {
    value
        .trim()
        .parse::<usize>()
        .map_err(|_| format!("invalid {name} `{value}` (expected a non-negative integer)"))
}

fn parse_positive_usize(value: &str, name: &str) -> Result<usize, String> {
    match parse_usize(value, name)? {
        0 => Err(format!(
            "invalid {name} `{value}` (expected a positive integer)"
        )),
        value => Ok(value),
    }
}

/// Build a pruning configuration from CLI flags and environment defaults.
fn prune_config(args: &PruneArgs) -> Result<PruneConfig, String> {
    let defaults = PruneConfig::default();
    Ok(PruneConfig {
        enabled: args.enabled || env_flag("TOKPRESS_PRUNE")?.unwrap_or(false),
        dedup_reads: args.dedup_reads || env_flag("TOKPRESS_DEDUP_READS")?.unwrap_or(false),
        keep_recent_results: args
            .keep_recent
            .or(env_count("TOKPRESS_KEEP_RECENT")?)
            .unwrap_or(defaults.keep_recent_results),
        min_prune_bytes: args
            .min_prune_bytes
            .or(env_count("TOKPRESS_PRUNE_MIN_BYTES")?)
            .unwrap_or(defaults.min_prune_bytes),
        min_dedup_bytes: args
            .min_dedup_bytes
            .or(env_count("TOKPRESS_DEDUP_MIN_BYTES")?)
            .unwrap_or(defaults.min_dedup_bytes),
        max_kept_lines: args
            .max_kept_lines
            .or(env_count("TOKPRESS_MAX_KEPT_LINES")?)
            .unwrap_or(defaults.max_kept_lines),
    })
}

/// Build a layer-3 cache configuration from CLI flags and environment defaults.
fn cache_config(args: &CacheArgs) -> Result<CacheConfig, String> {
    let defaults = CacheConfig::default();
    Ok(CacheConfig {
        protect_prefix_messages: args
            .protect_prefix_messages
            .or(env_count("TOKPRESS_PROTECT_PREFIX_MESSAGES")?)
            .unwrap_or(defaults.protect_prefix_messages),
        respect_cache_control: args
            .respect_cache_control
            .or(env_flag("TOKPRESS_RESPECT_CACHE_CONTROL")?)
            .unwrap_or(defaults.respect_cache_control),
    })
}

fn env_flag(name: &str) -> Result<Option<bool>, String> {
    let Ok(value) = std::env::var(name) else {
        return Ok(None);
    };
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(Some(true)),
        "0" | "false" | "no" | "off" | "" => Ok(Some(false)),
        _ => Err(format!(
            "invalid {name} `{value}` (expected 1/0, true/false, yes/no or on/off)"
        )),
    }
}

fn env_count(name: &str) -> Result<Option<usize>, String> {
    let Ok(value) = std::env::var(name) else {
        return Ok(None);
    };
    match value.trim().parse::<usize>() {
        Ok(value) => Ok(Some(value)),
        Err(_) => Err(format!(
            "invalid {name} `{value}` (expected a non-negative integer)"
        )),
    }
}

fn parse_kind(value: &str) -> Result<Kind, String> {
    Kind::parse(value).ok_or_else(|| {
        format!("unknown kind `{value}` (expected auto, cargo, diff, json, stacktrace or log)")
    })
}

fn read_all<R: Read>(reader: &mut R) -> io::Result<Vec<u8>> {
    read_all_limited(reader, MAX_STDIN_BYTES)
}

fn read_all_limited<R: Read>(reader: &mut R, limit: usize) -> io::Result<Vec<u8>> {
    // Read at most one byte beyond the cap so oversized or unbounded streams
    // are rejected without buffering their complete contents.
    let mut bytes = Vec::new();
    reader
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("stdin exceeds the {limit}-byte limit"),
        ));
    }
    Ok(bytes)
}

fn write_text<W: Write>(writer: &mut W, text: &str) -> i32 {
    match writer.write_all(text.as_bytes()) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

fn help_text() -> String {
    format!("tokpress {VERSION}\nToken compression for LLM traffic.\n\n{USAGE}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    fn execute(items: &[&str], input: &[u8]) -> (i32, Vec<u8>, Vec<u8>) {
        let mut stdin = Cursor::new(input.to_vec());
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = run(&args(items), &mut stdin, &mut stdout, &mut stderr);
        (code, stdout, stderr)
    }

    #[test]
    fn parses_trim_defaults() {
        assert_eq!(
            parse(&args(&["trim"])),
            Ok(Command::Trim(TrimArgs {
                options: Options::default(),
                stats: false,
            }))
        );
    }

    #[test]
    fn parses_trim_options_in_both_kind_forms() {
        let expected = Ok(Command::Trim(TrimArgs {
            options: Options {
                kind: Kind::Diff,
                strip_ansi: false,
                ..Options::default()
            },
            stats: true,
        }));
        assert_eq!(
            parse(&args(&["trim", "--kind", "diff", "--no-ansi", "--stats"])),
            expected
        );
        assert_eq!(
            parse(&args(&["trim", "--kind=diff", "--no-ansi", "--stats"])),
            expected
        );
    }

    #[test]
    fn parses_switches_for_individual_lossy_steps() {
        assert_eq!(
            parse(&args(&[
                "trim",
                "--no-drop-passing-tests",
                "--no-elide-diff-context",
                "--no-drop-std-frames",
                "--no-collapse-repeats",
            ])),
            Ok(Command::Trim(TrimArgs {
                options: Options {
                    drop_passing_tests: false,
                    elide_diff_context: false,
                    drop_std_frames: false,
                    collapse_repeats: false,
                    ..Options::default()
                },
                stats: false,
            }))
        );
    }

    #[test]
    fn rejects_bad_arguments() {
        assert!(parse(&args(&["trim", "--kind"])).is_err());
        assert!(parse(&args(&["trim", "--kind", "yaml"])).is_err());
        assert!(parse(&args(&["trim", "--wat"])).is_err());
        assert!(parse(&args(&["count", "--wat"])).is_err());
        assert!(parse(&args(&["serve", "--wat"])).is_err());
        assert!(parse(&args(&["serve", "--max-body-bytes", "0"])).is_err());
        assert!(parse(&args(&["serve", "--keep-recent", "x"])).is_err());
        assert!(parse(&args(&["serve", "--keep-recent", "-1"])).is_err());
        assert!(parse(&args(&["serve", "--prune-min-bytes", "0"])).is_err());
        assert!(parse(&args(&["serve", "--dedup-min-bytes", "0"])).is_err());
        assert!(parse(&args(&["serve", "--max-kept-lines", "0"])).is_err());
        assert!(parse(&args(&["serve", "--protect-prefix-messages", "-1"])).is_err());
        assert!(parse(&args(&["serve", "--protect-prefix-messages", "x"])).is_err());
        assert!(parse(&args(&["serve", "--listen"])).is_err());
        assert!(parse(&args(&["frobnicate"])).is_err());
    }

    #[test]
    fn parses_serve_options_in_both_forms() {
        let expected = Ok(Command::Serve(ServeArgs {
            listen: Some("127.0.0.1:9000".to_string()),
            upstream: Some("http://127.0.0.1:8080".to_string()),
            compress: false,
            prune: PruneArgs::default(),
            cache: CacheArgs::default(),
            max_body_bytes: Some(1024),
            stats: true,
        }));
        assert_eq!(
            parse(&args(&[
                "serve",
                "--listen",
                "127.0.0.1:9000",
                "--upstream",
                "http://127.0.0.1:8080",
                "--no-compress",
                "--max-body-bytes",
                "1024",
                "--stats",
            ])),
            expected
        );
        assert_eq!(
            parse(&args(&[
                "serve",
                "--listen=127.0.0.1:9000",
                "--upstream=http://127.0.0.1:8080",
                "--no-compress",
                "--max-body-bytes=1024",
                "--stats",
            ])),
            expected
        );
        assert_eq!(
            parse(&args(&["serve"])),
            Ok(Command::Serve(ServeArgs {
                listen: None,
                upstream: None,
                compress: true,
                prune: PruneArgs::default(),
                cache: CacheArgs::default(),
                max_body_bytes: None,
                stats: false,
            }))
        );
    }

    #[test]
    fn parses_pruning_options_in_both_forms() {
        let expected = Ok(Command::Serve(ServeArgs {
            listen: None,
            upstream: None,
            compress: true,
            prune: PruneArgs {
                enabled: true,
                dedup_reads: true,
                keep_recent: Some(3),
                min_prune_bytes: Some(512),
                min_dedup_bytes: Some(128),
                max_kept_lines: Some(16),
            },
            cache: CacheArgs::default(),
            max_body_bytes: None,
            stats: false,
        }));
        assert_eq!(
            parse(&args(&[
                "serve",
                "--prune",
                "--dedup-reads",
                "--keep-recent",
                "3",
                "--prune-min-bytes",
                "512",
                "--dedup-min-bytes",
                "128",
                "--max-kept-lines",
                "16",
            ])),
            expected
        );
        assert_eq!(
            parse(&args(&[
                "serve",
                "--prune",
                "--dedup-reads",
                "--keep-recent=3",
                "--prune-min-bytes=512",
                "--dedup-min-bytes=128",
                "--max-kept-lines=16",
            ])),
            expected
        );
    }

    #[test]
    fn parses_cache_options_in_both_forms() {
        let expected = Ok(Command::Serve(ServeArgs {
            listen: None,
            upstream: None,
            compress: true,
            prune: PruneArgs::default(),
            cache: CacheArgs {
                protect_prefix_messages: Some(4),
                respect_cache_control: Some(false),
            },
            max_body_bytes: None,
            stats: false,
        }));
        assert_eq!(
            parse(&args(&[
                "serve",
                "--protect-prefix-messages",
                "4",
                "--no-respect-cache-control",
            ])),
            expected
        );
        assert_eq!(
            parse(&args(&[
                "serve",
                "--protect-prefix-messages=4",
                "--no-respect-cache-control",
            ])),
            expected
        );

        let cache = cache_config(&CacheArgs {
            protect_prefix_messages: Some(3),
            respect_cache_control: Some(false),
        })
        .expect("valid cache config");
        assert_eq!(cache.protect_prefix_messages, 3);
        assert!(!cache.respect_cache_control);
    }

    #[test]
    fn help_and_version_exit_zero() {
        let (code, out, _) = execute(&[], b"");
        assert_eq!(code, 0);
        assert!(String::from_utf8_lossy(&out).contains("USAGE"));

        let (code, out, _) = execute(&["--version"], b"");
        assert_eq!(code, 0);
        assert!(String::from_utf8_lossy(&out).contains(VERSION));
    }

    #[test]
    fn bad_arguments_exit_two() {
        let (code, _, err) = execute(&["trim", "--kind", "yaml"], b"");
        assert_eq!(code, 2);
        assert!(String::from_utf8_lossy(&err).contains("unknown kind"));
    }

    #[test]
    fn count_prints_a_number_and_json() {
        let (code, out, _) = execute(&["count"], b"hello world\n");
        assert_eq!(code, 0);
        assert_eq!(String::from_utf8_lossy(&out), "3\n");

        let (code, out, _) = execute(&["count", "--json"], b"hello world\n");
        assert_eq!(code, 0);
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("\"tokens\":3"));
        assert!(text.contains("\"lines\":1"));
    }

    #[test]
    fn count_rejects_invalid_utf8() {
        let (code, out, err) = execute(&["count"], &[0xff, 0xfe]);
        assert_eq!(code, 1);
        assert!(out.is_empty());
        assert!(String::from_utf8_lossy(&err).contains("UTF-8"));
    }

    #[test]
    fn trim_passes_invalid_utf8_through() {
        let input = [0xff, 0xfe, 0x00, b'x'];
        let (code, out, _) = execute(&["trim"], &input);
        assert_eq!(code, 0);
        assert_eq!(out, input);
    }

    #[test]
    fn limited_stdin_reader_accepts_the_cap_and_rejects_one_byte_more() {
        let mut exact = Cursor::new(b"12345".to_vec());
        assert_eq!(read_all_limited(&mut exact, 5).unwrap(), b"12345");

        let mut oversized = Cursor::new(b"123456".to_vec());
        let error = read_all_limited(&mut oversized, 5).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("5-byte limit"));
    }

    #[test]
    fn trim_rejects_oversized_stdin_without_copying_it_to_stdout() {
        let input = vec![b'x'; MAX_STDIN_BYTES + 1];
        let (code, out, err) = execute(&["trim"], &input);
        assert_eq!(code, 1);
        assert!(out.is_empty());
        let err = String::from_utf8_lossy(&err);
        assert!(err.contains("stdin exceeds"), "{err}");
        assert!(err.contains("16777216-byte limit"), "{err}");
    }

    #[test]
    fn trim_stats_goes_to_stderr() {
        let input = b"   Compiling demo v0.1.0\n   Compiling a v1.0.0\n   Finished dev\n";
        let (code, out, err) = execute(&["trim", "--stats"], input);
        assert_eq!(code, 0);
        assert!(!out.is_empty());
        let err = String::from_utf8_lossy(&err);
        assert!(err.contains("kind=cargo"));
        assert!(err.contains("saved"));
        assert!(err.contains("bytes"));
    }

    #[test]
    fn trim_without_arguments_uses_auto() {
        let (code, out, _) = execute(&["trim"], b"{\n  \"error\": \"bad\",\n  \"code\": 500\n}\n");
        assert_eq!(code, 0);
        assert_eq!(
            String::from_utf8_lossy(&out),
            "{\"error\":\"bad\",\"code\":500}"
        );
    }
}
