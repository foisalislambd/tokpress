# ROADMAP / progress

Updated by the agent at the end of every task. See AGENTS.md for rules.

## Status
- [x] M0 scaffold (workspace, LICENSE, NOTICE, README, AGENTS.md)
- [x] M1 CLI `trim` + `count` + safety tests
- [ ] M2 OpenAI-compatible proxy (+ streaming)
- [ ] M3 Anthropic-compatible proxy (+ streaming)
- [ ] M4 Conversation pruning + dedup
- [ ] M5 Cache-friendly ordering
- [ ] M6 stats / config / docs / benchmarks (measured savings)

## Log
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
- M2: OpenAI-compatible local proxy (`/v1/chat/completions`, `/v1/models`, plus
  `/v1/responses` where practical) with non-streaming and SSE streaming pass-through,
  applying layer-1 compression to tool/function result messages; headers and API keys
  forwarded untouched and never logged; mock loopback server integration tests.
