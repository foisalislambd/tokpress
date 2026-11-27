# ROADMAP / progress

Updated by the agent at the end of every task. See AGENTS.md for rules.

## Status
- [x] M0 scaffold (workspace, LICENSE, NOTICE, README, AGENTS.md)
- [x] M1 CLI `trim` + `count` + safety tests
- [x] M2 OpenAI-compatible proxy (+ streaming)
- [x] M3 Anthropic-compatible proxy (+ streaming)
- [x] M4 Conversation pruning + dedup
- [x] M5 Cache-friendly ordering
- [x] M6 stats / config / docs / benchmarks (measured savings)
- [x] Layer 1 extension: non-Rust test reports (pytest, `go test`, Jest/Vitest) via `--kind test`
- [x] Layer 1 extension: grep/ripgrep result lists via `--kind search` (path regrouping, diagnostics verbatim)
- [x] Layer 1 extension: package-manager install logs (npm, pip, Yarn, pnpm) via `--kind install`

## Owner review follow-ups (requested 2026-11-26, completed 2026-11-27)
- [x] Auto-detection validates JSON before selecting JSON, keeps cargo/test output with embedded
  snapshot diffs on the cargo compressor, and only auto-selects diff for input that starts as a
  real diff. Panic text, user frames, `--> file:line`, and rustc `|` diagnostics are protected.
- [x] `cargo_test_embedded_diff.txt` regresses a snapshot-style unified diff plus
  `error[E0308]` and ` --> src/x.rs:42:13`; strict CLI assertions require the panic, user frames,
  error code, location, and diagnostic source/caret lines to survive.
- [x] Python stdlib detection requires versioned `lib/pythonX.Y/`, known package directories, or
  `<frozen`; `/home/dev/app/lib/python/helpers.py` is explicitly tested as a retained user frame.
- [x] `Options` exposes independent passing-test, diff-context, std-frame, and repeat-collapse
  switches (all enabled by default). CLI opt-outs are `--no-drop-passing-tests`,
  `--no-elide-diff-context`, `--no-drop-std-frames`, and `--no-collapse-repeats`; defaults and
  examples are documented in README/help.
- [x] Stray ESC no longer consumes the following ordinary character, the never-grow guard checks
  both estimated tokens and bytes, and `trim`/`count` cap stdin at 16 MiB with a bounded reader.

## Follow-ups after owner review
- [x] `stats` filtering + CSV export: `--source`, `--kind`, `--since <duration>` filter entries
  before aggregation (text, JSON and CSV), with filter metadata and exclusion counts in JSON;
  `--csv` prints per-entry rows and `--export <path>` writes them to a private (0600) file.
  Entries retain their recorded Unix timestamp; exports contain only labels, sizes and counts.

## Log
- 2026-11-27: **package-manager install-log compression complete (next layer-1 chunk).** All
  milestones and owner follow-ups were already ticked, so this is the next coherent chunk of
  layer 1: `tokpress trim` now auto-detects npm, pip, Yarn (classic and Berry step banners) and
  pnpm install logs, and `--kind install` forces the compressor (also accepted in `[trim] kind`,
  `TOKPRESS_KIND` and `stats --kind` filters). Detection needs a strong ecosystem marker
  (`npm http fetch`, `npm WARN`/`npm warn`, `Requirement already satisfied:`,
  `Looking in indexes:`, `Successfully installed`, `Installing collected packages:`,
  `yarn install v`, `[1/4] Resolving packages` or `Progress: resolved`) plus at least two
  removable progress lines, so a generic log that merely says "downloading" stays with the log
  compressor. Only transient progress is removed: successful registry fetches, npm timings/sill/verb
  traces, release notices, spinner frames, pip download/cache/metadata/wheel-storage lines and
  rich/tqdm meters, Yarn step banners and pnpm progress rows. Every `WARN`/`ERR!`/`ERROR`/
  `WARNING` line, deprecation, engine mismatch, peer-dependency warning, collected package,
  existing installation, uninstall result, dependency list and final summary survives; a registry
  fetch with HTTP 4xx/5xx is treated as diagnostic and kept. `util::is_error_like` now protects
  `npm ERR!`/`npm error`/`npm WARN` prefixes and bare `WARN` too, so conversation pruning uses the
  same rules. Removed runs become a counted `[tokpress: N install progress line(s) omitted]`
  marker, CRLF/progress overwrites are normalised, and a surviving pip traceback still goes
  through the stack-trace rules. New fixtures `npm_install_output.txt` and
  `pip_install_output.txt` (written for this project) are covered by unit, CLI, proxy and
  benchmark tests, including detection negatives, forced kind, unknown pass-through, failed
  fetches, npm/pip failure lines, kept repeat mode and never-grow checks. Real measured savings
  with the default pipeline: npm **692 → 223 estimated tokens (−67.8%)** and **2739 → 890 bytes
  (−67.5%)**; pip **657 → 323 (−50.8%)** and **2538 → 1291 bytes (−49.1%)**. The whole
  16-fixture corpus now measures **4976 → 3384 estimated tokens (−32.0%)** and
  **19749 → 13509 bytes (−31.6%)**; README table and `tests/bench.rs` floors (60% npm, 45% pip,
  30% aggregate) match those real numbers. Suite now has **254 tests** (201 unit, 2 benchmark,
  29 CLI, 21 proxy, 1 smoke). `cargo fmt --all --check`, `cargo build --workspace`,
  `cargo test --workspace` and clippy with `-D warnings` are green; no secrets or credentials
  appear in new code, fixtures or logs.
- 2026-11-27: **grep/ripgrep search-result compression complete (next layer-1 chunk).** Finished and
  wired the in-tree `search` compressor that had been left unconnected. `tokpress trim` now
  auto-detects `path:line:content` result lists and `--kind search` forces the compressor (also
  accepted in `[trim] kind`, `TOKPRESS_KIND` and `stats --kind`). Consecutive matches from the same
  file are regrouped under one `path:` header, keeping every line number and every byte of matched
  content. Any match line that looks like a diagnostic (`error`, `warning`, panic, assertion,
  `file:line`, stack frame) stays completely verbatim with its full path and splits the group, so
  `grep: ... Permission denied`, `Binary file ... matches`, failing-test locations and error
  matches survive. A singleton run is never regrouped, and a group is only rewritten when it is
  smaller in both estimated tokens and bytes. Fixed a real bug found by the existing timestamp
  test: ISO-8601 log timestamps (`2026-11-27T12:00:00Z`) contain the same `HH:MM:SS` colon pattern
  as matches and used to be mangled under forced `--kind search`; date-prefixed lines are now
  rejected by the parser while date-named directories remain valid search paths. The shared
  auto-detection order now selects search results before stack traces and generic logs, and the
  OpenAI proxy's existing layer-1 path compresses grep tool results without any new code. New
  fixture `grep_output.txt` (written for this project) covers API/client/test matches, an error
  match, a binary-match notice and a permission error. Unit, CLI, proxy and benchmark tests prove
  every match tail and non-match line survives, timestamps are untouched, unknown input passes
  through, and the output never grows. Real measured savings with the default pipeline:
  **339 → 283 estimated tokens (−16.5%)** and **1353 → 1131 bytes (−16.4%)**. The whole 14-fixture
  corpus now measures **3627 → 2838 estimated tokens (−21.8%)** and **14472 → 11328 bytes
  (−21.7%)**; README table and `tests/bench.rs` floors (15% for grep, 20% aggregate) match those
  real numbers. Suite now has **235 tests** (184 unit, 2 benchmark, 27 CLI, 21 proxy, 1 smoke).
  `cargo fmt --all --check`, `cargo build --workspace`, `cargo test --workspace` and clippy with
  `-D warnings` are green; no secrets or credentials appear in new code, fixtures or logs.
- 2026-11-27: **Non-Rust test report compression complete (next layer-1 chunk).** All milestones
  were already ticked, so this is the next coherent chunk of layer 1 rather than a new milestone:
  `tokpress trim` now auto-detects and compresses pytest, `go test -v` and Jest/Vitest reports, and
  `--kind test` forces the new compressor (also accepted in `[trim] kind`, `TOKPRESS_KIND` and
  `stats --kind` filters). Detection requires real report signals (a result line plus a summary),
  so a stray `✓` or `PASS` in a generic log still passes through untouched. Only pass lines,
  `=== RUN`/`--- PASS` markers, passing package lines, jest suite headers and the pytest session
  preamble are removed; each run is replaced by a counted
  `[tokpress: N passing test line(s) omitted]` marker. Every `FAILED`/`ERROR`, `--- FAIL:`,
  uppercase `FAIL` (including `FAIL\tpackage`), `✕`/`×`, AssertionError/timeout line, exception
  type, `file:line` location, stack frame and result summary survives. The shared
  `util::is_error_like` now recognises those uppercase/unicode test-failure markers too, so
  conversation pruning (layer 2) protects the same lines as layer 1. New fixtures
  `pytest_output.txt`, `go_test_output.txt` and `jest_output.txt` were written for this project and
  are covered by unit, CLI and benchmark tests, including forced-kind, opt-out (`--no-drop-passing-tests`)
  and unknown-input pass-through. They are added to `examples/bench.rs` and `tests/bench.rs` with
  raised saving floors (pytest 15%, go 25%, jest 30%) and diagnostics assertions. Real measured
  savings with the default pipeline: pytest 494 → 393 estimated tokens (−20.4%) and 1974 → 1569
  bytes (−20.5%); go test 117 → 80 (−31.6%) and 468 → 317 bytes (−32.3%); Jest 277 → 168 (−39.4%)
  and 1090 → 669 bytes (−38.6%). The whole 13-fixture corpus now measures **3288 → 2555 estimated
  tokens (−22.3%)** and **13119 → 10197 bytes (−22.3%)**; README table and `tests/bench.rs`
  aggregate floor (20%) updated to those real numbers. Suite now has **216 tests** (167 unit,
  2 benchmark, 25 CLI, 21 proxy, 1 smoke). `cargo fmt --all --check`, workspace build, workspace
  tests and clippy with `-D warnings` are green; no secrets or credentials appear in new code,
  fixtures or logs.
- 2026-11-27: **`stats` filtering + CSV export complete.** The first candidate follow-up is done.
  `StatsEntry` now keeps the recorded Unix timestamp, and `StatsStore::read_filtered` aggregates
  matching entries while counting valid-but-excluded lines separately from malformed ones. The
  `stats` command accepts `--source trim|proxy`, exact `--kind`, and `--since <duration>` (plain
  seconds or an `s/m/h/d/w` suffix, overflow rejected), all echoed in text/JSON reports; JSON has
  `filters` and `filtered_lines` fields without losing any previous field. New `--csv` prints a
  stable 10-column header plus rows (`timestamp,source,kind,before_tokens,after_tokens,
  before_bytes,after_bytes,tool_outputs,pruned_results,deduped_reads`), and `--export <path>`
  writes the same CSV with mode `0600` on Unix. `--json`, `--csv` and `--export` are rejected in
  combination. Tests cover source/kind/time filtering, exact timestamps, saturating cutoffs,
  duration parsing/overflow, CSV escaping, secret-free exports, filter text/JSON metadata,
  malformed-line counts, and the real binary end to end (cargo diagnostics still survive `trim`
  while the CSV holds no error text, `Authorization` or fake key). Suite now has **202 tests**
  (157 unit, 2 benchmark, 21 CLI, 21 proxy, 1 smoke). The benchmark is unchanged because no
  compressor was touched: **2400 → 1914 estimated tokens (−20.3%)** and **9587 → 7642 bytes
  (−20.3%)**. `cargo fmt --all --check`, workspace build, workspace tests and clippy with
  `-D warnings` are green.
- 2026-11-27: **Verification fix.** `broken_config_files_fail_loudly` was flaky: the child exits
  on the bad config before reading stdin, so the test helper's `write_all` could lose the race and
  panic with `BrokenPipe` instead of checking the child's exit status and diagnostics. The CLI test
  helper now treats `BrokenPipe` as expected on failure-path tests while still failing on any other
  stdin error; every assertion in the test is unchanged. Ran the test 40 times without a failure.
  Full suite green: **193 tests** (149 unit, 2 benchmark, 20 CLI, 21 proxy, 1 smoke), workspace
  build, `cargo fmt --all --check` and clippy with `-D warnings`.
- 2026-11-27: **M6 complete.** Finished the measurement/config/docs/benchmark milestone. The
  JSONL stats store and `tokpress stats` command were already in-tree but untested end to end;
  they are now covered by CLI and proxy tests: `trim --record`, `serve --record`, `stats`,
  `stats --json`, `stats --path`, corrupt/old lines skipped and counted, empty stores, and the
  documented `TOKPRESS_STATS_PATH`/config/XDG/HOME path precedence. `stats` now also totals
  compressed tool outputs, pruned results and deduped reads (text and JSON). Tests assert the store
  contains only sizes, source and kind — never bodies, prompts, headers or fake credentials — and
  the proxy test proves a request is recorded before forwarding without logging the key. Added
  `config.example.toml` with every supported key and a unit test that it parses to the documented
  defaults; README now documents TOML precedence (CLI > env > file > defaults), all `TOKPRESS_*`
  variables, the stats store, and base-URL setup for opencode/Cursor/scripts plus a `curl` example.
  Added `cargo run --release --example bench` (table or `--json`) and `tests/bench.rs`, which assert
  floor savings and that the corpus never grows while cargo errors, panic messages, failing tests,
  diff changes, JSON values, user frames and `file:line` locations survive. The benchmark reports
  zeroes honestly for `invalid.json` and `repeated_file_read.txt` (layer 1 cannot shrink them).
  Measured on the fixture corpus with the real default pipeline: **2400 → 1914 estimated tokens
  (−20.3%)** and **9587 → 7642 bytes (−20.3%)**; per fixture: cargo test 455 → 349 (−23.3%),
  cargo with embedded snapshot diff 464 → 408 (−12.1%), git diff 365 → 309 (−15.3%), Rust
  backtrace 200 → 100 (−50.0%), Python traceback 173 → 78 (−54.9%), repeated log 127 → 91
  (−28.3%), ANSI log 63 → 41 (−34.9%), pretty JSON 59 → 44 (−25.4%). Suite now has **193 tests**
  (149 unit, 2 benchmark, 20 CLI, 21 proxy, 1 smoke). `cargo fmt --all --check`, workspace build,
  workspace tests and clippy with `-D warnings` are green.
- 2026-11-27: **Verification fixes applied; M5 complete.** The layer-3 work adds a cache boundary
  (deterministic in-place rewrites, no message reordering) for OpenAI chat, OpenAI Responses and
  Anthropic messages, with `--protect-prefix-messages` / `--no-respect-cache-control` plus
  `TOKPRESS_PROTECT_PREFIX_MESSAGES` / `TOKPRESS_RESPECT_CACHE_CONTROL`, and asserts byte-identical
  serialised prefixes across turns. One M4 proxy test put a `cache_control` marker on the very old
  tool result it expected to prune; under M5 that marker makes the result part of the protected
  prefix, so the test could never prune it. The proxy test helper now accepts a cache config and
  that test opts out with `respect_cache_control: false` (the same choice as
  `--no-respect-cache-control`); every assertion about pruning, diagnostics and marker preservation
  is unchanged. `cargo fmt --all` applied the pending rustfmt changes from the layer-3 patch.
  Layer 3 claims no token savings by design; its guarantee is prefix byte-identity, covered by
  three cross-turn tests. Full suite green: `cargo fmt --all --check`, workspace build,
  159 tests (123 unit, 16 CLI, 19 proxy, 1 smoke) and clippy with `-D warnings`. README now
  documents the cache flags, env vars and their interaction with pruning.
- 2026-11-27: **M4 complete.** Added opt-in layer-2 conversation pruning and repeated-read
  deduplication for OpenAI chat, OpenAI Responses and Anthropic messages request bodies. Old,
  large tool results become short stubs that keep **every** error, warning, panic line,
  failing-test line, `file:line` location and stack frame; a result with more than
  `--max-kept-lines` diagnostics is left completely intact, so pruning can never drop a failure
  detail it cannot represent. Only byte-identical outputs from explicit file-read tools
  (`file_path`/`path`/`filename` arguments plus a read-like tool name, never mutating, shell or
  search tools) are deduplicated, and the stub points at the first identical read. Message
  structure is preserved: roles, `tool_call_id`/`tool_use_id`, `is_error`, images, documents,
  and `cache_control` markers. The latest `--keep-recent <n>` (default 2) results are never
  pruned. Both steps are off by default, and every stub is accepted only if it is smaller in both
  estimated tokens and bytes. CLI/env switches: `--prune`/`TOKPRESS_PRUNE`,
  `--dedup-reads`/`TOKPRESS_DEDUP_READS`, `--keep-recent`, `--prune-min-bytes`,
  `--dedup-min-bytes`, `--max-kept-lines`. Stats lines now report pruned results and deduped
  reads alongside tool-output fields. Measured on our fixtures (real values from the unit
  corpus): combined prune+dedup 2,074 → 834 estimated tokens (−59.8%) and 8,296 → 3,333 bytes
  (−59.8%); pruning alone 1,919 → 1,429 tokens (−25.5%); repeated-read dedup alone 2,217 → 775
  tokens (−65.0%). Unit tests cover all three API shapes, disabled-by-default behaviour,
  diagnostics survival, error `tool_result`s, non-string content, cache markers, path
  normalisation, mutating/shell tool rejection and the measured never-grow guard; loopback proxy
  tests prove pruning/dedup reach the upstream with stubs, preserved errors and stats. The suite
  now has 140 tests (104 unit, 16 CLI, 19 proxy, 1 smoke). Build, test, formatting and clippy are
  green.
- 2026-11-27: **M3 complete.** Added Anthropic `/v1/messages` compression for string
  `tool_result` content and text content blocks while preserving non-tool content, tool-use
  inputs, images, documents, `cache_control`, failure diagnostics and user locations. Shared
  OpenAI/Anthropic body measurement keeps the never-grow guard in both tokens and bytes.
  Loopback tests prove `x-api-key`/Anthropic headers remain untouched and secret-free, and SSE
  events stream immediately and verbatim. The measured compact Anthropic cargo-failure request
  went from 592 → 483 estimated tokens (−18.4%) and 2,367 → 1,931 bytes. The suite now has
  124 tests (91 unit and 33 integration/smoke). Build, test, formatting and clippy checks are green.
- 2026-11-27: **M2 complete; verification fixes applied.** The OpenAI-compatible proxy covers
  chat completions, responses, models, health, non-streaming and SSE pass-through, tool-result
  compression, configurable limits, and secret-free measurements. Fixed the CLI rustfmt regression
  and made the subprocess stderr reader handle removable before joining it in `Drop`. Added a real
  CLI subprocess regression that proves worker-thread stats are emitted while `serve` is running,
  preserves cargo failure diagnostics upstream, and never logs the fake credential. The suite now
  has 117 tests (86 unit and 31 integration/smoke). `cargo fmt --all --check`, workspace build/test,
  and clippy with `-D warnings` are green.
- 2026-11-27: **Owner review M1 hardening complete.** Added focused unit and end-to-end coverage
  for all five follow-ups above, including independent opt-outs for every requested lossy step.
  The real CLI on the embedded-diff fixture measured 464 → 408 estimated tokens (−12.1%) and
  1,856 → 1,629 bytes while retaining all asserted diagnostics and user frames. Suite now has
  109 tests: 85 unit and 24 integration/smoke (including the pre-existing proxy tests).
  `cargo fmt --all --check`, workspace build/test, and clippy with `-D warnings` are green.
- 2026-11-26: scaffold created.
- 2026-11-26: **M1 complete.**
  - `tokpress trim` (stdin → stdout) with `--kind auto|cargo|diff|json|stacktrace|log`,
    `--no-ansi`, `--stats`. Auto-detection for cargo/rustc output, unified git diffs,
    JSON/JSON Lines, Rust and Python stack traces, generic logs.
  - Compressors, all from scratch with no extra dependencies: ANSI/OSC stripping, terminal
    `\r` progress normalisation, cargo build/test noise removal (passing tests counted,
    errors/warnings/failing tests kept), diff long-context elision (every +/- line kept,
    hunk headers and `file:line` kept), lossless JSON minification with a small validating
    parser, Rust std/Python site-packages frame removal (user frames always kept), repeated
    line collapsing with counts, progress-bar/spinner removal. Removed runs become
    `[tokpress: N ... omitted]` markers.
  - Safety: never grows output (token-estimate guard), passes invalid JSON/unknown input
    through unchanged, passes non-UTF-8 bytes through unchanged, never logs input or secrets.
  - `tokpress count` with documented heuristic (ASCII ≈ 4 chars/token, 1 token per non-ASCII
    code point) and `--json` details.
  - Tests: 58 unit + 15 integration/smoke tests. Fixtures under
    `crates/tokpress/tests/fixtures/` prove errors, warnings, failing test names, panic
    messages, exception types, summaries and `file:line` locations survive. Malformed ANSI
    sequences are kept verbatim instead of swallowing following text, and error-like lines in
    diff context are protected from elision.
  - Measured estimated-token savings on our fixtures (real binary output, not invented):
    cargo test failure 413 → 307 (−25.7%); git diff 365 → 309 (−15.3%); Rust backtrace
    200 → 100 (−50.0%); Python traceback 173 → 78 (−54.9%); repeated log 127 → 91 (−28.3%);
    ANSI/progress log 63 → 41 (−34.9%); pretty JSON 59 → 44 (−25.4%).
  - Green: `cargo fmt --all --check`, `cargo build --workspace`, `cargo test --workspace`,
    `cargo clippy --workspace --all-targets -- -D warnings`.

## Next
- M1–M6, the stats filtering/export follow-up and the non-Rust test-report, grep search and
  package-manager install compressors are complete. Next is owner review; keep the full suite, the
  measured-savings floors in `tests/bench.rs` and the secret-free stats assertions green. Remaining
  candidate follow-ups (not started, no commitment): optional exact tokenizer and release
  packaging. Re-run `cargo run --release --example bench` after any compressor change and update
  the measured numbers in README/ROADMAP with the real output.
