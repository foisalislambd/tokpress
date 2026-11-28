//! Command-line interface.
//!
//! Parsing is hand-written so the binary stays dependency-free. `run` takes
//! generic readers/writers, which keeps it testable without spawning a process.

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::compress::{self, Kind, Options};
use crate::config::{self, Config};
use crate::proxy::{self, CacheConfig, Proxy, ProxyConfig, PruneConfig};
use crate::setup::{self, SetupOptions, UninstallOptions};
use crate::stats::{self, Source, StatsEntry, StatsFilter, StatsStore};
use crate::tokenizer;
use crate::tokens;
use crate::transparent::{self, DisableOptions, EnableOptions, RunOptions, StatusOptions};
use crate::wrap::{self, Tool, WrapOptions};
use crate::VERSION;

/// Maximum bytes read from stdin by `trim` or `count`.
const MAX_STDIN_BYTES: usize = 16 * 1024 * 1024;

const USAGE: &str = "\
USAGE:
  tokpress setup [--listen <addr>] [--no-env] [--no-tools] [--no-start]
                 [--no-commands] [--transparent] | --undo
  tokpress uninstall [--no-stop] [--no-commands]
  tokpress doctor [--listen <addr>] [--no-commands]
  tokpress install [--listen <addr>] [--no-start] [--no-commands]
  tokpress wrap <tool> [--listen <addr>] [--command <exe>]
                 [--no-start-proxy] [-- <tool args...>]
  tokpress unwrap <tool>
  tokpress trim [--kind <kind>] [--no-ansi] [--stats] [--record|--no-record]
                [--chars-per-token <n>]
  tokpress count [--json] [--chars-per-token <n>]
                 [--tokenizer-command <exe>|--no-tokenizer-command]
  tokpress serve [--listen <addr>] [--upstream <url>] [--no-compress]
                 [--max-body-bytes <n>] [--stats] [--record|--no-record]
                 [--prune|--no-prune] [--keep-recent <n>] [--prune-min-bytes <n>]
                 [--max-kept-lines <n>] [--dedup-reads|--no-dedup-reads]
                 [--dedup-min-bytes <n>]
                 [--protect-prefix-messages <n>] [--no-respect-cache-control]
                 [--chars-per-token <n>]
  tokpress stats [--json] [--csv] [--export <path>] [--source <trim|proxy>]
                 [--kind <kind>] [--since <duration>] [--path]
                 [--chars-per-token <n>]
  tokpress calibrate [--json] [--apply] [--by-profile] [--since <duration>]
                 [--chars-per-token <n>]
  tokpress transparent enable [--host <host>]... [--pin <host>]...
                 [--port <n>] [--proxy <addr>] [--no-commands]
  tokpress transparent disable [--no-commands]
  tokpress transparent status
  tokpress transparent run [--listen <addr>] [--proxy <addr>]
  tokpress --help | --version

GLOBAL OPTIONS:
  --config <path>  Read defaults from this TOML file (env TOKPRESS_CONFIG).
  --no-config      Do not read a config file.

COMMANDS:
  setup   One command: install the background service, set base-URL env vars,
          and configure opencode, Claude Code, Cline, Continue and Aider.
          `--undo` restores everything.
  uninstall
          Stop and remove the service, unset tokpress env vars, and restore
          every backed-up tool config exactly.
  doctor  Show binary, service state, listen address, env vars, tool configs
          and a local health check. Never prints keys or tokens.
  install Only install or enable the persistent background service.
  wrap    Start the proxy if needed, point one tool at it for this session,
          launch the tool, then undo session-only changes when it exits.
          Tools: opencode, claude, codex, cline, aider, continue, goose.
          `wrap cursor` prints copy-paste settings instead of launching it.
  unwrap  Restore a tool config after an interrupted wrap (normally wrap
          cleans up by itself; this is the crash recovery path).
  trim    Read stdin, write compressed text to stdout.
  count   Read stdin, print the estimated token count. An optional local
          tokenizer command can supply exact counts (see TOKEN ESTIMATE).
  serve   Run the local OpenAI/Anthropic-compatible HTTP proxy in the
          foreground (the service runs this for you).
  stats   Show cumulative token/byte savings from the local store.
  calibrate
          Compare tokpress estimates with provider-reported usage and suggest
          an ASCII chars/token divisor. `--apply` writes it to [estimate];
          `--by-profile` reports or writes per-provider/model divisors.
  transparent
          Optional transparent mode: redirect only the listed AI API hosts to a
          local TLS listener, so unmodified apps keep their https base URLs.
          Off by default; enable explicitly with `transparent enable` (usually
          with sudo) or `setup --transparent`. Certificate-pinned apps are
          skipped; use `tokpress wrap` for those. `transparent disable`
          restores the hosts file and trust store exactly.

SETUP OPTIONS:
  --listen <addr>  Address the service and generated URLs use (default
                   127.0.0.1:8787; config [serve] listen).
  --no-env         Do not write OPENAI_BASE_URL / ANTHROPIC_BASE_URL / etc.
  --no-tools       Do not touch opencode, Claude Code, Cline, Continue, Aider.
  --no-start       Write the service and configs, but do not start the service.
  --no-commands    Never run systemctl/launchctl or refresh the trust store
                   (also env TOKPRESS_SETUP_NO_COMMANDS=1). Files are still
                   written.
  --transparent    Also enable optional transparent mode for the built-in AI
                   hosts (redirects those hosts to 127.0.0.1:443 and trusts the
                   generated local CA). Needs permission to edit /etc/hosts.
  --undo           Same as `tokpress uninstall` (also disables transparent
                   mode and restores its hosts/trust changes).

WRAP OPTIONS:
  --listen <addr>  Address the temporary proxy uses (default 127.0.0.1:8787;
                   config [serve] listen). An already-running tokpress proxy is
                   reused and left running.
  --command <exe>  Launch this executable instead of searching PATH for the
                   tool (useful for wrappers and tests).
  --no-start-proxy Do not start a proxy; only inject env/config and launch.
  -- <args...>     Pass the remaining arguments to the tool.
  wrap is session-scoped: it never installs the login service and never writes
  persistent environment variables. Durable tool config edits are backed up
  under the private tokpress state directory and restored on exit; `unwrap`
  restores them if the wrapper was killed.

TRIM OPTIONS:
  --kind <kind>   Force a compressor: auto, cargo, test, search, install,
                  container, build, native, terraform, kubernetes, frontend,
                  ruby, swift, diagnostics, diff, json, stacktrace, log (default: auto).
  --strip-ansi / --no-ansi
                  Strip ANSI escapes (default: strip).
  --drop-passing-tests / --no-drop-passing-tests
                  Drop passing `test ... ok` lines (default: drop).
  --elide-diff-context / --no-elide-diff-context
                  Elide long unchanged diff context (default: elide).
  --drop-std-frames / --no-drop-std-frames
                  Drop standard-library frames from Rust, Python, Go, JVM,
                  Node.js and .NET stack traces (default: drop).
  --drop-native-progress / --no-drop-native-progress
                  Drop CMake configure probes, Ninja/Meson build steps and
                  MSVC compile progress, keeping compiler/linker diagnostics
                  and build summaries (default: drop; env
                  TOKPRESS_DROP_NATIVE_PROGRESS).
  --drop-terraform-progress / --no-drop-terraform-progress
                  Drop Terraform/OpenTofu provider discovery, refresh and wait
                  progress, keeping the plan, errors and summaries (default:
                  drop; env TOKPRESS_DROP_TERRAFORM_PROGRESS).
  --drop-kubernetes-progress / --no-drop-kubernetes-progress
                  Drop kubectl rollout waits, unchanged apply results and
                  normal describe/port-forward progress, keeping warnings,
                  conflicts and summaries (default: drop;
                  env TOKPRESS_DROP_KUBERNETES_PROGRESS).
  --drop-frontend-progress / --no-drop-frontend-progress
                  Drop webpack/Vite/Next.js/Rollup/Astro/Nuxt/Parcel phase and
                  module progress, keeping errors, code frames, asset tables
                  and build summaries (default: drop;
                  env TOKPRESS_DROP_FRONTEND_PROGRESS).
  --drop-ruby-progress / --no-drop-ruby-progress
                   Drop Bundler gem rows, RSpec/RuboCop dot runs and timing,
                   and Rake task progress, keeping failures, file:line frames,
                   offenses and summaries (default: drop;
                   env TOKPRESS_DROP_RUBY_PROGRESS).
  --drop-swift-progress / --no-drop-swift-progress
                  Drop SwiftPM compile-step/package-fetch and xcodebuild step
                  progress and XCTest started/passed rows, keeping compiler
                  errors, failing cases, file:line locations and summaries
                  (default: drop; env TOKPRESS_DROP_SWIFT_PROGRESS).
  --drop-diagnostic-context / --no-drop-diagnostic-context
                  Remove source excerpts from TypeScript, ESLint, Ruff and
                  mypy diagnostics, keeping every message and location
                  (default: drop).
  --collapse-repeats / --no-collapse-repeats
                  Collapse consecutive repeated lines with counts (default:
                  collapse).
  --stats         Print token and byte counts before/after to stderr.
  --record / --no-record
                  Write measurements to the local stats store (default: off;
                  env TOKPRESS_RECORD_STATS; config [stats] record).
  --chars-per-token <n>
                  ASCII characters per estimated token (default: 4; range
                  1-16; env TOKPRESS_CHARS_PER_TOKEN; config [estimate]).
                  This also drives the never-grow safety check.

COUNT OPTIONS:
  --json          Print {\"tokens\":N,\"chars\":N,\"bytes\":N,\"lines\":N}.
  --chars-per-token <n>
                  ASCII characters per estimated token (default: 4; range
                  1-16). The JSON form reports the divisor it used.

STDIN LIMIT:
  trim and count reject input larger than 16777216 bytes (16 MiB).

SERVE OPTIONS:
  --listen <addr>        Local address (default 127.0.0.1:8787; env TOKPRESS_LISTEN).
  --upstream <url>       Upstream base URL (default https://api.openai.com;
                         env TOKPRESS_UPSTREAM).
  --compress / --no-compress
                         Compress tool output in request bodies (default:
                         compress; env TOKPRESS_COMPRESS).
  --max-body-bytes <n>   Reject larger request bodies with 413
                         (default 16777216; env TOKPRESS_MAX_BODY_BYTES).
  --stats / --no-stats   Log safe per-request token measurements to stderr
                         (default: off; env TOKPRESS_STATS).
  --record / --no-record Record measurements in the stats store (default: off;
                         env TOKPRESS_RECORD_STATS).
  --prune / --no-prune   Replace old, large tool results with short stubs that
                         keep all diagnostics (default: off; env TOKPRESS_PRUNE).
  --keep-recent <n>      Tool results always kept verbatim (default 2;
                         env TOKPRESS_KEEP_RECENT).
  --prune-min-bytes <n>  Minimum result size before pruning (default 2048;
                         env TOKPRESS_PRUNE_MIN_BYTES).
  --max-kept-lines <n>   Leave a result intact instead of dropping diagnostics
                         beyond this many lines (default 32;
                         env TOKPRESS_MAX_KEPT_LINES).
  --dedup-reads / --no-dedup-reads
                         Replace repeated identical file reads with a reference
                         to the first read (default: off;
                         env TOKPRESS_DEDUP_READS).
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

STATS OPTIONS:
  --source <trim|proxy>
                  Count only entries from that source.
  --kind <kind>   Count only entries with that exact compressor kind or route.
  --since <duration>
                  Count only entries recorded in the last duration: a number of
                  seconds, or a value with an s/m/h/d/w suffix (e.g. 90s, 2h,
                  7d).
  --json          Print the cumulative report as JSON (includes filters).
  --csv           Print matching entries as CSV instead of the report.
  --export <path> Write the same CSV to a private (0600) file instead.
  --json, --csv and --export cannot be combined.
  --path          Print the store path and exit.
  --chars-per-token <n>
                  Show this as the current divisor in the calibration line.
  The store path is TOKPRESS_STATS_PATH, then [stats] path, then
  TOKPRESS_DATA_DIR/stats.jsonl, then $XDG_DATA_HOME/tokpress/stats.jsonl,
  then $HOME/.local/share/tokpress/stats.jsonl. CSV rows contain only
  timestamps, sources, kinds and sizes — never bodies, keys or headers.

CALIBRATE OPTIONS:
  --json          Print one JSON object instead of a text report.
  --apply         Write the suggested [estimate] chars_per_token into the
                  config file. The edit preserves comments and other tables and
                  is idempotent; a malformed config is never overwritten.
  --by-profile    Report one suggestion per provider/model instead of one
                  global divisor. With --apply, write [estimate.profiles]
                  entries (`provider/model`, `provider/*`, `*/model`) using the
                  same byte-preserving, idempotent edit.
  --since <duration>
                  Only use requests recorded in the last duration (same syntax
                  as `stats --since`).
  --chars-per-token <n>
                  Treat this as the current divisor in the report.
  Calibration uses only provider-reported input counts recorded by the proxy.
  Run `tokpress serve --record` and route requests through it first. The
  suggested value is a heuristic based on recorded estimates; it is not an
  exact tokenizer.

TRANSPARENT OPTIONS:
  --host <host>    Allow-list host to redirect (repeatable). When omitted, the
                   built-in AI host list is used. Only these hosts are mapped
                   in the hosts file; everything else is untouched.
  --pin <host>     Host that must never be intercepted (repeatable). Adds to the
                   built-in pinned-app list. A host cannot be both.
  --port <n>       Local TLS port written into the hosts file (default 443).
  --proxy <addr>   Local plain-HTTP tokpress proxy the TLS listener forwards to
                   (default 127.0.0.1:8787; enable stores it).
  --listen <addr>  TLS listener address for `transparent run` (default
                   127.0.0.1:<port>).
  --no-commands    Do not run trust-store commands (also env
                   TOKPRESS_TRANSPARENT_NO_COMMANDS=1). The CA certificate is
                   still written to the trust directory.
  Environment overrides for tests/containers: TOKPRESS_TRANSPARENT_DIR (state),
  TOKPRESS_TRANSPARENT_HOSTS (hosts file), TOKPRESS_TRANSPARENT_TRUST_DIR
  (trust-store directory).
  Private keys stay under the state directory with mode 0600 and are never
  printed. `disable` restores the exact original hosts bytes, removes or
  restores the trust certificate, and deletes the generated keys.

CONFIG FILE:
  TOML sections [trim], [serve], [serve.prune], [serve.cache], [estimate] and
  [stats]. Default path: $TOKPRESS_CONFIG, else
  $XDG_CONFIG_HOME/tokpress/config.toml, else
  $HOME/.config/tokpress/config.toml. Precedence: CLI > env > file >
  built-in defaults.

TOKEN ESTIMATE:
  ASCII text is estimated at one token per [estimate] chars_per_token
  characters (default 4, range 1-16); each non-ASCII code point counts as one
  token. Override with --chars-per-token or TOKPRESS_CHARS_PER_TOKEN.
  `tokpress calibrate` compares recorded estimates with provider usage and can
  suggest a better divisor; `--apply` writes it to the config. The estimate is
  still a documented heuristic, not an exact model tokenizer.

  For model-exact counts, `tokpress count` can run a local tokenizer command:
  `--tokenizer-command <exe>`, env TOKPRESS_TOKENIZER_COMMAND, or
  [estimate] tokenizer_command. tokpress writes the text to the command's
  stdin and reads one non-negative integer from stdout. The executable is run
  directly (no shell, no arguments), stderr is discarded, and a failure exits
  1 instead of silently using the heuristic. `--no-tokenizer-command` ignores
  a configured command for one run. Only `count` uses it; trim and serve keep
  the in-process heuristic for speed and safety.
";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Setup(SetupArgs),
    Uninstall(UninstallArgs),
    Doctor(DoctorArgs),
    Install(InstallArgs),
    Wrap(WrapArgs),
    Unwrap(UnwrapArgs),
    Trim(TrimArgs),
    Count(CountArgs),
    Serve(ServeArgs),
    Stats(StatsArgs),
    Calibrate(CalibrateArgs),
    Transparent(TransparentArgs),
    Help,
    Version,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct TrimArgs {
    overrides: TrimOverrides,
    stats: bool,
    record: Option<bool>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct TrimOverrides {
    kind: Option<Kind>,
    strip_ansi: Option<bool>,
    drop_passing_tests: Option<bool>,
    elide_diff_context: Option<bool>,
    drop_std_frames: Option<bool>,
    drop_native_progress: Option<bool>,
    drop_terraform_progress: Option<bool>,
    drop_kubernetes_progress: Option<bool>,
    drop_frontend_progress: Option<bool>,
    drop_ruby_progress: Option<bool>,
    drop_swift_progress: Option<bool>,
    drop_diagnostic_context: Option<bool>,
    collapse_repeats: Option<bool>,
    chars_per_token: Option<usize>,
}

#[derive(Debug, PartialEq, Eq)]
struct CountArgs {
    json: bool,
    chars_per_token: Option<usize>,
    /// Optional local exact-tokenizer executable.
    tokenizer_command: Option<String>,
    /// Explicitly ignore a tokenizer command from the environment or config.
    no_tokenizer_command: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct CalibrateArgs {
    json: bool,
    apply: bool,
    by_profile: bool,
    since: Option<u64>,
    since_text: Option<String>,
    chars_per_token: Option<usize>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct StatsArgs {
    json: bool,
    csv: bool,
    export: Option<String>,
    source: Option<Source>,
    kind: Option<String>,
    /// Relative duration in seconds; converted to an absolute cutoff when read.
    since: Option<u64>,
    /// Original `--since` spelling, kept for human-readable reports.
    since_text: Option<String>,
    path_only: bool,
    chars_per_token: Option<usize>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct PruneArgs {
    enabled: Option<bool>,
    dedup_reads: Option<bool>,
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

#[derive(Debug, Default, PartialEq, Eq)]
struct ServeArgs {
    listen: Option<String>,
    upstream: Option<String>,
    compress: Option<bool>,
    prune: PruneArgs,
    cache: CacheArgs,
    max_body_bytes: Option<usize>,
    stats: Option<bool>,
    record: Option<bool>,
    chars_per_token: Option<usize>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct SetupArgs {
    listen: Option<String>,
    env: Option<bool>,
    tools: Option<bool>,
    start: Option<bool>,
    no_commands: bool,
    transparent: bool,
    undo: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct UninstallArgs {
    stop: Option<bool>,
    no_commands: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct DoctorArgs {
    listen: Option<String>,
    no_commands: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct InstallArgs {
    listen: Option<String>,
    start: Option<bool>,
    no_commands: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct WrapArgs {
    tool: Option<String>,
    listen: Option<String>,
    command: Option<String>,
    start_proxy: Option<bool>,
    args: Vec<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct UnwrapArgs {
    tool: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TransparentAction {
    Enable,
    Disable,
    Status,
    Run,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct TransparentArgs {
    action: Option<TransparentAction>,
    hosts: Vec<String>,
    pinned: Vec<String>,
    port: Option<u16>,
    listen: Option<String>,
    proxy: Option<String>,
    no_commands: bool,
}

/// Environment-variable defaults, read once per command.
#[derive(Debug, Default, PartialEq, Eq)]
struct Env {
    listen: Option<String>,
    upstream: Option<String>,
    compress: Option<bool>,
    max_body_bytes: Option<usize>,
    stats: Option<bool>,
    record: Option<bool>,
    prune: Option<bool>,
    dedup_reads: Option<bool>,
    keep_recent: Option<usize>,
    min_prune_bytes: Option<usize>,
    min_dedup_bytes: Option<usize>,
    max_kept_lines: Option<usize>,
    protect_prefix_messages: Option<usize>,
    respect_cache_control: Option<bool>,
    kind: Option<Kind>,
    strip_ansi: Option<bool>,
    drop_passing_tests: Option<bool>,
    elide_diff_context: Option<bool>,
    drop_std_frames: Option<bool>,
    drop_native_progress: Option<bool>,
    drop_terraform_progress: Option<bool>,
    drop_kubernetes_progress: Option<bool>,
    drop_frontend_progress: Option<bool>,
    drop_ruby_progress: Option<bool>,
    drop_swift_progress: Option<bool>,
    drop_diagnostic_context: Option<bool>,
    collapse_repeats: Option<bool>,
    chars_per_token: Option<usize>,
}

impl Env {
    fn read() -> Result<Self, String> {
        Ok(Self {
            listen: env_string("TOKPRESS_LISTEN"),
            upstream: env_string("TOKPRESS_UPSTREAM"),
            compress: env_flag("TOKPRESS_COMPRESS")?,
            max_body_bytes: env_positive_count("TOKPRESS_MAX_BODY_BYTES")?,
            stats: env_flag("TOKPRESS_STATS")?,
            record: env_flag("TOKPRESS_RECORD_STATS")?,
            prune: env_flag("TOKPRESS_PRUNE")?,
            dedup_reads: env_flag("TOKPRESS_DEDUP_READS")?,
            keep_recent: env_count("TOKPRESS_KEEP_RECENT")?,
            min_prune_bytes: env_positive_count("TOKPRESS_PRUNE_MIN_BYTES")?,
            min_dedup_bytes: env_positive_count("TOKPRESS_DEDUP_MIN_BYTES")?,
            max_kept_lines: env_positive_count("TOKPRESS_MAX_KEPT_LINES")?,
            protect_prefix_messages: env_count("TOKPRESS_PROTECT_PREFIX_MESSAGES")?,
            respect_cache_control: env_flag("TOKPRESS_RESPECT_CACHE_CONTROL")?,
            kind: match env_string("TOKPRESS_KIND") {
                Some(value) => Some(parse_kind(&value)?),
                None => None,
            },
            strip_ansi: env_flag("TOKPRESS_STRIP_ANSI")?,
            drop_passing_tests: env_flag("TOKPRESS_DROP_PASSING_TESTS")?,
            elide_diff_context: env_flag("TOKPRESS_ELIDE_DIFF_CONTEXT")?,
            drop_std_frames: env_flag("TOKPRESS_DROP_STD_FRAMES")?,
            drop_native_progress: env_flag("TOKPRESS_DROP_NATIVE_PROGRESS")?,
            drop_terraform_progress: env_flag("TOKPRESS_DROP_TERRAFORM_PROGRESS")?,
            drop_kubernetes_progress: env_flag("TOKPRESS_DROP_KUBERNETES_PROGRESS")?,
            drop_frontend_progress: env_flag("TOKPRESS_DROP_FRONTEND_PROGRESS")?,
            drop_ruby_progress: env_flag("TOKPRESS_DROP_RUBY_PROGRESS")?,
            drop_swift_progress: env_flag("TOKPRESS_DROP_SWIFT_PROGRESS")?,
            drop_diagnostic_context: env_flag("TOKPRESS_DROP_DIAGNOSTIC_CONTEXT")?,
            collapse_repeats: env_flag("TOKPRESS_COLLAPSE_REPEATS")?,
            chars_per_token: env_chars_per_token()?,
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
struct TrimSettings {
    options: Options,
    stats: bool,
    record: bool,
}

#[derive(Debug, PartialEq, Eq)]
struct ServeSettings {
    listen: String,
    upstream: String,
    routes: Vec<proxy::Route>,
    compress: bool,
    prune: PruneConfig,
    cache: CacheConfig,
    max_body_bytes: usize,
    stats: bool,
    record: bool,
    chars_per_token: usize,
    profiles: std::collections::BTreeMap<String, usize>,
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
    let (config, command_args) = match config_for(args) {
        Ok(result) => result,
        Err(message) => {
            let _ = writeln!(stderr, "error: {message}");
            return 2;
        }
    };
    match parse(&command_args) {
        Ok(Command::Help) => write_text(stdout, &help_text()),
        Ok(Command::Version) => write_text(stdout, &format!("tokpress {VERSION}\n")),
        Ok(Command::Setup(args)) => run_setup(&args, &config, stdout, stderr),
        Ok(Command::Uninstall(args)) => run_uninstall(&args, stdout, stderr),
        Ok(Command::Doctor(args)) => run_doctor(&args, &config, stdout, stderr),
        Ok(Command::Install(args)) => run_install(&args, &config, stdout, stderr),
        Ok(Command::Wrap(args)) => run_wrap(&args, &config, stdout, stderr),
        Ok(Command::Unwrap(args)) => run_unwrap(&args, stdout, stderr),
        Ok(Command::Trim(args)) => run_trim(&args, &config, stdin, stdout, stderr),
        Ok(Command::Count(args)) => run_count(&args, &config, stdin, stdout, stderr),
        Ok(Command::Serve(args)) => run_serve(&args, &config, stderr),
        Ok(Command::Stats(args)) => run_stats(&args, &config, stdout, stderr),
        Ok(Command::Calibrate(calibrate)) => {
            run_calibrate(&calibrate, &config, args, stdout, stderr)
        }
        Ok(Command::Transparent(args)) => run_transparent(&args, stdout, stderr),
        Err(message) => {
            let _ = writeln!(stderr, "error: {message}");
            let _ = writeln!(stderr, "Try 'tokpress --help' for usage.");
            2
        }
    }
}

/// Extract `--config`/`--no-config` and load the selected file.
///
/// Help and version requests never fail because of a broken config file.
fn config_for(args: &[String]) -> Result<(Config, Vec<String>), String> {
    let (path, disabled, rest) = extract_config_arg(args)?;
    if rest
        .iter()
        .any(|arg| matches!(arg.as_str(), "-h" | "--help" | "-V" | "--version"))
    {
        return Ok((Config::default(), rest));
    }
    if disabled {
        return Ok((Config::default(), rest));
    }

    let path = path.or_else(|| env_string("TOKPRESS_CONFIG"));
    let config = if let Some(path) = path {
        let path = config::expand_tilde(&path);
        if path.is_file() {
            config::load(&path)?
        } else if is_calibrate_apply(&rest) {
            // `calibrate --apply` may create a new config file at an explicit
            // path; every other command still reports a missing file loudly.
            Config::default()
        } else {
            return Err(format!(
                "cannot read config {}: file not found",
                path.display()
            ));
        }
    } else if let Some(path) = config::default_path() {
        if path.is_file() {
            config::load(&path)?
        } else {
            Config::default()
        }
    } else {
        Config::default()
    };
    Ok((config, rest))
}

fn is_calibrate_apply(args: &[String]) -> bool {
    args.first().is_some_and(|arg| arg == "calibrate") && args.iter().any(|arg| arg == "--apply")
}

fn extract_config_arg(args: &[String]) -> Result<(Option<String>, bool, Vec<String>), String> {
    let mut path = None;
    let mut disabled = false;
    let mut rest = Vec::with_capacity(args.len());
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--config" {
            i += 1;
            let value = args
                .get(i)
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| "--config requires a value".to_string())?;
            path = Some(value.clone());
        } else if let Some(value) = arg.strip_prefix("--config=") {
            if value.trim().is_empty() {
                return Err("--config requires a value".to_string());
            }
            path = Some(value.to_string());
        } else if arg == "--no-config" {
            disabled = true;
        } else {
            rest.push(arg.clone());
        }
        i += 1;
    }
    if disabled && path.is_some() {
        return Err("--config and --no-config cannot be used together".to_string());
    }
    Ok((path, disabled, rest))
}

fn run_setup<W: Write, E: Write>(
    args: &SetupArgs,
    config: &Config,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    if args.undo {
        return run_uninstall(
            &UninstallArgs {
                stop: Some(true),
                no_commands: args.no_commands,
            },
            stdout,
            stderr,
        );
    }
    let listen = args
        .listen
        .clone()
        .unwrap_or_else(|| config.serve.listen.clone());
    let options = SetupOptions {
        listen: listen.clone(),
        env: args.env.unwrap_or(true),
        tools: args.tools.unwrap_or(true),
        start_service: args.start.unwrap_or(true),
        no_commands: args.no_commands,
    };
    match setup::setup(&options) {
        Ok(outcome) => {
            report_outcome("setup", &outcome, stdout, stderr);
            if args.transparent {
                return enable_transparent_for_setup(&listen, args.no_commands, stdout, stderr);
            }
            0
        }
        Err(message) => {
            let _ = writeln!(stderr, "error: setup failed: {message}");
            1
        }
    }
}

fn enable_transparent_for_setup<W: Write, E: Write>(
    listen: &str,
    no_commands: bool,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    let options = EnableOptions {
        proxy_addr: listen.to_string(),
        no_commands,
        ..EnableOptions::default()
    };
    match transparent::enable(&options) {
        Ok(outcome) => {
            report_transparent_enabled(&outcome, stdout, stderr);
            0
        }
        Err(message) => {
            let _ = writeln!(stderr, "error: transparent setup failed: {message}");
            let _ = writeln!(
                stderr,
                "hint: transparent mode needs permission to edit the hosts file and the trust store; re-run with sudo or use `tokpress transparent enable`."
            );
            1
        }
    }
}

fn run_uninstall<W: Write, E: Write>(args: &UninstallArgs, stdout: &mut W, stderr: &mut E) -> i32 {
    let mut code = 0;
    // Restore hosts and trust entries before setup removes its own state. The
    // generated CA, hosts block and trust certificate all belong to the user,
    // so uninstall must be a complete rollback, not only a service removal.
    match transparent::disable(&DisableOptions {
        state_dir: None,
        no_commands: args.no_commands,
    }) {
        Ok(outcome) => {
            if outcome.was_enabled {
                let _ = writeln!(
                    stdout,
                    "tokpress uninstall: restored transparent mode (hosts file and trust store)"
                );
            }
            for warning in &outcome.warnings {
                let _ = writeln!(stderr, "tokpress uninstall: warning: {warning}");
            }
        }
        Err(message) => {
            let _ = writeln!(
                stderr,
                "error: could not disable transparent mode: {message}"
            );
            code = 1;
        }
    }

    let options = UninstallOptions {
        stop_service: args.stop.unwrap_or(true),
        no_commands: args.no_commands,
    };
    match setup::uninstall(&options) {
        Ok(outcome) => {
            if outcome.was_installed {
                report_outcome("uninstall", &outcome, stdout, stderr);
            } else {
                let _ = writeln!(stdout, "tokpress uninstall: nothing to remove");
            }
            code
        }
        Err(message) => {
            let _ = writeln!(stderr, "error: uninstall failed: {message}");
            1
        }
    }
}

fn run_transparent<W: Write, E: Write>(
    args: &TransparentArgs,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    let Some(action) = args.action else {
        let _ = writeln!(
            stderr,
            "error: transparent requires enable, disable, status or run"
        );
        return 2;
    };
    match action {
        TransparentAction::Enable => {
            let hosts = if args.hosts.is_empty() {
                transparent::DEFAULT_HOSTS
                    .iter()
                    .map(|host| (*host).to_string())
                    .collect()
            } else {
                args.hosts.clone()
            };
            // Pins are safety exclusions, so a user-provided pin extends the
            // built-in list instead of silently dropping known pinned apps.
            let mut pinned: Vec<String> = transparent::DEFAULT_PINNED
                .iter()
                .map(|host| (*host).to_string())
                .collect();
            for host in &args.pinned {
                if !pinned.contains(host) {
                    pinned.push(host.clone());
                }
            }
            let options = EnableOptions {
                hosts,
                pinned,
                port: args.port.unwrap_or(transparent::DEFAULT_PORT),
                proxy_addr: args
                    .proxy
                    .clone()
                    .unwrap_or_else(|| transparent::DEFAULT_PROXY_ADDR.to_string()),
                no_commands: args.no_commands,
                ..EnableOptions::default()
            };
            match transparent::enable(&options) {
                Ok(outcome) => {
                    report_transparent_enabled(&outcome, stdout, stderr);
                    0
                }
                Err(message) => {
                    let _ = writeln!(stderr, "error: transparent enable failed: {message}");
                    let _ = writeln!(
                        stderr,
                        "hint: editing the hosts file and trust store usually needs sudo."
                    );
                    1
                }
            }
        }
        TransparentAction::Disable => {
            match transparent::disable(&DisableOptions {
                state_dir: None,
                no_commands: args.no_commands,
            }) {
                Ok(outcome) => {
                    if outcome.was_enabled {
                        let _ = writeln!(
                            stdout,
                            "tokpress transparent: disabled; hosts file and trust store restored"
                        );
                    } else {
                        let _ = writeln!(stdout, "tokpress transparent: already disabled");
                    }
                    for warning in &outcome.warnings {
                        let _ = writeln!(stderr, "tokpress transparent: warning: {warning}");
                    }
                    0
                }
                Err(message) => {
                    let _ = writeln!(stderr, "error: transparent disable failed: {message}");
                    1
                }
            }
        }
        TransparentAction::Status => match transparent::status(&StatusOptions::default()) {
            Ok(status) => {
                print_transparent_status(&status, stdout);
                0
            }
            Err(message) => {
                let _ = writeln!(stderr, "error: transparent status failed: {message}");
                1
            }
        },
        TransparentAction::Run => {
            let options = RunOptions {
                state_dir: None,
                listen: args.listen.clone(),
                proxy: args.proxy.clone(),
                logger: None,
            };
            match transparent::run(&options) {
                Ok(()) => 0,
                Err(message) => {
                    let _ = writeln!(stderr, "error: transparent run failed: {message}");
                    1
                }
            }
        }
    }
}

fn report_transparent_enabled<W: Write, E: Write>(
    outcome: &transparent::EnableOutcome,
    stdout: &mut W,
    stderr: &mut E,
) {
    if outcome.was_enabled {
        let _ = writeln!(
            stdout,
            "tokpress transparent: re-enabled (previous setup replaced)"
        );
    } else {
        let _ = writeln!(stdout, "tokpress transparent: enabled");
    }
    let _ = writeln!(
        stdout,
        "tokpress transparent: intercepting {} host(s): {}",
        outcome.hosts.len(),
        outcome.hosts.join(", ")
    );
    if !outcome.pinned.is_empty() {
        let _ = writeln!(
            stdout,
            "tokpress transparent: pinned apps skipped (use `tokpress wrap`): {}",
            outcome.pinned.join(", ")
        );
    }
    let _ = writeln!(
        stdout,
        "tokpress transparent: hosts file: {}",
        outcome.hosts_file
    );
    let _ = writeln!(
        stdout,
        "tokpress transparent: trust store certificate: {}",
        outcome.trust_file
    );
    let _ = writeln!(
        stdout,
        "tokpress transparent: CA certificate: {}",
        outcome.ca_cert
    );
    let _ = writeln!(
        stdout,
        "tokpress transparent: TLS port {} -> local proxy http://{}",
        outcome.port, outcome.proxy_addr
    );
    let _ = writeln!(
        stdout,
        "tokpress transparent: next: run `tokpress serve` (or start the service), then `tokpress transparent run`; restart a running proxy after adding hosts."
    );
    for warning in &outcome.warnings {
        let _ = writeln!(stderr, "tokpress transparent: warning: {warning}");
    }
}

fn print_transparent_status<W: Write>(status: &transparent::TransparentStatus, stdout: &mut W) {
    if !status.enabled {
        let _ = writeln!(
            stdout,
            "tokpress transparent: disabled (state: {})",
            status.state_dir
        );
        return;
    }
    let _ = writeln!(stdout, "tokpress transparent: enabled");
    let _ = writeln!(
        stdout,
        "  hosts: {}",
        if status.hosts.is_empty() {
            "(none)".to_string()
        } else {
            status.hosts.join(", ")
        }
    );
    let _ = writeln!(
        stdout,
        "  pinned (never intercepted): {}",
        if status.pinned.is_empty() {
            "(none)".to_string()
        } else {
            status.pinned.join(", ")
        }
    );
    let _ = writeln!(
        stdout,
        "  TLS port {} -> local proxy http://{}",
        status.port, status.proxy_addr
    );
    let _ = writeln!(stdout, "  hosts file: {}", status.hosts_file);
    let _ = writeln!(stdout, "  trust store certificate: {}", status.trust_file);
    let _ = writeln!(stdout, "  CA certificate: {}", status.ca_cert);
    let _ = writeln!(stdout, "  state: {}", status.state_dir);
}

fn run_doctor<W: Write, E: Write>(
    args: &DoctorArgs,
    config: &Config,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    let listen = args
        .listen
        .clone()
        .unwrap_or_else(|| config.serve.listen.clone());
    match setup::doctor(&listen, args.no_commands) {
        Ok(report) => write_text(stdout, &report),
        Err(message) => {
            let _ = writeln!(stderr, "error: doctor failed: {message}");
            1
        }
    }
}

fn run_install<W: Write, E: Write>(
    args: &InstallArgs,
    config: &Config,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    let listen = args
        .listen
        .clone()
        .unwrap_or_else(|| config.serve.listen.clone());
    match setup::install_service(&listen, args.start.unwrap_or(true), args.no_commands) {
        Ok(outcome) => {
            report_outcome("install", &outcome, stdout, stderr);
            0
        }
        Err(message) => {
            let _ = writeln!(stderr, "error: install failed: {message}");
            1
        }
    }
}

fn run_wrap<W: Write, E: Write>(
    args: &WrapArgs,
    config: &Config,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    let Some(name) = args.tool.as_deref() else {
        let _ = writeln!(stderr, "error: wrap requires a tool name");
        return 2;
    };
    let Some(tool) = Tool::parse(name) else {
        let _ = writeln!(
            stderr,
            "error: unknown tool `{name}` for wrap (supported: {})",
            wrap::supported_tools_text()
        );
        let _ = writeln!(
            stderr,
            "hint: Cursor cannot be launched from a terminal; `tokpress wrap cursor` prints its base URLs."
        );
        return 2;
    };
    let listen = args
        .listen
        .clone()
        .unwrap_or_else(|| config.serve.listen.clone());
    let options = WrapOptions {
        listen,
        command: args.command.clone(),
        args: args.args.clone(),
        start_proxy: args.start_proxy.unwrap_or(true),
    };
    match wrap::wrap(tool, &options, stdout, stderr) {
        Ok(outcome) => outcome.exit_code,
        Err(message) => {
            let _ = writeln!(stderr, "error: wrap failed: {message}");
            1
        }
    }
}

fn run_unwrap<W: Write, E: Write>(args: &UnwrapArgs, stdout: &mut W, stderr: &mut E) -> i32 {
    let Some(name) = args.tool.as_deref() else {
        let _ = writeln!(stderr, "error: unwrap requires a tool name");
        return 2;
    };
    let Some(tool) = Tool::parse(name) else {
        let _ = writeln!(
            stderr,
            "error: unknown tool `{name}` for unwrap (supported: {})",
            wrap::supported_tools_text()
        );
        let _ = writeln!(
            stderr,
            "hint: Cursor cannot be launched from a terminal; `tokpress wrap cursor` prints its base URLs."
        );
        return 2;
    };
    match wrap::unwrap(tool, stdout, stderr) {
        Ok(()) => 0,
        Err(message) => {
            let _ = writeln!(stderr, "error: unwrap failed: {message}");
            1
        }
    }
}

fn report_outcome<W: Write, E: Write>(
    verb: &str,
    outcome: &setup::SetupOutcome,
    stdout: &mut W,
    stderr: &mut E,
) {
    if outcome.changed.is_empty() {
        let _ = writeln!(
            stdout,
            "tokpress {verb}: already up to date (nothing changed)"
        );
    } else {
        let action = if verb == "uninstall" {
            "restored"
        } else {
            "wrote"
        };
        for path in &outcome.changed {
            let _ = writeln!(stdout, "tokpress {verb}: {action} {path}");
        }
    }
    for warning in &outcome.warnings {
        let _ = writeln!(stderr, "tokpress {verb}: warning: {warning}");
    }
    if verb == "setup" || verb == "install" {
        let _ = writeln!(
            stdout,
            "tokpress {verb}: done. Run `tokpress doctor` to check; open a new shell for env vars."
        );
    }
}

fn run_trim<R: Read, W: Write, E: Write>(
    args: &TrimArgs,
    config: &Config,
    stdin: &mut R,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    let env = match Env::read() {
        Ok(env) => env,
        Err(message) => {
            let _ = writeln!(stderr, "error: {message}");
            return 2;
        }
    };
    let settings = resolve_trim(args, config, &env);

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

    let outcome = compress::compress(input, &settings.options);
    if stdout.write_all(outcome.text.as_bytes()).is_err() {
        return 1;
    }

    let divisor = settings.options.chars_per_token;
    let before = tokens::measure_with(input, divisor);
    let after = tokens::measure_with(&outcome.text, divisor);
    if settings.stats {
        let _ = writeln!(
            stderr,
            "tokpress: kind={} tokens {} -> {} ({:.1}% saved), bytes {} -> {}",
            outcome.kind.as_str(),
            before.tokens,
            after.tokens,
            stats::percent(before.tokens.saturating_sub(after.tokens), before.tokens),
            before.bytes,
            after.bytes
        );
    }
    if settings.record {
        let entry = StatsEntry::new(
            Source::Trim,
            outcome.kind.as_str(),
            before.tokens,
            after.tokens,
            before.bytes,
            after.bytes,
        )
        .with_divisor(divisor);
        record_entry(config, entry, stderr);
    }
    0
}

fn record_entry<E: Write>(config: &Config, entry: StatsEntry, stderr: &mut E) {
    match stats::resolve_path(config.stats.path.as_deref()) {
        Some(path) => {
            // Measurement must never break a filter run.
            let _ = StatsStore::new(path).record(&entry);
        }
        None => {
            let _ = writeln!(
                stderr,
                "tokpress: stats recording skipped (set TOKPRESS_STATS_PATH or [stats] path)"
            );
        }
    }
}

fn run_count<R: Read, W: Write, E: Write>(
    args: &CountArgs,
    config: &Config,
    stdin: &mut R,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    let divisor = match resolve_chars_per_token(args.chars_per_token, config, stderr) {
        Some(value) => value,
        None => return 2,
    };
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

    let command = if args.no_tokenizer_command {
        None
    } else {
        args.tokenizer_command
            .clone()
            .or_else(|| env_string("TOKPRESS_TOKENIZER_COMMAND"))
            .or_else(|| config.estimate.tokenizer_command.clone())
    };

    let mut estimate = tokens::measure_with(text, divisor);
    let tokenizer = match command {
        Some(program) => match tokenizer::count(&program, text) {
            Ok(tokens) => {
                estimate.tokens = tokens;
                "command"
            }
            Err(error) => {
                let _ = writeln!(stderr, "error: {error}");
                return 1;
            }
        },
        None => "heuristic",
    };

    let result = if args.json {
        writeln!(
            stdout,
            "{{\"tokens\":{},\"chars\":{},\"bytes\":{},\"lines\":{},\"chars_per_token\":{},\"tokenizer\":\"{}\"}}",
            estimate.tokens, estimate.chars, estimate.bytes, estimate.lines, divisor, tokenizer
        )
    } else {
        writeln!(stdout, "{}", estimate.tokens)
    };
    match result {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

fn run_serve<E: Write>(args: &ServeArgs, config: &Config, stderr: &mut E) -> i32 {
    let env = match Env::read() {
        Ok(env) => env,
        Err(message) => {
            let _ = writeln!(stderr, "error: {message}");
            return 2;
        }
    };
    let settings = resolve_serve(args, config, &env);

    let store = if settings.record {
        match stats::resolve_path(config.stats.path.as_deref()) {
            Some(path) => Some(StatsStore::new(path)),
            None => {
                let _ = writeln!(
                    stderr,
                    "tokpress: stats recording disabled (set TOKPRESS_STATS_PATH or [stats] path)"
                );
                None
            }
        }
    } else {
        None
    };

    let proxy_config = ProxyConfig {
        listen: settings.listen,
        upstream: settings.upstream.clone(),
        routes: settings.routes,
        host_routes: transparent_host_routes(),
        compress: settings.compress,
        prune: settings.prune,
        cache: settings.cache,
        max_body_bytes: settings.max_body_bytes,
        max_concurrent_requests: proxy::DEFAULT_MAX_CONCURRENT_REQUESTS,
        chars_per_token: settings.chars_per_token,
        profiles: settings.profiles.clone(),
        stats: settings.stats,
        stats_store: store.clone(),
        logger: None,
    };

    let proxy = match Proxy::bind(proxy_config) {
        Ok(proxy) => proxy,
        Err(error) => {
            let _ = writeln!(stderr, "error: {error}");
            return 1;
        }
    };

    let address = proxy.local_addr();
    let _ = writeln!(stderr, "tokpress {VERSION}: listening on http://{address}");
    if !address.ip().is_loopback() {
        let _ = writeln!(
            stderr,
            "tokpress: warning: listening on a non-loopback address ({address}). The proxy has no authentication and forwards your clients' API keys; anyone who can reach this port can use it. Prefer 127.0.0.1."
        );
    }
    let _ = writeln!(
        stderr,
        "tokpress: upstream {} (compression {}, pruning {}, read dedup {}, cache prefix {}, cache_control {}, estimate {} chars/token)",
        proxy::display_url(&settings.upstream),
        if settings.compress { "on" } else { "off" },
        if settings.prune.enabled { "on" } else { "off" },
        if settings.prune.dedup_reads { "on" } else { "off" },
        settings.cache.protect_prefix_messages,
        if settings.cache.respect_cache_control {
            "respected"
        } else {
            "ignored"
        },
        settings.chars_per_token
    );
    let _ = writeln!(
        stderr,
        "tokpress: client base URLs: OpenAI http://{address}/v1; Anthropic http://{address} (keys forwarded, never logged)"
    );
    if let Some(store) = &store {
        let _ = writeln!(
            stderr,
            "tokpress: stats recording to {}",
            store.path().display()
        );
    }
    let _ = stderr.flush();

    match proxy.run() {
        Ok(()) => 0,
        Err(error) => {
            let _ = writeln!(stderr, "error: proxy stopped: {error}");
            1
        }
    }
}

/// Host-based upstream routes used by transparent mode.
///
/// The built-in AI hosts are always routable by their original `Host` header,
/// so a service started before `setup --transparent` still works. When
/// transparent state is enabled, its (possibly custom) host list replaces the
/// defaults.
fn transparent_host_routes() -> Vec<proxy::Route> {
    let hosts = match transparent::status(&StatusOptions::default()) {
        Ok(status) if status.enabled => status.hosts,
        _ => transparent::DEFAULT_HOSTS
            .iter()
            .map(|host| (*host).to_string())
            .collect(),
    };
    hosts
        .into_iter()
        .map(|host| proxy::Route::new(host.clone(), format!("https://{host}")))
        .collect()
}

fn run_stats<W: Write, E: Write>(
    args: &StatsArgs,
    config: &Config,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    let current_divisor = match resolve_chars_per_token(args.chars_per_token, config, stderr) {
        Some(value) => value,
        None => return 2,
    };
    let Some(path) = stats::resolve_path(config.stats.path.as_deref()) else {
        let _ = writeln!(
            stderr,
            "error: cannot determine a stats path (set TOKPRESS_STATS_PATH or [stats] path)"
        );
        return 1;
    };
    if args.path_only {
        return write_text(stdout, &format!("{}\n", path.display()));
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let filter = StatsFilter {
        source: args.source,
        kind: args.kind.clone(),
        since: args.since.map(|window| stats::cutoff(now, window)),
    };
    let outcome = match StatsStore::new(&path).read_filtered(&filter) {
        Ok(outcome) => outcome,
        Err(error) => {
            let _ = writeln!(stderr, "error: failed to read {}: {error}", path.display());
            return 1;
        }
    };
    if args.json {
        return write_text(
            stdout,
            &format!(
                "{}\n",
                outcome
                    .summary
                    .to_json_filtered(&path, &filter, outcome.filtered)
            ),
        );
    }
    if args.csv {
        return write_text(stdout, &csv_text(&outcome.entries));
    }
    if let Some(export) = &args.export {
        return export_csv(export, &outcome.entries, stderr);
    }

    let summary = &outcome.summary;
    let mut report = String::new();
    report.push_str("tokpress stats\n");
    report.push_str(&format!("store: {}\n", path.display()));
    let mut conditions = Vec::new();
    if let Some(source) = filter.source {
        conditions.push(format!("source={}", source.as_str()));
    }
    if let Some(kind) = &filter.kind {
        conditions.push(format!("kind={kind}"));
    }
    if let Some(window) = &args.since_text {
        conditions.push(format!("since={window}"));
    }
    if !conditions.is_empty() {
        report.push_str(&format!("filters: {}\n", conditions.join(" ")));
    }
    if summary.totals.requests == 0 {
        report.push_str(if filter.is_active() {
            "no matching requests recorded\n"
        } else {
            "no requests recorded yet\n"
        });
    } else {
        report.push_str(&format!(
            "requests: {} (trim {}, proxy {})\n",
            summary.totals.requests, summary.trim.requests, summary.proxy.requests
        ));
        report.push_str(&format!(
            "tokens: {} -> {} ({} saved, {:.1}%)\n",
            summary.totals.before_tokens,
            summary.totals.after_tokens,
            summary.totals.saved_tokens(),
            stats::percent(summary.totals.saved_tokens(), summary.totals.before_tokens)
        ));
        report.push_str(&format!(
            "bytes: {} -> {} ({} saved, {:.1}%)\n",
            summary.totals.before_bytes,
            summary.totals.after_bytes,
            summary.totals.saved_bytes(),
            stats::percent(summary.totals.saved_bytes(), summary.totals.before_bytes)
        ));
        if summary.totals.usage_requests > 0 {
            report.push_str(&format!(
                "provider usage: {} request(s), input {} tokens, output {}, cached {}\n",
                summary.totals.usage_requests,
                summary.totals.usage_input_tokens,
                summary.totals.usage_output_tokens,
                summary.totals.usage_cached_input_tokens
            ));
            if summary.totals.usage_input_tokens > 0 && summary.totals.usage_estimated_tokens > 0 {
                report.push_str(&format!(
                    "calibration: estimate {} vs actual input {} tokens ({:.2}x actual/estimate)\n",
                    summary.totals.usage_estimated_tokens,
                    summary.totals.usage_input_tokens,
                    summary.totals.actual_to_estimate_ratio()
                ));
                if let Some(suggested) = summary.totals.suggested_chars_per_token() {
                    report.push_str(&format!(
                        "suggested chars/token: {} (currently {}); run `tokpress calibrate --apply` to use it\n",
                        suggested, current_divisor
                    ));
                }
            }
        }
        if summary.totals.tool_outputs > 0
            || summary.totals.pruned_results > 0
            || summary.totals.deduped_reads > 0
        {
            report.push_str(&format!(
                "edits: {} tool output(s) compressed, {} result(s) pruned, {} read(s) deduped\n",
                summary.totals.tool_outputs,
                summary.totals.pruned_results,
                summary.totals.deduped_reads
            ));
        }
        if !summary.by_kind.is_empty() {
            report.push_str("by kind:\n");
            for item in &summary.by_kind {
                report.push_str(&format!(
                    "  {:<24} {:>5} request(s)  {} -> {} tokens ({:.1}%)\n",
                    item.kind,
                    item.totals.requests,
                    item.totals.before_tokens,
                    item.totals.after_tokens,
                    stats::percent(item.totals.saved_tokens(), item.totals.before_tokens)
                ));
            }
        }
        if !summary.by_profile.is_empty() {
            report.push_str("by profile:\n");
            for item in &summary.by_profile {
                report.push_str(&format!(
                    "  {:<32} {:>5} request(s)  {} -> {} tokens",
                    item.profile,
                    item.totals.requests,
                    item.totals.before_tokens,
                    item.totals.after_tokens
                ));
                if let Some(suggested) = item.totals.suggested_chars_per_token() {
                    report.push_str(&format!(
                        "  ({} provider request(s), suggested {suggested} chars/token)",
                        item.totals.usage_requests
                    ));
                }
                report.push('\n');
            }
        }
    }
    if outcome.filtered > 0 {
        report.push_str(&format!(
            "filtered: {} line(s) excluded\n",
            outcome.filtered
        ));
    }
    if summary.skipped > 0 {
        report.push_str(&format!("skipped: {} malformed line(s)\n", summary.skipped));
    }
    write_text(stdout, &report)
}

fn run_calibrate<W: Write, E: Write>(
    args: &CalibrateArgs,
    config: &Config,
    raw_args: &[String],
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    let current = match resolve_chars_per_token(args.chars_per_token, config, stderr) {
        Some(value) => value,
        None => return 2,
    };
    let Some(store_path) = stats::resolve_path(config.stats.path.as_deref()) else {
        let _ = writeln!(
            stderr,
            "error: cannot determine a stats path (set TOKPRESS_STATS_PATH or [stats] path)"
        );
        return 1;
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let filter = StatsFilter {
        source: None,
        kind: None,
        since: args.since.map(|window| stats::cutoff(now, window)),
    };
    let outcome = match StatsStore::new(&store_path).read_filtered(&filter) {
        Ok(outcome) => outcome,
        Err(error) => {
            let _ = writeln!(
                stderr,
                "error: failed to read {}: {error}",
                store_path.display()
            );
            return 1;
        }
    };
    if args.by_profile {
        return run_calibrate_profiles(
            args,
            config,
            raw_args,
            &store_path,
            &outcome,
            current,
            stdout,
            stderr,
        );
    }

    let totals = &outcome.summary.totals;
    let suggested = totals.suggested_chars_per_token();

    let Some(suggested) = suggested else {
        if args.json {
            let value = serde_json::json!({
                "path": store_path.display().to_string(),
                "requests": totals.usage_requests,
                "input_tokens": totals.usage_input_tokens,
                "estimated_input_tokens": totals.usage_estimated_tokens,
                "actual_to_estimate_ratio": totals.actual_to_estimate_ratio(),
                "current_chars_per_token": current,
                "suggested_chars_per_token": serde_json::Value::Null,
                "applied": false,
                "changed": false,
                "config_path": serde_json::Value::Null,
            });
            let _ = writeln!(stdout, "{value}");
        } else {
            let _ = writeln!(
                stderr,
                "error: no provider-reported usage recorded; run `tokpress serve --record` and route requests through the proxy first"
            );
        }
        return 1;
    };

    let mut changed = false;
    let mut config_path = None;
    if args.apply {
        let path = match resolve_config_write_path(raw_args) {
            Ok(path) => path,
            Err(message) => {
                let _ = writeln!(stderr, "error: {message}");
                return 1;
            }
        };
        match config::write_chars_per_token(&path, suggested) {
            Ok(was_changed) => {
                changed = was_changed;
                config_path = Some(path);
            }
            Err(message) => {
                let _ = writeln!(stderr, "error: {message}");
                return 1;
            }
        }
    }

    if args.json {
        let value = serde_json::json!({
            "path": store_path.display().to_string(),
            "requests": totals.usage_requests,
            "input_tokens": totals.usage_input_tokens,
            "estimated_input_tokens": totals.usage_estimated_tokens,
            "actual_to_estimate_ratio": totals.actual_to_estimate_ratio(),
            "current_chars_per_token": current,
            "suggested_chars_per_token": suggested,
            "applied": args.apply,
            "changed": changed,
            "config_path": config_path.as_ref().map(|path| path.display().to_string()),
        });
        return write_text(stdout, &format!("{value}\n"));
    }

    let mut report = String::new();
    report.push_str("tokpress calibrate\n");
    report.push_str(&format!("store: {}\n", store_path.display()));
    if let Some(window) = &args.since_text {
        report.push_str(&format!("since: {window}\n"));
    }
    report.push_str(&format!(
        "provider usage: {} request(s), input {} tokens, estimate {}\n",
        totals.usage_requests, totals.usage_input_tokens, totals.usage_estimated_tokens
    ));
    report.push_str(&format!(
        "ratio: {:.2}x actual/estimate\n",
        totals.actual_to_estimate_ratio()
    ));
    report.push_str(&format!("current: {current} chars/token\n"));
    report.push_str(&format!("suggested: {suggested} chars/token\n"));
    if args.apply {
        let path = config_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        if changed {
            report.push_str(&format!(
                "wrote [estimate] chars_per_token = {suggested} to {path}\n"
            ));
        } else {
            report.push_str(&format!(
                "config already matches ({suggested} chars/token) at {path}\n"
            ));
        }
    } else {
        report.push_str("apply with: tokpress calibrate --apply\n");
    }
    if outcome.filtered > 0 {
        report.push_str(&format!(
            "filtered: {} line(s) excluded\n",
            outcome.filtered
        ));
    }
    write_text(stdout, &report)
}

#[allow(clippy::too_many_arguments)]
fn run_calibrate_profiles<W: Write, E: Write>(
    args: &CalibrateArgs,
    config: &Config,
    raw_args: &[String],
    store_path: &std::path::Path,
    outcome: &stats::ReadOutcome,
    global_current: usize,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    let mut suggestions = std::collections::BTreeMap::new();
    for item in &outcome.summary.by_profile {
        if let Some(suggested) = item.totals.suggested_chars_per_token() {
            suggestions.insert(item.profile.clone(), suggested);
        }
    }

    if suggestions.is_empty() {
        if args.json {
            let value = serde_json::json!({
                "path": store_path.display().to_string(),
                "current_chars_per_token": global_current,
                "profiles": [],
                "applied": false,
                "changed": false,
                "config_path": serde_json::Value::Null,
            });
            let _ = writeln!(stdout, "{value}");
        } else {
            let _ = writeln!(
                stderr,
                "error: no provider-reported usage recorded per profile; run `tokpress serve --record` and route requests through the proxy first"
            );
        }
        return 1;
    }

    let current_for = |provider: &str, model: Option<&str>| {
        args.chars_per_token
            .unwrap_or_else(|| config.estimate.divisor_for(Some(provider), model))
    };

    let mut changed = false;
    let mut config_path = None;
    if args.apply {
        let path = match resolve_config_write_path(raw_args) {
            Ok(path) => path,
            Err(message) => {
                let _ = writeln!(stderr, "error: {message}");
                return 1;
            }
        };
        match config::write_profile_divisors(&path, &suggestions) {
            Ok(was_changed) => {
                changed = was_changed;
                config_path = Some(path);
            }
            Err(message) => {
                let _ = writeln!(stderr, "error: {message}");
                return 1;
            }
        }
    }

    if args.json {
        let profiles: Vec<serde_json::Value> = outcome
            .summary
            .by_profile
            .iter()
            .filter_map(|item| {
                let suggested = item.totals.suggested_chars_per_token()?;
                Some(serde_json::json!({
                    "profile": item.profile,
                    "provider": item.provider,
                    "model": item.model,
                    "requests": item.totals.usage_requests,
                    "input_tokens": item.totals.usage_input_tokens,
                    "estimated_input_tokens": item.totals.usage_estimated_tokens,
                    "actual_to_estimate_ratio": item.totals.actual_to_estimate_ratio(),
                    "current_chars_per_token": current_for(&item.provider, item.model.as_deref()),
                    "suggested_chars_per_token": suggested,
                }))
            })
            .collect();
        let value = serde_json::json!({
            "path": store_path.display().to_string(),
            "current_chars_per_token": global_current,
            "profiles": profiles,
            "applied": args.apply,
            "changed": changed,
            "config_path": config_path.as_ref().map(|path| path.display().to_string()),
        });
        return write_text(stdout, &format!("{value}\n"));
    }

    let mut report = String::new();
    report.push_str("tokpress calibrate (by profile)\n");
    report.push_str(&format!("store: {}\n", store_path.display()));
    if let Some(window) = &args.since_text {
        report.push_str(&format!("since: {window}\n"));
    }
    for item in &outcome.summary.by_profile {
        let Some(suggested) = item.totals.suggested_chars_per_token() else {
            continue;
        };
        let current = current_for(&item.provider, item.model.as_deref());
        report.push_str(&format!("profile: {}\n", item.profile));
        report.push_str(&format!(
            "  provider usage: {} request(s), input {} tokens, estimate {}\n",
            item.totals.usage_requests,
            item.totals.usage_input_tokens,
            item.totals.usage_estimated_tokens
        ));
        report.push_str(&format!(
            "  ratio: {:.2}x actual/estimate\n",
            item.totals.actual_to_estimate_ratio()
        ));
        report.push_str(&format!("  current: {current} chars/token\n"));
        report.push_str(&format!("  suggested: {suggested} chars/token\n"));
    }
    if args.apply {
        let path = config_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        if changed {
            report.push_str(&format!(
                "wrote {} [estimate.profiles] entr{} to {path}\n",
                suggestions.len(),
                if suggestions.len() == 1 { "y" } else { "ies" }
            ));
        } else {
            report.push_str(&format!(
                "config already matches all {} profile(s) at {path}\n",
                suggestions.len()
            ));
        }
    } else {
        report.push_str("apply with: tokpress calibrate --by-profile --apply\n");
    }
    if outcome.filtered > 0 {
        report.push_str(&format!(
            "filtered: {} line(s) excluded\n",
            outcome.filtered
        ));
    }
    write_text(stdout, &report)
}

fn resolve_config_write_path(args: &[String]) -> Result<PathBuf, String> {
    let (path, disabled, _) = extract_config_arg(args)?;
    if disabled {
        return Err("--apply cannot be used with --no-config".to_string());
    }
    let path = path.or_else(|| env_string("TOKPRESS_CONFIG"));
    match path {
        Some(path) => Ok(config::expand_tilde(&path)),
        None => config::default_path().ok_or_else(|| {
            "cannot determine a config path (set TOKPRESS_CONFIG or HOME)".to_string()
        }),
    }
}

/// Resolve the estimator divisor from CLI, env and config, printing a clear
/// error and returning `None` when the value is invalid.
fn resolve_chars_per_token<E: Write>(
    cli: Option<usize>,
    config: &Config,
    stderr: &mut E,
) -> Option<usize> {
    if let Some(value) = cli {
        return Some(value);
    }
    match env_chars_per_token() {
        Ok(Some(value)) => Some(value),
        Ok(None) => Some(config.estimate.chars_per_token),
        Err(message) => {
            let _ = writeln!(stderr, "error: {message}");
            None
        }
    }
}

fn csv_text(entries: &[StatsEntry]) -> String {
    let mut text = format!("{}\n", StatsEntry::CSV_HEADER);
    for entry in entries {
        text.push_str(&entry.to_csv());
        text.push('\n');
    }
    text
}

fn export_csv<E: Write>(path: &str, entries: &[StatsEntry], stderr: &mut E) -> i32 {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = match options.open(path) {
        Ok(file) => file,
        Err(error) => {
            let _ = writeln!(stderr, "error: failed to write {path}: {error}");
            return 1;
        }
    };
    if writeln!(file, "{}", StatsEntry::CSV_HEADER).is_err() {
        let _ = writeln!(stderr, "error: failed to write {path}");
        return 1;
    }
    for entry in entries {
        if writeln!(file, "{}", entry.to_csv()).is_err() {
            let _ = writeln!(stderr, "error: failed to write {path}");
            return 1;
        }
    }
    let _ = writeln!(
        stderr,
        "tokpress: exported {} entry/entries to {path}",
        entries.len()
    );
    0
}

fn resolve_trim(args: &TrimArgs, config: &Config, env: &Env) -> TrimSettings {
    let defaults = &config.trim;
    let overrides = &args.overrides;
    let options = Options {
        kind: overrides.kind.or(env.kind).unwrap_or(defaults.kind),
        strip_ansi: overrides
            .strip_ansi
            .or(env.strip_ansi)
            .unwrap_or(defaults.strip_ansi),
        drop_passing_tests: overrides
            .drop_passing_tests
            .or(env.drop_passing_tests)
            .unwrap_or(defaults.drop_passing_tests),
        elide_diff_context: overrides
            .elide_diff_context
            .or(env.elide_diff_context)
            .unwrap_or(defaults.elide_diff_context),
        drop_std_frames: overrides
            .drop_std_frames
            .or(env.drop_std_frames)
            .unwrap_or(defaults.drop_std_frames),
        drop_native_progress: overrides
            .drop_native_progress
            .or(env.drop_native_progress)
            .unwrap_or(defaults.drop_native_progress),
        drop_terraform_progress: overrides
            .drop_terraform_progress
            .or(env.drop_terraform_progress)
            .unwrap_or(defaults.drop_terraform_progress),
        drop_kubernetes_progress: overrides
            .drop_kubernetes_progress
            .or(env.drop_kubernetes_progress)
            .unwrap_or(defaults.drop_kubernetes_progress),
        drop_frontend_progress: overrides
            .drop_frontend_progress
            .or(env.drop_frontend_progress)
            .unwrap_or(defaults.drop_frontend_progress),
        drop_ruby_progress: overrides
            .drop_ruby_progress
            .or(env.drop_ruby_progress)
            .unwrap_or(defaults.drop_ruby_progress),
        drop_swift_progress: overrides
            .drop_swift_progress
            .or(env.drop_swift_progress)
            .unwrap_or(defaults.drop_swift_progress),
        drop_diagnostic_context: overrides
            .drop_diagnostic_context
            .or(env.drop_diagnostic_context)
            .unwrap_or(defaults.drop_diagnostic_context),
        collapse_repeats: overrides
            .collapse_repeats
            .or(env.collapse_repeats)
            .unwrap_or(defaults.collapse_repeats),
        chars_per_token: overrides
            .chars_per_token
            .or(env.chars_per_token)
            .unwrap_or(config.estimate.chars_per_token),
    };
    let stats = args.stats;
    let record = args
        .record
        .or(env.record)
        .unwrap_or(config.stats.record.unwrap_or(false));
    TrimSettings {
        options,
        stats,
        record,
    }
}

fn resolve_serve(args: &ServeArgs, config: &Config, env: &Env) -> ServeSettings {
    let defaults = &config.serve;
    let listen = args
        .listen
        .clone()
        .or_else(|| env.listen.clone())
        .unwrap_or_else(|| defaults.listen.clone());
    let upstream = args
        .upstream
        .clone()
        .or_else(|| env.upstream.clone())
        .unwrap_or_else(|| defaults.upstream.clone());
    let compress = args.compress.or(env.compress).unwrap_or(defaults.compress);
    let max_body_bytes = args
        .max_body_bytes
        .or(env.max_body_bytes)
        .unwrap_or(defaults.max_body_bytes);
    let stats = args.stats.or(env.stats).unwrap_or(defaults.stats);
    let record = args
        .record
        .or(env.record)
        .unwrap_or(config.stats.record.unwrap_or(false));
    let chars_per_token = args
        .chars_per_token
        .or(env.chars_per_token)
        .unwrap_or(config.estimate.chars_per_token);
    let prune = PruneConfig {
        enabled: args
            .prune
            .enabled
            .or(env.prune)
            .unwrap_or(defaults.prune.enabled),
        dedup_reads: args
            .prune
            .dedup_reads
            .or(env.dedup_reads)
            .unwrap_or(defaults.prune.dedup_reads),
        keep_recent_results: args
            .prune
            .keep_recent
            .or(env.keep_recent)
            .unwrap_or(defaults.prune.keep_recent_results),
        min_prune_bytes: args
            .prune
            .min_prune_bytes
            .or(env.min_prune_bytes)
            .unwrap_or(defaults.prune.min_prune_bytes),
        min_dedup_bytes: args
            .prune
            .min_dedup_bytes
            .or(env.min_dedup_bytes)
            .unwrap_or(defaults.prune.min_dedup_bytes),
        max_kept_lines: args
            .prune
            .max_kept_lines
            .or(env.max_kept_lines)
            .unwrap_or(defaults.prune.max_kept_lines),
        chars_per_token,
    };
    let cache = CacheConfig {
        protect_prefix_messages: args
            .cache
            .protect_prefix_messages
            .or(env.protect_prefix_messages)
            .unwrap_or(defaults.cache.protect_prefix_messages),
        respect_cache_control: args
            .cache
            .respect_cache_control
            .or(env.respect_cache_control)
            .unwrap_or(defaults.cache.respect_cache_control),
    };
    ServeSettings {
        listen,
        upstream,
        routes: defaults.routes.clone(),
        compress,
        prune,
        cache,
        max_body_bytes,
        stats,
        record,
        chars_per_token,
        profiles: config.estimate.profiles.clone(),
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
        "stats" => parse_stats(&args[1..]),
        "calibrate" => parse_calibrate(&args[1..]),
        "setup" => parse_setup(&args[1..]),
        "uninstall" | "remove" => parse_uninstall(&args[1..]),
        "doctor" => parse_doctor(&args[1..]),
        "install" => parse_install(&args[1..]),
        "wrap" => parse_wrap(&args[1..]),
        "unwrap" => parse_unwrap(&args[1..]),
        "transparent" => parse_transparent(&args[1..]),
        other => Err(format!("unknown command `{other}`")),
    }
}

fn parse_trim(args: &[String]) -> Result<Command, String> {
    let mut overrides = TrimOverrides::default();
    let mut stats = false;
    let mut record = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "--stats" => stats = true,
            "--record" => record = Some(true),
            "--no-record" => record = Some(false),
            "--strip-ansi" => overrides.strip_ansi = Some(true),
            "--no-ansi" => overrides.strip_ansi = Some(false),
            "--drop-passing-tests" => overrides.drop_passing_tests = Some(true),
            "--no-drop-passing-tests" => overrides.drop_passing_tests = Some(false),
            "--elide-diff-context" => overrides.elide_diff_context = Some(true),
            "--no-elide-diff-context" => overrides.elide_diff_context = Some(false),
            "--drop-std-frames" => overrides.drop_std_frames = Some(true),
            "--no-drop-std-frames" => overrides.drop_std_frames = Some(false),
            "--drop-native-progress" => overrides.drop_native_progress = Some(true),
            "--no-drop-native-progress" => overrides.drop_native_progress = Some(false),
            "--drop-terraform-progress" => overrides.drop_terraform_progress = Some(true),
            "--no-drop-terraform-progress" => overrides.drop_terraform_progress = Some(false),
            "--drop-kubernetes-progress" => overrides.drop_kubernetes_progress = Some(true),
            "--no-drop-kubernetes-progress" => overrides.drop_kubernetes_progress = Some(false),
            "--drop-frontend-progress" => overrides.drop_frontend_progress = Some(true),
            "--no-drop-frontend-progress" => overrides.drop_frontend_progress = Some(false),
            "--drop-ruby-progress" => overrides.drop_ruby_progress = Some(true),
            "--no-drop-ruby-progress" => overrides.drop_ruby_progress = Some(false),
            "--drop-swift-progress" => overrides.drop_swift_progress = Some(true),
            "--no-drop-swift-progress" => overrides.drop_swift_progress = Some(false),
            "--drop-diagnostic-context" => overrides.drop_diagnostic_context = Some(true),
            "--no-drop-diagnostic-context" => overrides.drop_diagnostic_context = Some(false),
            "--collapse-repeats" => overrides.collapse_repeats = Some(true),
            "--no-collapse-repeats" => overrides.collapse_repeats = Some(false),
            "--kind" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "--kind requires a value".to_string())?;
                overrides.kind = Some(parse_kind(value)?);
            }
            arg if arg.starts_with("--kind=") => {
                overrides.kind = Some(parse_kind(&arg["--kind=".len()..])?);
            }
            "--chars-per-token" => {
                i += 1;
                overrides.chars_per_token = Some(tokens::parse_chars_per_token(option_value(
                    args,
                    i,
                    "--chars-per-token",
                )?)?);
            }
            arg if arg.starts_with("--chars-per-token=") => {
                overrides.chars_per_token = Some(tokens::parse_chars_per_token(
                    &arg["--chars-per-token=".len()..],
                )?);
            }
            other => return Err(format!("unknown option `{other}` for trim")),
        }
        i += 1;
    }
    Ok(Command::Trim(TrimArgs {
        overrides,
        stats,
        record,
    }))
}

fn parse_count(args: &[String]) -> Result<Command, String> {
    let mut json = false;
    let mut chars_per_token = None;
    let mut tokenizer_command = None;
    let mut no_tokenizer_command = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Ok(Command::Help),
            "--json" => json = true,
            "--no-tokenizer-command" => no_tokenizer_command = true,
            "--chars-per-token" => {
                i += 1;
                chars_per_token = Some(tokens::parse_chars_per_token(option_value(
                    args,
                    i,
                    "--chars-per-token",
                )?)?);
            }
            "--tokenizer-command" => {
                i += 1;
                tokenizer_command = Some(non_empty_command(option_value(
                    args,
                    i,
                    "--tokenizer-command",
                )?)?);
            }
            _ if arg.starts_with("--chars-per-token=") => {
                chars_per_token = Some(tokens::parse_chars_per_token(
                    &arg["--chars-per-token=".len()..],
                )?);
            }
            _ if arg.starts_with("--tokenizer-command=") => {
                tokenizer_command = Some(non_empty_command(&arg["--tokenizer-command=".len()..])?);
            }
            other => return Err(format!("unknown option `{other}` for count")),
        }
        i += 1;
    }
    if tokenizer_command.is_some() && no_tokenizer_command {
        return Err(
            "--tokenizer-command and --no-tokenizer-command cannot be combined".to_string(),
        );
    }
    Ok(Command::Count(CountArgs {
        json,
        chars_per_token,
        tokenizer_command,
        no_tokenizer_command,
    }))
}

fn non_empty_command(raw: &str) -> Result<String, String> {
    let value = raw.trim();
    if value.is_empty() {
        return Err("tokenizer command must not be empty".to_string());
    }
    Ok(value.to_string())
}

fn parse_stats(args: &[String]) -> Result<Command, String> {
    let mut report = StatsArgs::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Ok(Command::Help),
            "--json" => report.json = true,
            "--csv" => report.csv = true,
            "--path" => report.path_only = true,
            "--source" => {
                i += 1;
                report.source = Some(parse_source(option_value(args, i, "--source")?)?);
            }
            "--kind" => {
                i += 1;
                report.kind = Some(option_value(args, i, "--kind")?.to_string());
            }
            "--since" => {
                i += 1;
                let value = option_value(args, i, "--since")?;
                report.since = Some(stats::parse_duration(value)?);
                report.since_text = Some(value.to_string());
            }
            "--export" => {
                i += 1;
                report.export = Some(option_value(args, i, "--export")?.to_string());
            }
            "--chars-per-token" => {
                i += 1;
                report.chars_per_token = Some(tokens::parse_chars_per_token(option_value(
                    args,
                    i,
                    "--chars-per-token",
                )?)?);
            }
            _ if arg.starts_with("--source=") => {
                report.source = Some(parse_source(&arg["--source=".len()..])?);
            }
            _ if arg.starts_with("--kind=") => {
                report.kind = Some(arg["--kind=".len()..].to_string());
            }
            _ if arg.starts_with("--since=") => {
                let value = &arg["--since=".len()..];
                report.since = Some(stats::parse_duration(value)?);
                report.since_text = Some(value.to_string());
            }
            _ if arg.starts_with("--export=") => {
                report.export = Some(arg["--export=".len()..].to_string());
            }
            _ if arg.starts_with("--chars-per-token=") => {
                report.chars_per_token = Some(tokens::parse_chars_per_token(
                    &arg["--chars-per-token=".len()..],
                )?);
            }
            other => return Err(format!("unknown option `{other}` for stats")),
        }
        i += 1;
    }
    if report.json && report.csv {
        return Err("--json and --csv cannot be combined for stats".to_string());
    }
    if report.export.is_some() && (report.json || report.csv) {
        return Err("--export cannot be combined with --json or --csv".to_string());
    }
    Ok(Command::Stats(report))
}

fn parse_calibrate(args: &[String]) -> Result<Command, String> {
    let mut parsed = CalibrateArgs::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Ok(Command::Help),
            "--json" => parsed.json = true,
            "--apply" => parsed.apply = true,
            "--by-profile" | "--profiles" => parsed.by_profile = true,
            "--since" => {
                i += 1;
                let value = option_value(args, i, "--since")?;
                parsed.since = Some(stats::parse_duration(value)?);
                parsed.since_text = Some(value.to_string());
            }
            "--chars-per-token" => {
                i += 1;
                parsed.chars_per_token = Some(tokens::parse_chars_per_token(option_value(
                    args,
                    i,
                    "--chars-per-token",
                )?)?);
            }
            _ if arg.starts_with("--since=") => {
                let value = &arg["--since=".len()..];
                parsed.since = Some(stats::parse_duration(value)?);
                parsed.since_text = Some(value.to_string());
            }
            _ if arg.starts_with("--chars-per-token=") => {
                parsed.chars_per_token = Some(tokens::parse_chars_per_token(
                    &arg["--chars-per-token=".len()..],
                )?);
            }
            other => return Err(format!("unknown option `{other}` for calibrate")),
        }
        i += 1;
    }
    Ok(Command::Calibrate(parsed))
}

fn parse_source(value: &str) -> Result<Source, String> {
    Source::parse(value)
        .ok_or_else(|| format!("unknown stats source `{value}` (expected trim or proxy)"))
}

fn parse_setup(args: &[String]) -> Result<Command, String> {
    let mut parsed = SetupArgs::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Ok(Command::Help),
            "--undo" => parsed.undo = true,
            "--no-env" => parsed.env = Some(false),
            "--env" => parsed.env = Some(true),
            "--no-tools" => parsed.tools = Some(false),
            "--tools" => parsed.tools = Some(true),
            "--no-start" => parsed.start = Some(false),
            "--start" => parsed.start = Some(true),
            "--no-commands" => parsed.no_commands = true,
            "--transparent" => parsed.transparent = true,
            "--no-transparent" => parsed.transparent = false,
            "--listen" => {
                i += 1;
                parsed.listen = Some(option_value(args, i, "--listen")?.to_string());
            }
            _ if arg.starts_with("--listen=") => {
                parsed.listen = Some(arg["--listen=".len()..].to_string());
            }
            other => return Err(format!("unknown option `{other}` for setup")),
        }
        i += 1;
    }
    Ok(Command::Setup(parsed))
}

fn parse_uninstall(args: &[String]) -> Result<Command, String> {
    let mut parsed = UninstallArgs::default();
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "--no-stop" => parsed.stop = Some(false),
            "--stop" => parsed.stop = Some(true),
            "--no-commands" => parsed.no_commands = true,
            other => return Err(format!("unknown option `{other}` for uninstall")),
        }
    }
    Ok(Command::Uninstall(parsed))
}

fn parse_doctor(args: &[String]) -> Result<Command, String> {
    let mut parsed = DoctorArgs::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Ok(Command::Help),
            "--no-commands" => parsed.no_commands = true,
            "--listen" => {
                i += 1;
                parsed.listen = Some(option_value(args, i, "--listen")?.to_string());
            }
            _ if arg.starts_with("--listen=") => {
                parsed.listen = Some(arg["--listen=".len()..].to_string());
            }
            other => return Err(format!("unknown option `{other}` for doctor")),
        }
        i += 1;
    }
    Ok(Command::Doctor(parsed))
}

fn parse_install(args: &[String]) -> Result<Command, String> {
    let mut parsed = InstallArgs::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Ok(Command::Help),
            "--no-start" => parsed.start = Some(false),
            "--start" => parsed.start = Some(true),
            "--no-commands" => parsed.no_commands = true,
            "--listen" => {
                i += 1;
                parsed.listen = Some(option_value(args, i, "--listen")?.to_string());
            }
            _ if arg.starts_with("--listen=") => {
                parsed.listen = Some(arg["--listen=".len()..].to_string());
            }
            other => return Err(format!("unknown option `{other}` for install")),
        }
        i += 1;
    }
    Ok(Command::Install(parsed))
}

fn parse_unwrap(args: &[String]) -> Result<Command, String> {
    let mut parsed = UnwrapArgs::default();
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            other if other.starts_with('-') => {
                return Err(format!("unknown option `{other}` for unwrap"));
            }
            other => {
                if parsed.tool.is_some() {
                    return Err(format!(
                        "unwrap accepts one tool name, unexpected `{other}`"
                    ));
                }
                parsed.tool = Some(other.to_string());
            }
        }
    }
    Ok(Command::Unwrap(parsed))
}

fn parse_transparent(args: &[String]) -> Result<Command, String> {
    let Some(first) = args.first() else {
        return Err(
            "transparent requires a subcommand: enable, disable, status or run".to_string(),
        );
    };
    if matches!(first.as_str(), "-h" | "--help") {
        return Ok(Command::Help);
    }
    let action = match first.as_str() {
        "enable" => TransparentAction::Enable,
        "disable" => TransparentAction::Disable,
        "status" => TransparentAction::Status,
        "run" => TransparentAction::Run,
        other => {
            return Err(format!(
                "unknown transparent command `{other}` (expected enable, disable, status or run)"
            ))
        }
    };
    let mut parsed = TransparentArgs {
        action: Some(action),
        ..TransparentArgs::default()
    };
    let mut i = 1;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Ok(Command::Help),
            "--no-commands" => parsed.no_commands = true,
            "--host" => {
                i += 1;
                parsed
                    .hosts
                    .push(option_value(args, i, "--host")?.to_string());
            }
            "--pin" => {
                i += 1;
                parsed
                    .pinned
                    .push(option_value(args, i, "--pin")?.to_string());
            }
            "--port" => {
                i += 1;
                parsed.port = Some(parse_port(option_value(args, i, "--port")?)?);
            }
            "--listen" => {
                i += 1;
                parsed.listen = Some(option_value(args, i, "--listen")?.to_string());
            }
            "--proxy" => {
                i += 1;
                parsed.proxy = Some(option_value(args, i, "--proxy")?.to_string());
            }
            _ if arg.starts_with("--host=") => {
                parsed.hosts.push(arg["--host=".len()..].to_string())
            }
            _ if arg.starts_with("--pin=") => parsed.pinned.push(arg["--pin=".len()..].to_string()),
            _ if arg.starts_with("--port=") => {
                parsed.port = Some(parse_port(&arg["--port=".len()..])?);
            }
            _ if arg.starts_with("--listen=") => {
                parsed.listen = Some(arg["--listen=".len()..].to_string());
            }
            _ if arg.starts_with("--proxy=") => {
                parsed.proxy = Some(arg["--proxy=".len()..].to_string());
            }
            other => return Err(format!("unknown option `{other}` for transparent {first}")),
        }
        i += 1;
    }
    match action {
        TransparentAction::Enable => {
            if parsed.listen.is_some() {
                return Err("--listen is only valid for `transparent run`".to_string());
            }
        }
        TransparentAction::Disable => {
            if !parsed.hosts.is_empty()
                || !parsed.pinned.is_empty()
                || parsed.port.is_some()
                || parsed.listen.is_some()
                || parsed.proxy.is_some()
            {
                return Err("transparent disable only accepts --no-commands".to_string());
            }
        }
        TransparentAction::Status => {
            if parsed.no_commands
                || !parsed.hosts.is_empty()
                || !parsed.pinned.is_empty()
                || parsed.port.is_some()
                || parsed.listen.is_some()
                || parsed.proxy.is_some()
            {
                return Err("transparent status accepts no options".to_string());
            }
        }
        TransparentAction::Run => {
            if parsed.no_commands
                || !parsed.hosts.is_empty()
                || !parsed.pinned.is_empty()
                || parsed.port.is_some()
            {
                return Err("transparent run only accepts --listen and --proxy".to_string());
            }
        }
    }
    Ok(Command::Transparent(parsed))
}

fn parse_port(value: &str) -> Result<u16, String> {
    let port = value
        .trim()
        .parse::<u16>()
        .map_err(|_| format!("invalid --port `{value}` (expected 1-65535)"))?;
    if port == 0 {
        return Err("invalid --port `0` (expected 1-65535)".to_string());
    }
    Ok(port)
}

fn parse_wrap(args: &[String]) -> Result<Command, String> {
    let mut parsed = WrapArgs::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Ok(Command::Help),
            "--" => {
                parsed.args.extend(args[i + 1..].iter().cloned());
                break;
            }
            "--no-start-proxy" => parsed.start_proxy = Some(false),
            "--start-proxy" => parsed.start_proxy = Some(true),
            "--listen" => {
                i += 1;
                parsed.listen = Some(option_value(args, i, "--listen")?.to_string());
            }
            "--command" => {
                i += 1;
                parsed.command = Some(option_value(args, i, "--command")?.to_string());
            }
            _ if arg.starts_with("--listen=") => {
                parsed.listen = Some(arg["--listen=".len()..].to_string());
            }
            _ if arg.starts_with("--command=") => {
                parsed.command = Some(arg["--command=".len()..].to_string());
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option `{other}` for wrap"));
            }
            other => {
                if parsed.tool.is_some() {
                    return Err(format!(
                        "wrap accepts one tool name; put tool arguments after `--` (unexpected `{other}`)"
                    ));
                }
                parsed.tool = Some(other.to_string());
            }
        }
        i += 1;
    }
    if parsed.tool.is_none() {
        return Err(format!(
            "wrap requires a tool name (supported: {})",
            wrap::supported_tools_text()
        ));
    }
    Ok(Command::Wrap(parsed))
}

fn parse_serve(args: &[String]) -> Result<Command, String> {
    let mut listen = None;
    let mut upstream = None;
    let mut compress = None;
    let mut prune = PruneArgs::default();
    let mut cache = CacheArgs::default();
    let mut max_body_bytes = None;
    let mut stats = None;
    let mut record = None;
    let mut chars_per_token = None;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Ok(Command::Help),
            "--compress" => compress = Some(true),
            "--no-compress" => compress = Some(false),
            "--stats" => stats = Some(true),
            "--no-stats" => stats = Some(false),
            "--record" => record = Some(true),
            "--no-record" => record = Some(false),
            "--prune" => prune.enabled = Some(true),
            "--no-prune" => prune.enabled = Some(false),
            "--dedup-reads" => prune.dedup_reads = Some(true),
            "--no-dedup-reads" => prune.dedup_reads = Some(false),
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
            "--chars-per-token" => {
                i += 1;
                chars_per_token = Some(tokens::parse_chars_per_token(option_value(
                    args,
                    i,
                    "--chars-per-token",
                )?)?);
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
            _ if arg.starts_with("--chars-per-token=") => {
                chars_per_token = Some(tokens::parse_chars_per_token(
                    &arg["--chars-per-token=".len()..],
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
        record,
        chars_per_token,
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

fn env_string(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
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

fn env_positive_count(name: &str) -> Result<Option<usize>, String> {
    match env_count(name)? {
        Some(0) => Err(format!("invalid {name} (expected a positive integer)")),
        value => Ok(value),
    }
}

fn env_chars_per_token() -> Result<Option<usize>, String> {
    match env_string("TOKPRESS_CHARS_PER_TOKEN") {
        Some(value) => tokens::parse_chars_per_token(&value)
            .map(Some)
            .map_err(|error| format!("invalid TOKPRESS_CHARS_PER_TOKEN `{value}`: {error}")),
        None => Ok(None),
    }
}

fn parse_kind(value: &str) -> Result<Kind, String> {
    Kind::parse(value).ok_or_else(|| {
        format!(
            "unknown kind `{value}` (expected auto, cargo, test, search, install, container, build, native, terraform, kubernetes, frontend, ruby, swift, diagnostics, diff, json, stacktrace or log)"
        )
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
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_CSV: AtomicUsize = AtomicUsize::new(0);

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    fn execute(items: &[&str], input: &[u8]) -> (i32, Vec<u8>, Vec<u8>) {
        let mut all = Vec::new();
        let has_config = items.iter().any(|item| {
            *item == "--config" || *item == "--no-config" || item.starts_with("--config=")
        });
        if !has_config {
            all.push("--no-config".to_string());
        }
        all.extend(items.iter().map(|item| (*item).to_string()));
        let mut stdin = Cursor::new(input.to_vec());
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = run(&all, &mut stdin, &mut stdout, &mut stderr);
        (code, stdout, stderr)
    }

    #[test]
    fn parses_trim_defaults() {
        assert_eq!(
            parse(&args(&["trim"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides::default(),
                stats: false,
                record: None,
            }))
        );
    }

    #[test]
    fn parses_the_chars_per_token_option_in_both_forms() {
        let trim = Ok(Command::Trim(TrimArgs {
            overrides: TrimOverrides {
                chars_per_token: Some(8),
                ..TrimOverrides::default()
            },
            stats: false,
            record: None,
        }));
        assert_eq!(parse(&args(&["trim", "--chars-per-token", "8"])), trim);
        assert_eq!(parse(&args(&["trim", "--chars-per-token=8"])), trim);
        assert!(parse(&args(&["trim", "--chars-per-token", "0"])).is_err());
        assert!(parse(&args(&["trim", "--chars-per-token", "17"])).is_err());
        assert!(parse(&args(&["trim", "--chars-per-token", "x"])).is_err());
        assert!(parse(&args(&["trim", "--chars-per-token"])).is_err());

        let count = Ok(Command::Count(CountArgs {
            json: true,
            chars_per_token: Some(2),
            tokenizer_command: None,
            no_tokenizer_command: false,
        }));
        assert_eq!(
            parse(&args(&["count", "--json", "--chars-per-token", "2"])),
            count
        );
        assert_eq!(
            parse(&args(&["count", "--json", "--chars-per-token=2"])),
            count
        );

        let exact = Ok(Command::Count(CountArgs {
            json: false,
            chars_per_token: None,
            tokenizer_command: Some("/bin/count-tokens".to_string()),
            no_tokenizer_command: false,
        }));
        assert_eq!(
            parse(&args(&[
                "count",
                "--tokenizer-command",
                "/bin/count-tokens"
            ])),
            exact
        );
        assert_eq!(
            parse(&args(&["count", "--tokenizer-command=/bin/count-tokens"])),
            exact
        );
        assert_eq!(
            parse(&args(&["count", "--no-tokenizer-command"])),
            Ok(Command::Count(CountArgs {
                json: false,
                chars_per_token: None,
                tokenizer_command: None,
                no_tokenizer_command: true,
            }))
        );
        assert!(parse(&args(&["count", "--tokenizer-command", " "])).is_err());
        assert!(parse(&args(&[
            "count",
            "--tokenizer-command",
            "/bin/count-tokens",
            "--no-tokenizer-command"
        ]))
        .is_err());

        let stats = Ok(Command::Stats(StatsArgs {
            chars_per_token: Some(3),
            ..StatsArgs::default()
        }));
        assert_eq!(parse(&args(&["stats", "--chars-per-token", "3"])), stats);
        assert_eq!(parse(&args(&["stats", "--chars-per-token=3"])), stats);

        let serve = Ok(Command::Serve(ServeArgs {
            chars_per_token: Some(6),
            ..ServeArgs::default()
        }));
        assert_eq!(parse(&args(&["serve", "--chars-per-token", "6"])), serve);
        assert_eq!(parse(&args(&["serve", "--chars-per-token=6"])), serve);
    }

    #[test]
    fn parses_calibrate_options_in_both_forms() {
        let expected = Ok(Command::Calibrate(CalibrateArgs {
            json: true,
            apply: true,
            by_profile: false,
            since: Some(3600),
            since_text: Some("1h".to_string()),
            chars_per_token: Some(5),
        }));
        assert_eq!(
            parse(&args(&[
                "calibrate",
                "--json",
                "--apply",
                "--since",
                "1h",
                "--chars-per-token",
                "5",
            ])),
            expected
        );
        assert_eq!(
            parse(&args(&[
                "calibrate",
                "--json",
                "--apply",
                "--since=1h",
                "--chars-per-token=5",
            ])),
            expected
        );
        assert_eq!(
            parse(&args(&["calibrate", "--by-profile", "--apply"])),
            Ok(Command::Calibrate(CalibrateArgs {
                apply: true,
                by_profile: true,
                ..CalibrateArgs::default()
            }))
        );
        assert_eq!(
            parse(&args(&["calibrate", "--profiles"])),
            Ok(Command::Calibrate(CalibrateArgs {
                by_profile: true,
                ..CalibrateArgs::default()
            }))
        );
        assert!(parse(&args(&["calibrate", "--since", "1x"])).is_err());
        assert!(parse(&args(&["calibrate", "--chars-per-token", "99"])).is_err());
        assert!(parse(&args(&["calibrate", "--unknown"])).is_err());
    }

    #[test]
    fn parses_trim_options_in_both_kind_forms() {
        let expected = Ok(Command::Trim(TrimArgs {
            overrides: TrimOverrides {
                kind: Some(Kind::Diff),
                strip_ansi: Some(false),
                ..TrimOverrides::default()
            },
            stats: true,
            record: None,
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
    fn parses_the_test_runner_kind() {
        assert_eq!(
            parse(&args(&["trim", "--kind", "test"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    kind: Some(Kind::Test),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
        assert_eq!(
            parse(&args(&["trim", "--kind=test"])),
            parse(&args(&["trim", "--kind", "test"]))
        );
    }

    #[test]
    fn parses_the_search_kind() {
        assert_eq!(
            parse(&args(&["trim", "--kind", "search"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    kind: Some(Kind::Search),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
        assert_eq!(
            parse(&args(&["trim", "--kind=search"])),
            parse(&args(&["trim", "--kind", "search"]))
        );
    }

    #[test]
    fn parses_the_install_kind() {
        assert_eq!(
            parse(&args(&["trim", "--kind", "install"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    kind: Some(Kind::Install),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
        assert_eq!(
            parse(&args(&["trim", "--kind=install"])),
            parse(&args(&["trim", "--kind", "install"]))
        );
    }

    #[test]
    fn parses_the_container_kind() {
        assert_eq!(
            parse(&args(&["trim", "--kind", "container"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    kind: Some(Kind::Container),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
        assert_eq!(
            parse(&args(&["trim", "--kind=container"])),
            parse(&args(&["trim", "--kind", "container"]))
        );
    }

    #[test]
    fn parses_the_build_kind() {
        assert_eq!(
            parse(&args(&["trim", "--kind", "build"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    kind: Some(Kind::Build),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
        assert_eq!(
            parse(&args(&["trim", "--kind=build"])),
            parse(&args(&["trim", "--kind", "build"]))
        );
    }

    #[test]
    fn parses_the_native_kind_and_opt_out() {
        assert_eq!(
            parse(&args(&["trim", "--kind", "native"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    kind: Some(Kind::Native),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
        assert_eq!(
            parse(&args(&["trim", "--kind=native"])),
            parse(&args(&["trim", "--kind", "native"]))
        );
        assert_eq!(
            parse(&args(&["trim", "--no-drop-native-progress"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    drop_native_progress: Some(false),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
    }

    #[test]
    fn parses_the_terraform_kind_and_opt_out() {
        assert_eq!(
            parse(&args(&["trim", "--kind", "terraform"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    kind: Some(Kind::Terraform),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
        assert_eq!(
            parse(&args(&["trim", "--kind=terraform"])),
            parse(&args(&["trim", "--kind", "terraform"]))
        );
        assert_eq!(
            parse(&args(&["trim", "--no-drop-terraform-progress"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    drop_terraform_progress: Some(false),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
    }

    #[test]
    fn parses_the_kubernetes_kind_and_opt_out() {
        assert_eq!(
            parse(&args(&["trim", "--kind", "kubernetes"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    kind: Some(Kind::Kubernetes),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
        assert_eq!(
            parse(&args(&["trim", "--kind=kubernetes"])),
            parse(&args(&["trim", "--kind", "kubernetes"]))
        );
        assert_eq!(
            parse(&args(&["trim", "--no-drop-kubernetes-progress"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    drop_kubernetes_progress: Some(false),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
        assert_eq!(
            parse(&args(&["trim", "--drop-kubernetes-progress"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    drop_kubernetes_progress: Some(true),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
    }

    #[test]
    fn parses_the_frontend_kind_and_opt_out() {
        assert_eq!(
            parse(&args(&["trim", "--kind", "frontend"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    kind: Some(Kind::Frontend),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
        assert_eq!(
            parse(&args(&["trim", "--kind=frontend"])),
            parse(&args(&["trim", "--kind", "frontend"]))
        );
        assert_eq!(
            parse(&args(&["trim", "--no-drop-frontend-progress"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    drop_frontend_progress: Some(false),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
        assert_eq!(
            parse(&args(&["trim", "--drop-frontend-progress"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    drop_frontend_progress: Some(true),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
    }

    #[test]
    fn parses_the_ruby_kind_and_opt_out() {
        assert_eq!(
            parse(&args(&["trim", "--kind", "ruby"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    kind: Some(Kind::Ruby),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
        assert_eq!(
            parse(&args(&["trim", "--kind=ruby"])),
            parse(&args(&["trim", "--kind", "ruby"]))
        );
        assert_eq!(
            parse(&args(&["trim", "--no-drop-ruby-progress"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    drop_ruby_progress: Some(false),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
        assert_eq!(
            parse(&args(&["trim", "--drop-ruby-progress"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    drop_ruby_progress: Some(true),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
    }

    #[test]
    fn parses_the_swift_kind_and_opt_out() {
        assert_eq!(
            parse(&args(&["trim", "--kind", "swift"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    kind: Some(Kind::Swift),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
        assert_eq!(
            parse(&args(&["trim", "--kind=swift"])),
            parse(&args(&["trim", "--kind", "swift"]))
        );
        assert_eq!(
            parse(&args(&["trim", "--no-drop-swift-progress"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    drop_swift_progress: Some(false),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
        assert_eq!(
            parse(&args(&["trim", "--drop-swift-progress"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    drop_swift_progress: Some(true),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
    }

    #[test]
    fn parses_the_diagnostics_kind_and_opt_out() {
        assert_eq!(
            parse(&args(&["trim", "--kind", "diagnostics"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    kind: Some(Kind::Diagnostics),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
        assert_eq!(
            parse(&args(&["trim", "--kind=diagnostics"])),
            parse(&args(&["trim", "--kind", "diagnostics"]))
        );
        assert_eq!(
            parse(&args(&["trim", "--no-drop-diagnostic-context"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    drop_diagnostic_context: Some(false),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
    }

    #[test]
    fn parses_wrap_tool_options_and_passthrough_args() {
        assert_eq!(
            parse(&args(&[
                "wrap",
                "claude",
                "--listen",
                "127.0.0.1:9999",
                "--command",
                "/tmp/fake-claude",
                "--no-start-proxy",
                "--",
                "--model",
                "fast"
            ])),
            Ok(Command::Wrap(WrapArgs {
                tool: Some("claude".to_string()),
                listen: Some("127.0.0.1:9999".to_string()),
                command: Some("/tmp/fake-claude".to_string()),
                start_proxy: Some(false),
                args: args(&["--model", "fast"]),
            }))
        );
        assert_eq!(
            parse(&args(&["wrap", "opencode", "--listen=127.0.0.1:8788"])),
            Ok(Command::Wrap(WrapArgs {
                tool: Some("opencode".to_string()),
                listen: Some("127.0.0.1:8788".to_string()),
                ..WrapArgs::default()
            }))
        );
    }

    #[test]
    fn wrap_and_unwrap_reject_missing_or_extra_arguments() {
        assert!(parse(&args(&["wrap"])).is_err());
        assert!(parse(&args(&["wrap", "claude", "extra"])).is_err());
        assert!(parse(&args(&["wrap", "claude", "--bogus"])).is_err());
        let (code, _, err) = execute(&["unwrap"], b"");
        assert_eq!(code, 2);
        assert!(String::from_utf8_lossy(&err).contains("requires a tool name"));
        assert_eq!(
            parse(&args(&["unwrap", "codex"])),
            Ok(Command::Unwrap(UnwrapArgs {
                tool: Some("codex".to_string()),
            }))
        );
        assert!(parse(&args(&["unwrap", "codex", "goose"])).is_err());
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
                overrides: TrimOverrides {
                    drop_passing_tests: Some(false),
                    elide_diff_context: Some(false),
                    drop_std_frames: Some(false),
                    collapse_repeats: Some(false),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );

        let positive = parse(&args(&[
            "trim",
            "--strip-ansi",
            "--drop-passing-tests",
            "--elide-diff-context",
            "--drop-std-frames",
            "--collapse-repeats",
        ]));
        assert_eq!(
            positive,
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides {
                    strip_ansi: Some(true),
                    drop_passing_tests: Some(true),
                    elide_diff_context: Some(true),
                    drop_std_frames: Some(true),
                    collapse_repeats: Some(true),
                    ..TrimOverrides::default()
                },
                stats: false,
                record: None,
            }))
        );
    }

    #[test]
    fn parses_record_flags() {
        assert_eq!(
            parse(&args(&["trim", "--record"])),
            Ok(Command::Trim(TrimArgs {
                overrides: TrimOverrides::default(),
                stats: false,
                record: Some(true),
            }))
        );
        assert_eq!(
            parse(&args(&["serve", "--no-record"])),
            Ok(Command::Serve(ServeArgs {
                record: Some(false),
                ..ServeArgs::default()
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
        assert!(parse(&args(&["stats", "--wat"])).is_err());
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
            compress: Some(false),
            prune: PruneArgs::default(),
            cache: CacheArgs::default(),
            max_body_bytes: Some(1024),
            stats: Some(true),
            record: None,
            chars_per_token: None,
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
            Ok(Command::Serve(ServeArgs::default()))
        );
    }

    #[test]
    fn parses_pruning_options_in_both_forms() {
        let expected = Ok(Command::Serve(ServeArgs {
            prune: PruneArgs {
                enabled: Some(true),
                dedup_reads: Some(true),
                keep_recent: Some(3),
                min_prune_bytes: Some(512),
                min_dedup_bytes: Some(128),
                max_kept_lines: Some(16),
            },
            ..ServeArgs::default()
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
        assert_eq!(
            parse(&args(&["serve", "--no-prune", "--no-dedup-reads"])),
            Ok(Command::Serve(ServeArgs {
                prune: PruneArgs {
                    enabled: Some(false),
                    dedup_reads: Some(false),
                    ..PruneArgs::default()
                },
                ..ServeArgs::default()
            }))
        );
    }

    #[test]
    fn parses_cache_options_in_both_forms() {
        let expected = Ok(Command::Serve(ServeArgs {
            cache: CacheArgs {
                protect_prefix_messages: Some(4),
                respect_cache_control: Some(false),
            },
            ..ServeArgs::default()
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
    }

    #[test]
    fn parses_stats_options() {
        assert_eq!(
            parse(&args(&["stats"])),
            Ok(Command::Stats(StatsArgs::default()))
        );
        assert_eq!(
            parse(&args(&["stats", "--json", "--path"])),
            Ok(Command::Stats(StatsArgs {
                json: true,
                path_only: true,
                ..StatsArgs::default()
            }))
        );
    }

    #[test]
    fn parses_stats_filters_and_export_in_both_forms() {
        let expected = Ok(Command::Stats(StatsArgs {
            source: Some(Source::Proxy),
            kind: Some("/v1/messages".to_string()),
            since: Some(600),
            since_text: Some("10m".to_string()),
            export: Some("/tmp/out.csv".to_string()),
            ..StatsArgs::default()
        }));
        assert_eq!(
            parse(&args(&[
                "stats",
                "--source",
                "proxy",
                "--kind",
                "/v1/messages",
                "--since",
                "10m",
                "--export",
                "/tmp/out.csv",
            ])),
            expected
        );
        assert_eq!(
            parse(&args(&[
                "stats",
                "--source=proxy",
                "--kind=/v1/messages",
                "--since=10m",
                "--export=/tmp/out.csv",
            ])),
            expected
        );
    }

    #[test]
    fn rejects_invalid_and_conflicting_stats_options() {
        assert!(parse(&args(&["stats", "--source", "other"])).is_err());
        assert!(parse(&args(&["stats", "--source"])).is_err());
        assert!(parse(&args(&["stats", "--kind"])).is_err());
        assert!(parse(&args(&["stats", "--since"])).is_err());
        assert!(parse(&args(&["stats", "--since", "1x"])).is_err());
        assert!(parse(&args(&["stats", "--export"])).is_err());
        assert!(parse(&args(&["stats", "--json", "--csv"])).is_err());
        assert!(parse(&args(&["stats", "--json", "--export", "/tmp/a"])).is_err());
        assert!(parse(&args(&["stats", "--csv", "--export", "/tmp/a"])).is_err());
    }

    #[test]
    fn csv_text_and_export_are_secret_free() {
        let dir = std::env::temp_dir().join(format!(
            "tokpress-cli-csv-unit-{}-{}",
            std::process::id(),
            NEXT_CSV.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("out.csv");
        let text = path.display().to_string();
        let entry =
            StatsEntry::new(Source::Proxy, "/v1/messages", 40, 20, 160, 80).with_timestamp(1234);

        let printed = csv_text(std::slice::from_ref(&entry));
        assert!(printed.starts_with(&format!("{}\n", StatsEntry::CSV_HEADER)));
        assert!(printed.contains("1234,proxy,/v1/messages,40,20,160,80,0,0,0,,,,,\n"));
        assert!(!printed.contains("Authorization"));
        assert!(!printed.contains("sk-test"));

        let mut stderr = Vec::new();
        assert_eq!(export_csv(&text, &[entry], &mut stderr), 0);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), printed);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(std::fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        }
        assert!(String::from_utf8_lossy(&stderr).contains("exported 1 entry"));

        let mut failure = Vec::new();
        assert_eq!(export_csv(&dir.display().to_string(), &[], &mut failure), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cli_beats_env_beats_config() {
        let mut config = Config::default();
        config.trim.kind = Kind::Json;
        config.trim.strip_ansi = false;
        config.serve.listen = "127.0.0.1:1111".to_string();
        config.serve.prune.enabled = false;
        config.serve.stats = false;

        let env = Env {
            kind: Some(Kind::Cargo),
            strip_ansi: Some(true),
            listen: Some("127.0.0.1:2222".to_string()),
            prune: Some(true),
            stats: Some(true),
            ..Env::default()
        };

        // CLI wins.
        let trim = TrimArgs {
            overrides: TrimOverrides {
                kind: Some(Kind::Diff),
                ..TrimOverrides::default()
            },
            ..TrimArgs::default()
        };
        let settings = resolve_trim(&trim, &config, &env);
        assert_eq!(settings.options.kind, Kind::Diff);
        assert!(settings.options.strip_ansi);
        assert!(!settings.record);

        let serve = ServeArgs {
            listen: Some("127.0.0.1:3333".to_string()),
            prune: PruneArgs {
                enabled: Some(false),
                ..PruneArgs::default()
            },
            ..ServeArgs::default()
        };
        let settings = resolve_serve(&serve, &config, &env);
        assert_eq!(settings.listen, "127.0.0.1:3333");
        assert!(!settings.prune.enabled);
        assert!(settings.stats);

        // Env wins over config when the CLI is silent.
        let settings = resolve_trim(&TrimArgs::default(), &config, &env);
        assert_eq!(settings.options.kind, Kind::Cargo);
        let settings = resolve_serve(&ServeArgs::default(), &config, &env);
        assert_eq!(settings.listen, "127.0.0.1:2222");
        assert!(settings.prune.enabled);
        assert!(settings.stats);

        // Config wins over defaults when neither CLI nor env is set.
        let settings = resolve_trim(&TrimArgs::default(), &config, &Env::default());
        assert_eq!(settings.options.kind, Kind::Json);
        assert!(!settings.options.strip_ansi);
        let settings = resolve_serve(&ServeArgs::default(), &config, &Env::default());
        assert_eq!(settings.listen, "127.0.0.1:1111");
        assert!(!settings.stats);
    }

    #[test]
    fn config_flags_are_extracted_and_validated() {
        let (path, disabled, rest) =
            extract_config_arg(&args(&["trim", "--config", "/tmp/a.toml", "--stats"])).unwrap();
        assert_eq!(path.as_deref(), Some("/tmp/a.toml"));
        assert!(!disabled);
        assert_eq!(rest, args(&["trim", "--stats"]));

        let (path, disabled, rest) = extract_config_arg(&args(&["--no-config", "trim"])).unwrap();
        assert!(path.is_none());
        assert!(disabled);
        assert_eq!(rest, args(&["trim"]));

        assert!(extract_config_arg(&args(&["trim", "--config"])).is_err());
        assert!(extract_config_arg(&args(&["--config", "a", "--no-config"])).is_err());
    }

    #[test]
    fn help_does_not_fail_on_a_missing_config_file() {
        let (code, out, _) = execute(
            &["--config", "/definitely/missing/tokpress.toml", "--help"],
            b"",
        );
        assert_eq!(code, 0);
        assert!(String::from_utf8_lossy(&out).contains("USAGE"));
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

    fn temp_dir() -> std::path::PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("tokpress-cli-unit-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn trim_record_writes_to_the_configured_store_and_stats_reports_it() {
        let dir = temp_dir();
        let store = dir.join("stats.jsonl");
        let config = dir.join("config.toml");
        std::fs::write(
            &config,
            format!("[stats]\npath = \"{}\"\n", store.display()),
        )
        .expect("write config");
        let config_arg = config.to_str().expect("utf-8 config path");

        let input = b"   Compiling demo v0.1.0\n   Compiling a v1.0.0\n   Finished dev\n";
        let (code, _, _) = execute(
            &["--config", config_arg, "trim", "--record", "--stats"],
            input,
        );
        assert_eq!(code, 0);
        assert!(store.is_file(), "store must be created");

        let (code, out, err) = execute(&["--config", config_arg, "stats", "--json"], b"");
        assert_eq!(code, 0, "{}", String::from_utf8_lossy(&err));
        let report: serde_json::Value = serde_json::from_slice(&out).expect("stats JSON report");
        assert_eq!(report["requests"], 1);
        assert_eq!(report["trim"]["requests"], 1);
        assert!(report["before_tokens"].as_u64().unwrap() > 0);
        assert!(report["saved_tokens"].as_u64().unwrap() > 0);
        assert_eq!(report["by_kind"][0]["kind"], "cargo");

        let (code, out, _) = execute(&["--config", config_arg, "stats", "--path"], b"");
        assert_eq!(code, 0);
        assert_eq!(
            String::from_utf8_lossy(&out).trim(),
            store.to_str().unwrap()
        );

        // Logging without --record must not add entries.
        let (code, _, _) = execute(&["--config", config_arg, "trim", "--stats"], input);
        assert_eq!(code, 0);
        let (code, out, _) = execute(&["--config", config_arg, "stats", "--json"], b"");
        assert_eq!(code, 0);
        let report: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(report["requests"], 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stats_human_report_and_missing_store() {
        let dir = temp_dir();
        let store = dir.join("absent.jsonl");
        let config = dir.join("config.toml");
        std::fs::write(
            &config,
            format!("[stats]\npath = \"{}\"\n", store.display()),
        )
        .unwrap();
        let config_arg = config.to_str().unwrap();

        let (code, out, _) = execute(&["--config", config_arg, "stats"], b"");
        assert_eq!(code, 0);
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("no requests recorded yet"), "{text}");
        assert!(text.contains("store:"), "{text}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_config_fails_with_line_context() {
        let dir = temp_dir();
        let config = dir.join("config.toml");
        std::fs::write(&config, "[trim]\nkind = \"yaml\"\n").unwrap();
        let (code, _, err) = execute(&["--config", config.to_str().unwrap(), "trim"], b"");
        assert_eq!(code, 2);
        let err = String::from_utf8_lossy(&err);
        assert!(err.contains("invalid trim.kind"), "{err}");
        assert!(err.contains("line 2"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_transparent_enable_options() {
        assert_eq!(
            parse(&args(&[
                "transparent",
                "enable",
                "--host",
                "api.openai.com",
                "--host=api.example.test",
                "--pin",
                "pinned.example.test",
                "--port",
                "8443",
                "--proxy",
                "127.0.0.1:9999",
                "--no-commands",
            ])),
            Ok(Command::Transparent(TransparentArgs {
                action: Some(TransparentAction::Enable),
                hosts: vec!["api.openai.com".to_string(), "api.example.test".to_string()],
                pinned: vec!["pinned.example.test".to_string()],
                port: Some(8443),
                listen: None,
                proxy: Some("127.0.0.1:9999".to_string()),
                no_commands: true,
            }))
        );
    }

    #[test]
    fn parses_transparent_status_disable_and_run() {
        assert_eq!(
            parse(&args(&["transparent", "status"])),
            Ok(Command::Transparent(TransparentArgs {
                action: Some(TransparentAction::Status),
                ..TransparentArgs::default()
            }))
        );
        assert_eq!(
            parse(&args(&["transparent", "disable", "--no-commands"])),
            Ok(Command::Transparent(TransparentArgs {
                action: Some(TransparentAction::Disable),
                no_commands: true,
                ..TransparentArgs::default()
            }))
        );
        assert_eq!(
            parse(&args(&[
                "transparent",
                "run",
                "--listen=127.0.0.1:8443",
                "--proxy",
                "127.0.0.1:8787",
            ])),
            Ok(Command::Transparent(TransparentArgs {
                action: Some(TransparentAction::Run),
                listen: Some("127.0.0.1:8443".to_string()),
                proxy: Some("127.0.0.1:8787".to_string()),
                ..TransparentArgs::default()
            }))
        );
    }

    #[test]
    fn parses_setup_transparent_flag() {
        let parsed = parse(&args(&["setup", "--transparent", "--no-commands"])).unwrap();
        match parsed {
            Command::Setup(args) => {
                assert!(args.transparent);
                assert!(args.no_commands);
            }
            other => panic!("expected setup, got {other:?}"),
        }
    }

    #[test]
    fn rejects_transparent_option_misuse() {
        assert!(parse(&args(&["transparent"])).is_err());
        assert!(parse(&args(&["transparent", "watch"])).is_err());
        assert!(parse(&args(&[
            "transparent",
            "status",
            "--host",
            "api.openai.com"
        ]))
        .is_err());
        assert!(parse(&args(&["transparent", "disable", "--port", "8443"])).is_err());
        assert!(parse(&args(&[
            "transparent",
            "enable",
            "--listen",
            "127.0.0.1:443"
        ]))
        .is_err());
        assert!(parse(&args(&["transparent", "enable", "--port", "0"])).is_err());
        assert!(parse(&args(&["transparent", "run", "--no-commands"])).is_err());
    }
}
