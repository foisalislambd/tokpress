# AGENTS.md — tokpress

Read this file fully before every task. Do not edit AGENTS.md, LICENSE or NOTICE (owner approval required).

## Goal
Build **tokpress**: an all-in-one, lightweight AI token compression tool in Rust, written entirely
from scratch as our own project. One single binary that:
- runs as a **local HTTP proxy** between AI apps (opencode, Cursor, scripts) and LLM APIs —
  OpenAI-compatible (`/v1/chat/completions`, `/v1/responses` where practical, `/v1/models`)
  and Anthropic-compatible (`/v1/messages`), **including streaming (SSE)** pass-through.
  Users only change the base URL; API keys/headers are forwarded untouched, never logged.
- runs as a **CLI filter** (`tokpress trim [--kind auto|cargo|diff|json|stacktrace|log]` reads stdin,
  writes compressed text to stdout; `tokpress count` prints token estimates).

## Design layers (priority order)
1. **Tool output trimming**: compress cargo/test/build logs, git diffs, stack traces, JSON,
   repeated lines, progress bars and ANSI noise. Error messages, failing test names, panic
   messages, file:line locations, exit codes and summaries MUST survive.
2. **Conversation pruning**: replace old, large tool results with short stubs
   (e.g. `[tokpress: 312-line cargo output pruned; 2 errors kept below]`), and deduplicate
   repeated reads of the same file ("already read above at message N").
3. **Cache-friendly ordering**: keep stable prompt prefixes (system prompt, tool definitions,
   early messages) byte-identical between requests so provider prompt caching hits; never
   reorder or rewrite content that is before the cache boundary.
4. **Measurement**: per-request tokens before/after, savings totals, `tokpress stats` command
   (local store, e.g. a small JSONL or SQLite-free file under the user's data dir).

## Core principles
- **Lossless or meaning-preserving by default.** Every lossy step is configurable, and any risky
  step is OFF by default.
- **Never break a request.** If compression fails or input is unrecognised, pass it through unchanged.
- **Tests prove safety**: every compressor has tests showing errors, failure info and key data
  survive (use realistic fixture texts written by us, under `crates/*/tests/fixtures/`).
- Lightweight: small dependency tree, fast startup, low memory. Prefer std + a few small crates.
- Config via a TOML file + env vars + CLI flags; sane defaults with zero config.

## Strict rules
- **Everything from scratch.** Small permissive crates are fine (MIT, BSD, Apache-2.0, zlib, ISC
  only; never GPL/LGPL/AGPL). Do **NOT** use, depend on, copy, vendor, or port RTK, Headroom,
  LLMLingua, or any other existing token-compression / prompt-compression tool, and do not
  read their source to reproduce it. The algorithms here are our own.
- License: Apache-2.0 for all code (LICENSE + NOTICE at repo root).
- Never print, echo or log any API key, token or Authorization header (redact as `***`).
  Tests must use fake keys only.
- Never edit AGENTS.md, LICENSE, NOTICE. Never delete or weaken existing tests
  (no removing test fns, no `#[ignore]`, no `#[should_panic]` to hide failures).
- Work only on the current branch. Never push, never touch `main`, never force-push; the loop
  script handles commits/push/PR/merge. Commit your work with clear messages
  (`git commit`), identity is preconfigured.
- Must stay green: `cargo build --workspace`, `cargo test --workspace`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`.
- Network in tests: only local loopback mock servers (no real LLM calls in tests).
- Keep files < 1 MB; no binaries or large generated data in git.

## Milestones
- **M1** CLI: `trim` (cargo/build logs, test output, git diff, JSON, stack traces, repeated lines,
  ANSI strip) + `count` (token estimator, documented heuristic, optional exact tokenizer later)
  + tests proving errors/failures survive.
- **M2** OpenAI-compatible proxy (non-streaming + SSE streaming pass-through), applying layer 1 to
  tool/function result messages; upstream URL configurable; mock-server integration tests.
- **M3** Anthropic-compatible proxy (`/v1/messages`, `tool_result` blocks, streaming events).
- **M4** Conversation pruning + dedup of repeated file reads (configurable thresholds).
- **M5** Cache-friendly ordering: stable prefix guarantees, tests asserting byte-identical prefixes
  across turns; respect Anthropic `cache_control` markers.
- **M6** `stats` command, config file docs, README usage for opencode/Cursor/scripts, benchmarks
  with **real measured savings** on fixture corpora (report numbers, don't invent them).

## Progress file
Keep `ROADMAP.md` updated at the end of every task: tick finished items, add what was done,
what is next, and measured numbers. A task is not done until ROADMAP.md reflects it.
