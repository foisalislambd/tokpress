# ROADMAP / progress

Updated by the agent at the end of every task. See AGENTS.md for rules.

## Status
> **Development finished (2026-11-28).** The owner approved ending development after M27; the
> autonomous loop was stopped and no further milestones will be started. The final state is
> documented in [README.md](README.md), [docs/](docs/) and [CHANGELOG.md](CHANGELOG.md).
> Version 1.0.0 is the first release; see [CHANGELOG.md](CHANGELOG.md).
> 2026-12-10: merged `main` into `npm/win32-tokpress-scope` (PR #56). npmjs Trusted
> Publishing stays in `release.yml`; Windows packages stay `@tokpress/win32-*`.
> `packages.yml` remains the GitHub Packages backfill workflow.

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
- [x] M12 Layer 1 extension: container build/pull/push logs (Docker, BuildKit, Compose, Podman) via `--kind container` (requested 2026-11-28)
- [x] Layer 1 extension: stack-trace coverage for Go panics, JVM (Java/Kotlin/Scala) exceptions, Node.js errors and .NET exceptions via the existing `--kind stacktrace`
- [x] M7 Easy setup for beginners: one-command `tokpress setup` (background service, base-URL env, auto-config of known tools), `tokpress uninstall` / `tokpress setup --undo`, and `tokpress doctor`. Also expose the persistent-service command (`tokpress install` or `tokpress service install`).
- [x] M7b Session wrap: `tokpress wrap <tool>` / `tokpress unwrap <tool>` (opencode, claude, codex, cline, aider, continue, goose; Cursor gets printed instructions)
- [x] M8 Packaging and install methods: npm package `tokpress` (per-platform optionalDependencies + thin JS launcher), `cargo install tokpress`, curl|sh and PowerShell install scripts, Homebrew formula/tap, and release binaries for linux/mac/windows on x64 and arm64. Document the Rust crate API.
- [x] M9 Root `VERSION.md` + GitHub Actions release workflow (tag `vX.Y.Z` and a GitHub release only when the version increases and fmt/clippy/test/build all pass; skip npm/crates.io publish gracefully when a token is absent)
- [x] M10 Optional transparent mode (local CA + DNS/hosts redirect for apps that ignore env vars; opt-in, per-host, skip pinned apps, secure CA key, clean rollback)
- [x] M11 Deep audit and production readiness: fix any design/security/reliability issue, e2e test script, CI, README "Quick start for beginners" documenting every setup method with the easiest first, production-readiness checklist
- [x] M13 Provider-reported usage accounting and estimator calibration for `stats` (OpenAI chat/Responses, Anthropic messages, streaming usage events; responses forwarded byte-identically)
- [x] M14 Configurable estimator divisor + `tokpress calibrate` (CLI/env/config `chars_per_token`, weighted suggestion from provider usage, byte-preserving `--apply`)
- [x] M15 Per-provider/model estimator profiles (`calibrate --by-profile`, `[estimate.profiles]`, proxy resolution and `stats` by-profile totals)
- [x] M16 Optional exact token counting via a local tokenizer command (`tokpress count --tokenizer-command`, `[estimate] tokenizer_command`, `TOKPRESS_TOKENIZER_COMMAND`; timeout, output cap, secret-free failures, tests)
- [x] M17 Optional Python SDK (`python/`, distribution `tokpress-sdk`, dependency-free wrapper around the binary and proxy; `trim`/`count`/`serve`/`attach`/`environment`, loopback integration tests with diagnostics survival)
- [x] M18 Native Google Gemini API support (`generateContent`/`streamGenerateContent` `functionResponse` compression, Gemini usage accounting, model labels, streaming pass-through)
- [x] M19 Native Gemini layer-2 pruning and read dedup for `functionResponse` entries (opt-in, diagnostics preserved, unambiguous read paths only)
- [x] M20 Layer 1 extension: TypeScript/ESLint/Ruff/mypy diagnostics via `--kind diagnostics` (source-excerpt removal, diagnostics preserved)
- [x] M21 Layer 1 extension: Gradle/Maven/sbt build logs via `--kind build` (transient progress removed, compiler/test diagnostics and summaries preserved)
- [x] M22 Layer 1 extension: Terraform/OpenTofu init, plan and apply logs via `--kind terraform` (transient progress removed, plan/errors/summaries preserved)
- [x] M23 Layer 1 extension: kubectl rollout/apply/describe/port-forward logs via `--kind kubernetes` (transient progress removed, warnings/conflicts/diagnostics/summaries preserved)
- [x] M24 Layer 1 extension: CMake, Ninja/Meson and MSVC native C/C++ build logs via `--kind native` (transient progress removed, compiler/linker diagnostics and summaries preserved)
- [x] M25 Layer 1 extension: Vite/webpack/Next.js/Rollup/Astro/Nuxt/Parcel frontend build logs via `--kind frontend` (transient progress removed, bundler errors, source locations and summaries preserved)
- [x] M26 Layer 1 extension: Bundler/RSpec/RuboCop/Rake Ruby toolchain logs via `--kind ruby` (transient progress removed, failures, offenses, backtraces and summaries preserved)
- [x] M27 Layer 1 extension: SwiftPM / Xcode build and test logs via `--kind swift` (compile-step, package-fetch, xcodebuild step and XCTest progress removed; compiler errors, failing cases, file:line locations and summaries preserved)

## Upcoming milestones (M7–M11)

Owner-requested work, in this order. Pick the next unchecked milestone, or the next
coherent chunk of it if it is large (suggested chunks are listed under each milestone).
Do not start unnumbered follow-up work while any of these is unchecked. Do not edit
AGENTS.md, LICENSE, or NOTICE. Adding `.github/workflows` and npm packaging files is
allowed and expected for M8–M9. Do not change GitHub billing or repository settings.
Never commit binaries or files ≥ 1 MB. Never print, echo or log API keys or tokens
(redact as `***`). Compression and proxy code must stay original (no RTK / Headroom /
LLMLingua source); setup UX may offer Headroom-like *methods* (setup, wrap, serve,
install, library, trim) but the implementation is our own. `tokpress serve` and
`tokpress trim` already work — keep them working and document them, do not rewrite
them from scratch.

README and docs must present every method, easiest first, with `tokpress setup` as
the recommended path:

1. `tokpress setup` (recommended, one command)
2. `tokpress wrap` / `tokpress unwrap` (one session)
3. `tokpress install` / persistent background service
4. `tokpress serve` plus a manual base URL (already available)
5. library / SDK (Rust crate API now; optional npm/Python SDK later)
6. `tokpress trim` (already available; pipe filter, no proxy)

### M7 — Easy setup, doctor, uninstall

Goal: a non-technical ("vibe coder") user installs tokpress and runs `tokpress setup`
once. After that, their AI tools send traffic through the local proxy with no extra
per-app setup.

Acceptance:

- `tokpress setup` is the default, recommended command.
  - Installs a background service that starts the proxy on login/boot: systemd user
    unit on Linux, launchd on macOS, Windows service or Startup task.
  - Sets user-level environment variables (system-level only if the user opted in and
    has permission) so clients point at the local proxy:
    `OPENAI_BASE_URL`, `ANTHROPIC_BASE_URL`, and the usual OpenRouter / Gemini /
    compatible variables. Document the exact URLs, including that OpenAI-style clients
    typically need `http://127.0.0.1:8787/v1` while Anthropic SDKs use the root
    `http://127.0.0.1:8787`.
  - Auto-writes config for known tools that need a file, not only env: at least
    opencode, Claude Code, Cline, Continue, and Aider. Back up every file that is
    changed, and restore it on uninstall.
  - One proxy process routes upstream by the original provider (Host, path, or a
    stored route table) so a single local listener can serve OpenAI, Anthropic,
    OpenRouter and similar APIs.
  - Idempotent: running `setup` twice is safe and does not duplicate services or
    corrupt config.
- `tokpress uninstall` and `tokpress setup --undo` restore everything exactly: stop
  and remove the service tokpress installed, unset only the env vars tokpress set,
  restore backed-up tool configs, and leave other software untouched. This rollback
  must be tested.
- `tokpress doctor` reports the binary, service state, listen address, env vars, tool
  configs, and (if the proxy is running) a local health check. It never prints keys
  or tokens.
- `tokpress install` (or `tokpress service install` if the `install` subcommand is
  too easy to confuse with `trim --kind install`) installs or enables only the
  persistent background service, without rewriting tool configs. `tokpress setup`
  may call this internally. Document both. Do not break the existing foreground
  `tokpress serve` path.
- Tests (Linux at least): point writers at a temp HOME / XDG / fake unit directory
  so CI does not need a real systemd, launchd, or admin session. Prove setup writes
  the unit, env and tool config; doctor distinguishes missing vs healthy state;
  uninstall restores prior env and config bytes exactly; setup is idempotent;
  setup after uninstall works again; secrets never appear in logs or doctor output;
  existing `serve` tests still pass.

Suggested cycle chunks, in this order: (1) CLI + Linux systemd user unit + doctor +
uninstall, (2) env vars + multi-provider routing + tool auto-config, (3) macOS
launchd and Windows service/startup parity. Start the beginner README section as
soon as chunk 1 lands; keep `tokpress setup` first.

### M7b — Session wrap / unwrap

Headroom-style, session-scoped alternative for users who do not want a login service.

Acceptance:

- `tokpress wrap <tool>` starts the proxy if it is not already running, injects env
  and/or a temporary config for that tool, and launches the tool. When the tool
  exits, session-only changes are undone (process-tree env is enough; if a config
  file was edited, unwrap or process-exit cleanup must restore it).
- `tokpress unwrap <tool>` restores that tool's previous config if wrap left a
  durable file change.
- Supported launchers in this milestone: `opencode`, `claude`, `codex`, `cline`,
  `aider`, `continue`, `goose`.
- Cursor (and any tool that cannot be launched this way): print clear copy-paste
  instructions for the base URL and do not silently fail.
- Unknown tool name: non-zero exit, a short list of supported tools, and the Cursor
  hint.
- Session-scoped only: wrap must not permanently change login/system env or install
  the background service (that is `setup`'s job).
- Tests with fake tool binaries and temp configs for at least two tools, plus the
  Cursor-instructions path and the unknown-tool error. Never print secrets.
- README documents wrap/unwrap as method 2, after `tokpress setup`.

### M8 — Packaging and install methods

Acceptance:

- npm package named `tokpress`, in the esbuild/biome style: a thin JS launcher plus
  per-platform `optionalDependencies` that supply the prebuilt binary. Do not
  commit binaries or other files ≥ 1 MB to git; binaries are attached to GitHub
  Releases (M9) and the npm wrapper downloads or unpacks the matching one.
- `cargo install tokpress` works from this crate (the crate should be publishable;
  the actual crates.io upload is M9 when a token is present).
- A `curl | sh` script and a PowerShell install script: detect OS and arch, download
  the matching release binary, place it on PATH, then tell the user to run
  `tokpress setup`.
- A Homebrew formula or tap.
- Release binary matrix (built in M9, packaged here): linux, macOS, Windows × x64
  and arm64.
- Document the existing Rust crate API for library/SDK users. An optional thin npm
  and/or Python SDK may be added later and must not block this milestone.
- README install section lists every method, with the beginner-friendly one-liner
  or `npm install -g tokpress` first, then cargo, then Homebrew.

Suggested cycle chunks: (1) release-binary layout + curl|sh and PowerShell scripts,
(2) npm package + launcher, (3) Homebrew formula and crate-API docs.

### M9 — VERSION.md and release workflow

Acceptance:

- Add a root `VERSION.md` whose first non-empty, non-comment line is the semver
  `X.Y.Z` (a leading `v` is normalized). Keep it in sync with the crate version, or
  make one of them the single source of truth and document which.
- A GitHub Actions workflow on push to `main` that: reads `VERSION.md`, compares it
  with the latest existing tag using semver, and runs `cargo fmt --all --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`,
  and the release build matrix.
- Create tag `vX.Y.Z` and a GitHub Release with the binaries and checksums only if
  both are true: (a) the version is strictly greater than the latest tag (same or
  lower → no release, and the workflow still succeeds); (b) every fmt, clippy, test
  and build job passed (any failure → no tag and no release).
- If `NPM_TOKEN` / `CARGO_REGISTRY_TOKEN` (or the repository's equivalent secrets)
  are present, publish to npm and crates.io. If a token is missing, skip that
  publish gracefully; the workflow must not fail only because a publish token is
  absent. Never print tokens.
- Adding `.github/workflows` in this repository is allowed and required here. Do not
  change GitHub billing, repository settings, or secrets; add the workflow file and
  document which optional secrets enable publishing.
- Include a dry-run or unit/script test of the version-comparison rules (greater /
  same / lower / malformed) so the policy is not only in YAML.

### M10 — Optional transparent mode

Later, opt-in milestone. Not part of default `tokpress setup`.

Acceptance:

- Enabled only by an explicit command (for example `tokpress setup --transparent`
  or `tokpress transparent enable`), and only for hosts the user listed.
- A local CA is installed as trusted, and DNS/hosts or a firewall redirect is
  applied only to those AI API hosts. All other traffic is untouched.
- Certificate-pinned apps are skipped (not intercepted) and this limit is
  documented.
- The CA key is stored with tight permissions and is never logged.
- Clean rollback: `tokpress transparent disable` and uninstall restore hosts/DNS,
  the trust store, and service state exactly.
- Tests cover the host policy, pinned-app skip, and rollback without requiring a
  real system CA install in CI (use a fake trust/hosts directory).

### M11 — Deep audit and production readiness

Start only after M7, M7b, M8 and M9 are done. If M10 is still open it may stay
deferred; do not block this audit on transparent mode.

Acceptance:

- Deep audit of security (keys, logs, file permissions, CA key if M10 landed),
  system design, error handling, concurrency, streaming, cache-prefix stability,
  config/env, setup/uninstall rollback, wrap session isolation, and docs.
- Fix every problem found, including design issues. Do not weaken or delete tests.
- Add `scripts/test-all.sh` (or equivalent) that runs fmt, clippy, the workspace
  tests, and an e2e path: start a loopback mock upstream, run `tokpress serve`
  (and, where it can be tested without root, setup/doctor/uninstall against a fake
  prefix), and assert a compressed request plus a pass-through or rollback case.
  CI must run this script.
- README has a "Quick start for beginners" section first, documents every setup
  method in the order listed above, keeps measured savings up to date, and shows
  exact `setup` / `uninstall` / `wrap` / `doctor` examples.
- A production-readiness checklist in the README or docs: the usual cargo checks,
  the release workflow, secret redaction, rollback, supported OS, and known limits
  (including Cursor/Copilot subscription traffic and certificate pinning).
- Stay green on `cargo fmt --all --check`, `cargo build --workspace`,
  `cargo test --workspace`, and `cargo clippy --workspace --all-targets -- -D warnings`.
  Update this file with what was fixed.

### M12 — Layer 1 extension: container build and image-transfer logs

Requested 2026-11-28 after M0–M11 were complete.

Acceptance (all met):

- A new `--kind container` compressor auto-detects Docker/BuildKit, `docker compose build`,
  `docker pull`/`push`, classic builder and Podman/buildah output. Detection needs a real
  container-tool marker plus at least two removable progress lines, so application logs that
  merely mention Docker stay with the generic log compressor.
- Only transient progress is removed (layer download/extract/verify meters, waiting/already
  existing layers, internal build-definition/metadata loading, cache-hit banners, `DONE`
  timings, intermediate image/container IDs, export-layer progress, Podman signature and
  blob-copy lines, per-layer push status). A counted marker at the top reports the total removed
  (BuildKit interleaves single progress lines between retained steps, so one marker keeps the
  saving instead of spending it on per-run markers).
- Dockerfile `Step N/M : ...` / `STEP N/M: ...` instructions, compose `=> [...]` steps,
  BuildKit command output, warnings, compiler/test diagnostics, `file:line` locations,
  `ERROR` / `failed to solve` / `exit code`, final image tags and `Digest:` / `Status:` lines
  are kept verbatim. Rust/Python tracebacks inside build output get the stack-trace cleanup.
- Tests use project-written fixtures (`docker_build_output.txt`, `docker_build_success.txt`,
  `docker_pull_output.txt`), unit + CLI + benchmark floors, and a negative test proving a
  Docker-mentioning application log is not reclassified.

### Stack-trace extension — Go, JVM, Node.js and .NET

Follow-up to M1's Rust/Python trace support, using the same `--kind stacktrace` selector.

Acceptance (all met):

- `looks_like` recognises Go panics / `fatal error:` dumps / goroutine stacks (a panic marker
  plus a real `function(...)` + tab-indented `file.go:line` frame pair), JVM traces (an
  exception `Caused by:`/`Suppressed:`/bare `pkg.SomeException:` header plus an
  `at pkg.Class.method(File.java:line)` frame), Node.js errors (an `Error`-family header plus an
  `at fn (path:line:column)` or `node:` frame) and .NET exceptions (`Unhandled exception.` or
  `System.*Exception:` plus an `at Type.Method(...)` frame).
- Library frames are removed only while at least one application frame remains: Go
  `runtime.*` / GOROOT / module-cache frames, JVM `java.*`/`javax.*`/`jdk.*`/`sun.*`/`kotlin.*`/
  `scala.*`/framework frames, Node `node:`/`internal/`/`node_modules` frames and .NET
  `System.*`/`Microsoft.*` frames. A library-only trace is returned unchanged, matching the
  Python rule that keeps the innermost frame.
- Panic/exception headers, `[signal ...]`, `goroutine N [...]`, `Caused by:`/`Suppressed:`,
  `--- End of inner exception stack trace ---`, `... N more`, `exit status N`, every user frame
  and every `file:line` location survive verbatim; removed frames collapse into the usual
  `[tokpress: N stdlib frame(s) omitted]` marker and `--no-drop-std-frames` disables removal.
- `util::is_stack_frame_line` protects the new frame shapes (`at ...`, Go `\tfile.go:line`) from
  repeat collapsing and conversation pruning.
- Unit, CLI and benchmark tests use project-written fixtures
  (`go_panic_output.txt`, `java_exception.txt`, `nodejs_stacktrace.txt`, `dotnet_exception.txt`).

### M13 — Provider-reported usage accounting and estimator calibration

Follow-up to M6's local estimator: let `stats` compare tokpress's documented heuristic with the
provider's own counts, without changing proxy behaviour.

Acceptance (all met):

- The proxy passively reads usage from generation responses and records it after the response,
  never before: OpenAI chat completions (`usage.prompt_tokens`, `usage.completion_tokens`,
  `usage.prompt_tokens_details.cached_tokens`), OpenAI Responses (`usage.input_tokens`,
  `usage.output_tokens`, `usage.input_tokens_details.cached_tokens`, including the
  `response.completed` streaming event) and Anthropic Messages (`usage` / `message.usage` with
  `input_tokens`, `output_tokens`, `cache_read_input_tokens`, including `message_start` and
  `message_delta`).
- Response bytes are forwarded verbatim and SSE chunks are flushed as they arrive; inspection is a
  read-only tap with bounded memory (4 MiB non-streaming JSON, 512 KiB per SSE line). Oversized or
  malformed bodies simply record no usage. Requests without a response or without usage still
  record the normal measurement.
- `StatsEntry` carries optional usage. The JSONL schema stays version 1: entries written before
  M13 remain readable and count as zero usage. Stored usage is a tiny numeric object; no response
  text, headers, prompts or credentials are written.
- `Totals`, text/JSON reports and CSV expose usage totals plus estimator calibration:
  `usage.requests`, `input_tokens`, `output_tokens`, `cached_input_tokens`,
  `estimated_input_tokens` and `actual_to_estimate_ratio` (provider input ÷ tokpress estimate,
  two decimals). The text report prints a `provider usage:` line and, when comparable, a
  `calibration:` line. CSV gains three trailing usage columns, empty when no provider usage was
  reported.
- Tests cover non-streaming and streaming OpenAI/Anthropic usage, chunk-split SSE events,
  usage-less responses, malformed/oversized bodies, old JSONL lines, CSV/JSON/CLI output, and
  prove response bytes and the fake credentials never change or leak.

### M14 — Configurable estimator divisor and `tokpress calibrate`

Follow-up to M13's calibration signal: make the ASCII divisor configurable everywhere and let a
command turn recorded provider usage into a concrete, safely applied setting.

Acceptance (all met):

- `tokens::estimate_with` / `measure_with` take an ASCII `chars_per_token` divisor (default 4,
  accepted range 1–16). A zero divisor from a library caller falls back to the default instead of
  panicking; values read from storage are clamped. Non-ASCII code points still cost one token.
- The divisor is selectable with `--chars-per-token <n>`, env `TOKPRESS_CHARS_PER_TOKEN` and
  `[estimate] chars_per_token`, with the usual precedence (CLI > env > file > default). It is
  threaded through `trim`, `count`, `serve`, proxy measurement, layer-1 never-grow checks and
  layer-2 prune/dedup checks. `count --json` reports the divisor it used.
- `StatsEntry` stores the divisor per entry (old lines read as 4; schema stays version 1; CSV
  columns are unchanged). `Totals::suggested_chars_per_token()` computes the weighted divisor
  `round(sum(divisor × estimate) / sum(provider input tokens))`, clamped to 1–16. `stats` text and
  JSON expose the suggestion (`usage.suggested_chars_per_token`).
- `tokpress calibrate [--json] [--apply] [--since <duration>] [--chars-per-token <n>]` reports
  provider totals, the current divisor and the suggestion. Without provider usage it exits 1 with
  a clear message (JSON uses `null`). `--apply` writes `[estimate] chars_per_token` with a
  byte-preserving edit: comments, other tables and CRLF are kept, an existing key is replaced in
  place, missing sections/files are created, the result is re-parsed before replacement, and a
  second apply is a no-op.
- Tests cover divisor math and validation, config parsing and byte-preserving writes, stats
  aggregation with old and new lines, CLI flag/env/config precedence, count/trim/serve behavior,
  calibrate text/JSON/apply/idempotency/no-usage, proxy recording, secret-free output, and prove
  cargo errors, failing tests and `file:line` locations still survive at every divisor.

### M15 — Per-provider/model estimator profiles

Follow-up to M14's single global divisor: providers and models tokenize differently, so the
recorded usage signal should be usable per profile instead of only globally.

Acceptance (all met):

- Proxy measurements carry optional, lower-cased `provider` and `model` labels. The provider comes
  from the matched path/host route or the endpoint shape; the model comes from the request JSON
  `model` field. Labels are sanitised and length-capped, never taken from prompts, headers or
  credentials. Trim entries and pre-M15 records simply have no profile. The JSONL store stays
  schema version 1, and CSV exports gain trailing `provider,model` columns (empty when absent).
- `stats` text and JSON expose `by_profile` totals (`provider/model`, request counts, token/byte
  savings and provider-usage calibration with `suggested_chars_per_token`), without changing the
  existing totals or `by_kind` groups.
- `[estimate.profiles]` accepts `provider/model` (exact), `provider/*` (provider-wide) and
  `*/model` (model-wide) keys with divisors 1–16. Resolution is exact > provider-wide >
  model-wide > global `chars_per_token`, and the resolved divisor is used for proxy measurement,
  layer-1 never-grow checks and layer-2 prune/dedup decisions.
- `tokpress calibrate --by-profile` reports one suggestion per profile from provider usage;
  `--json` exposes the same array. `--apply` writes `[estimate.profiles]` with the same
  byte-preserving, validated, idempotent edit as the global key (comments, other tables and CRLF
  kept; malformed configs never overwritten). Profiles without usage are not invented; without
  any provider usage the command exits 1 (JSON has an empty `profiles` array).
- Tests cover label sanitising, profile-key validation, config precedence, JSONL round-trip and
  old lines, stats text/JSON/CSV grouping, calibrate text/JSON/apply/idempotency/no-usage, and a
  loopback proxy proving provider/model recording plus exact/provider-wide divisor use while fake
  keys and bodies stay out of the store and logs. Existing cargo error/failing-test diagnostics
  still survive compression at every divisor.

### M16 — Optional exact token counting via a local tokenizer command

Requested 2026-11-28 as the next candidate from the M1 "optional exact tokenizer later" note.
Keep the zero-config heuristic as the default; do not bundle model vocabularies or add a large
tokenizer dependency.

Acceptance (all met):

- `tokpress count` accepts `--tokenizer-command <exe>` (also `--tokenizer-command=<exe>`), env
  `TOKPRESS_TOKENIZER_COMMAND`, and `[estimate] tokenizer_command`, with the usual precedence
  CLI > env > file > none. `--no-tokenizer-command` ignores a configured command for one run.
  Empty paths are rejected at parse time, and combining the two flags is an error.
- Protocol: tokpress writes the UTF-8 text to the executable's stdin, closes it, and reads one
  non-negative integer (surrounding whitespace allowed) from stdout. The executable is run
  directly with no shell and no arguments; wrapper scripts supply options. stderr is discarded
  so the command cannot leak input text or credentials.
- Safety limits: stdout is capped at 64 KiB and the command has a 30-second timeout. On timeout
  the whole child process group is killed on Unix, including helpers such as a shell's `sleep`.
  A missing executable, non-zero exit, timeout, oversized output, non-UTF-8 output, multiple
  lines, or a non-integer exits 1 with a clear error naming the command. The heuristic is never
  silently substituted for a configured exact tokenizer, and input/output text is never echoed.
- `count --json` adds `"tokenizer":"command"` or `"tokenizer":"heuristic"` while keeping every
  existing field. `trim`, `serve`, the proxy and calibration keep the in-process heuristic, so a
  broken external command can never break compression or a request.
- Tests use project-written fake scripts for exact byte counts, CLI/env/config precedence, the
  opt-out, missing/failing/invalid/oversized output, timeout and process-group cleanup, and
  secret-free errors. A config-driven `trim` test proves the command is not invoked and cargo
  errors, failing tests and `file:line` locations still survive compression.

### M17 — Optional Python SDK

The roadmap's remaining named candidate: a thin SDK built on the existing HTTP API and CLI,
without duplicating the compressors or bundling tokenizer data.

Acceptance (all met):

- `python/` ships a dependency-free, typed Python 3.9+ package (`tokpress-sdk`, imported as
  `tokpress`) that drives the installed binary. `Tokpress` resolves it from an explicit path,
  `TOKPRESS_BIN`, `PATH`, or a source checkout's `target/{debug,release}`; a missing binary raises
  `TokpressNotFoundError` with install hints. `config=False` passes `--no-config`, a path passes
  `--config`, and per-instance `env` is merged only into child processes, never into the caller.
- API: `trim`, `trim_bytes`, `count`, `count_details`, `version`, `run`, `serve`, `attach` and
  `environment`. `ProxySession` exposes `base_url`, `openai_base_url`, `anthropic_base_url`, `url`,
  `health`, `wait_ready`, `request`, `post_json`, `logs`, and an idempotent `stop`. `serve` starts
  `tokpress serve`, waits for the printed address and `/health`, supports `listen=127.0.0.1:0` for
  an ephemeral port, and stops only the process it started. `attach` never stops an existing proxy.
  Loopback requests deliberately ignore `http_proxy`/`https_proxy`.
- `environment()` returns exactly the setup/wrap base URLs (OpenAI `/v1`, Anthropic root,
  OpenRouter/Gemini/Groq/DeepSeek/Together prefixes) and contains no keys.
- Tests (`python/tests/test_sdk.py`, 16 cases) cover URL/env helpers, binary resolution and clear
  failures, `trim`/`count`/`version`, forced kind and divisor, config and child-env isolation,
  non-UTF-8 `trim_bytes`, input-free error messages, version sync, an OpenAI tool result compressed
  through a loopback mock upstream with `error[E0425]`, `src/lib.rs:5:9`, `test result: FAILED`,
  panic text and `tests::test_div_zero` surviving while passing tests disappear, byte-exact
  invalid-JSON pass-through, upstream HTTP errors returned without raising, Anthropic `tool_result`
  compression with `x-api-key` forwarded untouched, Anthropic SSE pass-through with provider usage
  recorded, `attach` and idempotent `stop`, and a closed-port error. Fake keys are asserted absent
  from logs and the stats store.
- `scripts/test-all.sh` requires Python 3 and runs the SDK suite after `cargo test`; CI's check job
  runs that script. `VERSION.md`, `python/pyproject.toml`, `python/tokpress/__init__.py`, README,
  packaging docs and the release tests stay in sync. README method 5 and the library section
  document the SDK; the Python README covers install, proxy sessions, trim/count, environment
  variables and security.

### M18 — Native Google Gemini API support

Follow-up to M7's `/gemini` route and M13's usage accounting: the route already
forwarded native Gemini traffic, but only OpenAI/Anthropic bodies were compressed
and only those providers reported usage. This milestone completes the advertised
Gemini path without adding a new dependency or bundling model data.

Acceptance (all met):

- The proxy recognises native `/v1beta/models/<model>:generateContent` and
  `:streamGenerateContent` paths, with or without a `/gemini` route prefix, query
  strings such as `?alt=sse`, and trailing slashes.
- Only string values inside `contents[].parts[].functionResponse.response` are
  compressed with the same layer-1 pipeline as `trim` (including nested objects and
  arrays, and a direct string response). User/model text, `functionCall.args`,
  tools, `systemInstruction`, `generationConfig`, images and all other fields stay
  semantically untouched. Invalid JSON, unsupported paths and non-shrinking bodies
  are forwarded byte for byte.
- The layer-3 prefix guard applies to Gemini `contents`; `--protect-prefix-messages`
  and `cache_control` markers inside `parts` are honoured. Layer-2 pruning and
  repeated-read dedup remain OpenAI/Anthropic-only and are documented as such.
- Request labels: the provider is `gemini` (path route or endpoint shape) and the
  model is taken from the URL `models/<name>` segment, sanitised and lower-cased;
  prompts, headers and keys never become labels. This feeds `stats --by-profile`,
  `calibrate --by-profile` and per-profile divisors.
- Provider usage is read from `usageMetadata.promptTokenCount`,
  `candidatesTokenCount` and `cachedContentTokenCount` for non-streaming JSON, SSE
  events (including chunk-split events) and JSON-array streams. Response bytes,
  status and headers are unchanged, and the existing stats/CSV/JSON reporting
  exposes the same usage fields.
- Tests use project-written fixtures and loopback mocks only: unit tests for path
  detection, model extraction, nested/string function responses, diagnostics
  survival, cache protection and never-grow; usage parser tests for JSON/SSE/array
  shapes; and proxy integration tests proving compression, exact response bytes,
  streaming SSE pass-through, `x-goog-api-key` forwarding, provider/model labels,
  usage totals, and secret-free logs and stats.

### M19 — Native Gemini layer-2 pruning and read dedup

Follow-up to M18. M18 compressed Gemini `functionResponse` strings with layer 1 but left layer 2
OpenAI/Anthropic-only because Gemini function responses carry no tool-call IDs. This milestone adds
the opt-in layer-2 steps for native Gemini without changing layer 1, streaming or usage accounting.

Acceptance (all met):

- With `--prune` / `TOKPRESS_PRUNE`, old large string values inside
  `contents[].parts[].functionResponse.response` become short stubs that keep every diagnostic
  line (errors, panic messages, failing tests, `file:line` locations, stack frames). Object keys,
  numeric fields such as `exitCode`, array structure, `name` and all non-tool fields stay in place.
  The most recent `--keep-recent <n>` results are never pruned; results with too many diagnostics
  are left completely intact.
- With `--dedup-reads` / `TOKPRESS_DEDUP_READS`, byte-identical repeated read responses become
  `[tokpress: already read above at message N; identical file content omitted]`. Because Gemini
  has no call IDs, a response is linked to a file only when its tool name maps to exactly one
  read path in the conversation; ambiguous names, non-read tools, changed content and explicit
  `error` / `isError` responses are never deduplicated.
- Both steps remain off by default, honour the layer-3 Gemini cache boundary (`cache_control`
  markers in `parts` and `--protect-prefix-messages`), and are rejected unless the complete body
  is smaller in both estimated tokens and bytes. Invalid JSON, unsupported paths and
  non-shrinking bodies are still forwarded byte for byte.
- Proxy integration tests prove the stubs reach a loopback upstream, the response bytes and
  `x-goog-api-key` header are untouched, stats record `pruned_results` / `deduped_reads`, and no
  credential, prompt or diagnostic text appears in logs or the store. A CLI `serve` test proves
  the command-line flags reach the Gemini path. Unit tests cover disabled defaults, error
  responses, ambiguous paths, cache protection, never-grow and diagnostics survival.

### M20 — Layer 1 extension: TypeScript/ESLint/Ruff/mypy diagnostics

Follow-up to M1's generic log compressor. Compiler and linter output is common in
agent tool results, and its source excerpts repeat the location that the diagnostic
header already contains. This milestone removes only those excerpts.

Acceptance (all met):

- `tokpress trim` auto-detects and compresses TypeScript (`tsc --pretty`), ESLint
  stylish, Ruff and mypy reports, and `--kind diagnostics` forces the compressor
  (also accepted in `[trim] kind`, `TOKPRESS_KIND` and `stats --kind` filters).
- Only diagnostic source excerpts are removed: tsc's numbered code line and caret
  underline, and Ruff's gutter/source/caret lines. Every diagnostic header, error
  or warning message, note, help line, `file:line:column` location and summary is
  kept verbatim. A source line that itself looks like a diagnostic (for example a
  `throw new Error(...)` line) is retained. Removed lines become one counted
  `[tokpress: N diagnostic context line(s) omitted]` marker.
- Detection is conservative: it requires a real tool header plus excerpt lines or
  a known tool summary, so a generic application log containing `error` is not
  reclassified. ESLint's stylish and mypy's default formats have no source
  excerpt, so they are detected and passed through byte-identically.
- The lossy step is configurable and on by default: `--no-drop-diagnostic-context`,
  `TOKPRESS_DROP_DIAGNOSTIC_CONTEXT` and `[trim] drop_diagnostic_context = false`
  keep every excerpt. The never-grow guard still applies in both modes.
- Unit, CLI, proxy and benchmark tests use project-written fixtures
  (`tsc_output.txt`, `ruff_output.txt`, `eslint_output.txt`, `mypy_output.txt`) and
  prove error codes, messages, locations and summaries survive. Measured with the
  real pipeline: tsc **136 → 93 estimated tokens (−31.6%)** and **541 → 372 bytes
  (−31.2%)**; Ruff **162 → 119 (−26.5%)** and **646 → 474 bytes (−26.6%)**. The
  expanded 27-fixture corpus measures **7,418 → 4,934 estimated tokens (−33.5%)**
  and **29,497 → 19,687 bytes (−33.3%)**; the ESLint and mypy fixtures are
  deliberately reported as 0.0% because they have no excerpt to remove.

### M21 — Layer 1 extension: Gradle, Maven and sbt build logs

Follow-up to M1's generic log compressor and M12's container logs. JVM build output is common in
agent tool results (Android, Kotlin, Java, Scala, Spring), and a cold build prints mostly
transient progress even when it fails. This milestone removes only that progress and keeps the
diagnostics that explain the result.

Acceptance (all met):

- `tokpress trim` auto-detects and compresses Gradle, Maven and sbt output, and
  `--kind build` forces the compressor (also accepted in `[trim] kind`, `TOKPRESS_KIND` and
  `stats --kind` filters).
- Only transient progress is removed: wrapper/daemon startup, dependency downloads, artifact
  transforms, configuration-cache bookkeeping, `> Task` execution, Maven plugin scan/download/
  compiler/resource-copy progress, surefire passing test-class starts, sbt launcher/loading/
  resolution/compilation progress and passing ScalaTest rows. Removed lines become one counted
  `[tokpress: N build progress line(s) omitted]` marker at the top.
- Every diagnostic and result survives: Kotlin `e:`/`w:` lines, Java compiler errors with source
  excerpt and caret, `[ERROR]`/`[WARNING]` rows, `* What went wrong:`, `Execution failed for
  task`, `Could not resolve/download/find`, `* Try:` and stack-trace hints, failing
  `> Task ... FAILED` lines, surefire `Tests run:` details, sbt `*** FAILED ***` rows,
  `BUILD SUCCESSFUL`/`BUILD FAILED`, `[INFO] BUILD SUCCESS`/`BUILD FAILURE`, reactor summaries,
  `[success] Total time:` and `[error] Failed: Total ...` summaries. A failed build that contains
  a JVM traceback gets the same stack-frame cleanup as `--kind stacktrace`; application frames
  and `file:line` locations are kept.
- Detection is conservative: a real Gradle/Maven/sbt marker plus at least two removable progress
  lines, so an application log that merely mentions Gradle, Maven or `[INFO] Downloading` stays
  with the generic log compressor.
- The never-grow guard still applies in both modes, and `--no-drop-passing-tests` keeps passing
  Maven test-class starts and sbt ScalaTest rows. Gradle task lines are build progress (like
  cargo's `Compiling` lines) and stay removed.
- Unit, CLI, proxy and benchmark tests use project-written fixtures (`gradle_build_output.txt`,
  `gradle_build_failure.txt`, `maven_build_output.txt`, `maven_build_failure.txt`,
  `sbt_build_output.txt`) and prove error codes, failing test names, messages, locations and
  summaries survive. Measured with the real pipeline: Gradle success **410 → 201 estimated tokens
  (−51.0%)** and **1,637 → 801 bytes (−51.1%)**; Gradle failure **328 → 278 (−15.2%)** and
  **1,310 → 1,110 bytes (−15.3%)**; Maven success **646 → 384 (−40.6%)** and **2,584 → 1,535
  bytes (−40.6%)**; Maven failure **1,178 → 501 (−57.5%)** and **4,710 → 2,004 bytes (−57.5%)**;
  sbt **419 → 254 (−39.4%)** and **1,676 → 1,013 bytes (−39.6%)**. The expanded 32-fixture corpus
  measures **10,399 → 6,552 estimated tokens (−37.0%)** and **41,414 → 26,150 bytes (−36.9%)**.

### M22 — Layer 1 extension: Terraform and OpenTofu logs

Follow-up to M1's generic log compressor and M12/M21's tool-specific layers. `terraform plan` and
`apply` print a refresh and wait line per resource; a cold run can be mostly progress even when the
plan fails. This milestone removes only that progress.

Acceptance (all met):

- `tokpress trim` auto-detects Terraform and OpenTofu `init`, `plan` and `apply` output, and
  `--kind terraform` forces the compressor (also accepted in `[trim] kind`, `TOKPRESS_KIND` and
  `stats --kind` filters). Detection needs a real Terraform/OpenTofu marker plus at least two
  removable progress lines, so an application log that merely mentions Terraform stays generic.
- Only transient progress is removed: provider discovery/install/checksum lines, lock-file
  paragraph, `Reading...`, `Refreshing state...`, `Creating...`, `Still ...` wait timers and
  `* complete after ...` rows. Removed lines become one counted
  `[tokpress: N terraform progress line(s) omitted]` marker at the top.
- Everything explaining the result survives verbatim: the full plan (resource comments,
  `+ create`/`~ update in-place`, attribute changes and `# forces replacement`), every
  `Error:`/`Warning:` block with `on file.tf line N:` locations and source excerpts, box-drawing
  diagnostic context, and `Plan:`, `Apply complete!`, `Destroy complete!`, `No changes.` and
  `Outputs:` summaries. A provider panic inside an apply gets the existing stack-frame cleanup.
- The lossy step is configurable and on by default: `--no-drop-terraform-progress`,
  `TOKPRESS_DROP_TERRAFORM_PROGRESS=false` and `[trim] drop_terraform_progress = false` keep every
  progress line byte for byte. CLI > env > config > default precedence is tested. The never-grow
  guard applies in both modes.
- Unit, CLI, proxy and benchmark tests use project-written fixtures
  (`terraform_init_output.txt`, `terraform_plan_output.txt`, `terraform_plan_failure.txt`,
  `terraform_apply_output.txt`) and prove error blocks, `file:line` locations, failing changes,
  resource changes and summaries survive. Measured with the real pipeline: init **269 → 184
  estimated tokens (−31.6%)** and **1,073 → 736 bytes (−31.4%)**; plan **287 → 214 (−25.4%)** and
  **1,146 → 854 bytes (−25.5%)**; failure **222 → 206 (−7.2%)** and **876 → 814 bytes (−7.1%)**;
  apply **142 → 37 (−73.9%)** and **565 → 146 bytes (−74.2%)**. The expanded 36-fixture corpus
  measures **11,319 → 7,193 estimated tokens (−36.5%)** and **45,074 → 28,700 bytes (−36.3%)**.

### M23 — Layer 1 extension: kubectl rollout, apply, describe and port-forward logs

Follow-up to M1's generic log compressor and M12/M21/M22's tool-specific layers. A
`kubectl rollout status` prints a wait line every few seconds, `kubectl apply` prints an
`unchanged` line for every object that needs no write, `kubectl describe` prints a normal
lifecycle event for each container step and `kubectl port-forward` prints one row per
connection. This milestone removes only that progress.

Acceptance (all met):

- `tokpress trim` auto-detects kubectl rollout/apply/describe/port-forward output and
  `--kind kubernetes` forces the compressor (also accepted in `[trim] kind`, `TOKPRESS_KIND`
  and `stats --kind` filters). Detection needs a real kubectl marker plus at least two
  removable progress lines, so an application log that merely mentions Kubernetes stays
  generic.
- Only transient progress is removed: `Waiting for ... rollout to finish:` timers,
  `<kind>/<name> unchanged` apply results, normal `Scheduled`/`Pulling`/`Pulled`/`Created`/
  `Started` lifecycle events and `Handling connection for <port>` rows. Removed lines become
  one counted `[tokpress: N kubernetes progress line(s) omitted]` marker at the top.
- Everything explaining the result survives verbatim: `created`/`configured`/`deleted`
  results, rollout success summaries, every `Warning` event (`BackOff`, `Unhealthy`,
  `FailedMount`, ...), probe failures and `file:line` log locations, container state/reason,
  exit codes, `Conditions:` rows, `Error from server (...)` blocks with their detail lines
  and the local `Forwarding from ...` port-forward address. A controller crash inside the
  output gets the existing stack-frame cleanup.
- The lossy step is configurable and on by default: `--no-drop-kubernetes-progress`,
  `TOKPRESS_DROP_KUBERNETES_PROGRESS=false` and `[trim] drop_kubernetes_progress = false`
  keep the progress. CLI > env > config > default precedence is tested. The never-grow guard
  applies in both modes.
- Unit, CLI, proxy and benchmark tests use project-written fixtures
  (`kubectl_rollout_output.txt`, `kubectl_apply_failure.txt`,
  `kubectl_describe_failure.txt`, `kubectl_portforward_output.txt`) and prove warnings,
  conflicts, error blocks, `file:line` locations and summaries survive while progress goes.
  Measured with the real pipeline: rollout **250 → 35 estimated tokens (−86.0%)** and
  **998 → 138 bytes (−86.2%)**; apply **193 → 165 (−14.5%)** and **772 → 660 bytes
  (−14.5%)**; describe **530 → 410 (−22.6%)** and **2120 → 1640 bytes (−22.6%)**;
  port-forward **105 → 35 (−66.7%)** and **420 → 140 bytes (−66.7%)**. The expanded
  40-fixture corpus measures **12,397 → 7,838 estimated tokens (−36.8%)** and
  **49,384 → 31,278 bytes (−36.7%)**.

### M24 — Layer 1 extension: CMake, Ninja/Meson and MSVC native build logs

Follow-up to M1's generic log compressor and M12/M21–M23's tool-specific layers. Native C/C++
builds are common in agent tool results (CMake projects, Meson/Ninja, Windows/MSVC), and a cold
configure/build prints mostly probe and per-object progress even when compilation fails. This
milestone removes only that progress.

Acceptance (all met):

- `tokpress trim` auto-detects CMake configure/build output, Ninja (including the Meson configure
  preamble) and MSVC/MSBuild output, and `--kind native` forces the compressor (also accepted in
  `[trim] kind`, `TOKPRESS_KIND` and `stats --kind` filters). Detection needs a real
  CMake/Meson/Ninja/MSVC marker plus at least two removable progress lines, so an application log
  that merely mentions CMake or prints a `[ 10%]` row stays generic.
- Only transient progress is removed: CMake compiler-identification/detection/check probes,
  `-- Looking for ...` / `-- Performing Test ...` / `-- Check size of ...`, per-object
  `[ NN%] Building/Linking/Copying/...` rows, Meson's configure preamble, Ninja `[n/m]
  Compiling/Linking/...` rows, and MSVC banner, project-start, `Compiling...`, source-name and
  `Generating Code...` rows. Removed lines become one counted
  `[tokpress: N native build progress line(s) omitted]` marker at the top.
- Everything explaining the result survives verbatim: GCC/Clang `error:`/`warning:`/`note:`
  diagnostics with source excerpts and carets, MSVC `error Cxxxx`/`warning Cxxxx` rows and
  `file(line,column)` locations, linker errors (`undefined reference to ...`, `collect2: error:`),
  failing `make`/`ninja` rows, CMake `-- Configuring done` / `-- Generating done` /
  `-- Build files have been written to:` / `-- Found ...` / `-- Could NOT find ...` results, the
  final `[100%] Built target ...` row, and MSVC `Build FAILED.` / `Build succeeded.` /
  `========== Build: ... ==========` / `Time Elapsed ...` summaries. A configure script or test
  run that prints a Python/JVM/Node traceback gets the existing stack-frame cleanup, keeping user
  frames and `file:line` locations.
- The lossy step is configurable and on by default: `--no-drop-native-progress`,
  `TOKPRESS_DROP_NATIVE_PROGRESS=false` and `[trim] drop_native_progress = false` keep every
  progress line byte for byte. CLI > env > config > default precedence is tested. The never-grow
  guard applies in both modes.
- Unit, CLI, proxy and benchmark tests use project-written fixtures
  (`cmake_build_output.txt`, `cmake_build_failure.txt`, `ninja_build_output.txt`,
  `msvc_build_failure.txt`) and prove compiler errors/warnings, notes, source excerpts, linker
  errors, `file:line` locations and build summaries survive. Measured with the real pipeline:
  CMake success **311 → 113 estimated tokens (−63.7%)** and **1,243 → 451 bytes (−63.7%)**;
  CMake failure **300 → 233 (−22.3%)** and **1,199 → 929 bytes (−22.5%)**; Ninja/Meson
  **305 → 54 (−82.3%)** and **1,220 → 215 bytes (−82.4%)**; MSVC failure **350 → 262 (−25.1%)**
  and **1,398 → 1,045 bytes (−25.3%)**. The expanded 44-fixture corpus measures
  **13,663 → 8,500 estimated tokens (−37.8%)** and **54,444 → 33,918 bytes (−37.7%)**.

### M25 — Layer 1 extension: frontend bundler build logs

Follow-up to M1's generic log compressor and M12/M20–M24's tool-specific layers. A
cold `vite build`, `webpack` or `next build` is mostly banners, phase lines and per-module
inventories even when it fails. This milestone removes only that progress and completes the
bundler support that had been added without a milestone entry, tests for every advertised tool,
benchmark cases, measured numbers and documentation.

Acceptance (all met):

- `tokpress trim` auto-detects Vite, webpack, Next.js, Rollup, Astro, Nuxt and Parcel output, and
  `--kind frontend` forces the compressor (also accepted in `[trim] kind`, `TOKPRESS_KIND` and
  `stats --kind`). Detection requires a real bundler marker plus at least two removable progress
  lines, so an application log that merely mentions Vite or webpack stays generic.
- Only transient progress is removed: tool banners, phase lines (`transforming...`,
  `rendering chunks...`, `Collecting page data`, `ℹ Building client`, `▶ page`, parcel phase
  banners and progress bars), module inventories and timing/probe rows. Removed lines become one
  counted `[tokpress: N frontend build progress line(s) omitted]` marker at the top.
- Everything explaining the result survives verbatim: `ERROR in ...`, `[vite:...]`,
  `[!]`/`(!)`, `@parcel/...`, `Failed to compile.`, `Type error:`, `Module not found:`,
  webpack warnings and `asset` rows, emitted `dist/` sizes, Next.js `✓` phase results and route
  tables, Astro's failing page, Nuxt/Parcel build summaries, every `file:line:column` location and
  code-frame caret, and final build summaries (`webpack ... compiled ...`, `✓ built in ...`,
  `created ... in ...`, `✨ Build complete`, `✔ Client/Server built in ...`). An embedded Node.js
  plugin traceback gets the existing stack-frame cleanup.
- The lossy step is on by default and independently configurable with
  `--no-drop-frontend-progress`, `TOKPRESS_DROP_FRONTEND_PROGRESS=false` and
  `[trim] drop_frontend_progress = false`, with CLI > env > config > default precedence. With the
  step off, a fixture is passed through byte for byte; the never-grow guard applies in both modes.
- Unit, CLI, proxy and benchmark tests use project-written fixtures (`webpack_build_success.txt`,
  `vite_build_success.txt`, `vite_build_failure.txt`, `nextjs_build_failure.txt`,
  `rollup_build_failure.txt`, `astro_build_failure.txt`, `nuxt_build_success.txt`,
  `parcel_build_failure.txt`) and prove errors, failing pages, messages, locations and summaries
  survive while progress goes. The proxy tests cover an OpenAI tool message (Vite) and an
  Anthropic `tool_result` (Astro), with fake keys forwarded untouched and absent from logs/store.
  Measured with the real pipeline: webpack **315 → 140 estimated tokens (−55.6%)** and
  **1,257 → 560 bytes (−55.4%)**; Vite success **99 → 81 (−18.2%)** and **389 → 316 bytes
  (−18.8%)**; Vite failure **258 → 239 (−7.4%)** and **1,030 → 955 bytes (−7.3%)**; Next.js
  **179 → 120 (−33.0%)** and **710 → 475 bytes (−33.1%)**; Rollup **129 → 128 (−0.8%)** and
  **514 → 509 bytes (−1.0%)**; Astro **139 → 110 (−20.9%)** and **552 → 435 bytes (−21.2%)**;
  Nuxt **70 → 33 (−52.9%)** and **271 → 129 bytes (−52.4%)**; Parcel **156 → 136 (−12.8%)**
  and **622 → 544 bytes (−12.5%)**. The rollup fixture honestly reports a near-zero saving
  because its two progress lines are shorter than the counted marker. The expanded 52-fixture
  corpus measures **15,008 → 9,487 estimated tokens (−36.8%)** and **59,789 → 37,841 bytes
  (−36.7%)**.

### M26 — Layer 1 extension: Ruby toolchain logs

Follow-up to M1's generic log compressor and M12/M20–M25's tool-specific layers. A cold
`bundle install`, a failing RSpec suite or a RuboCop run is mostly a progress line per gem,
example or inspected file even when the command failed. This milestone removes only that
progress and completes Ruby toolchain support with fixtures, benchmarks, docs and measured
numbers.

Acceptance (all met):

- `tokpress trim` auto-detects Bundler install/resolve logs, RSpec reports, RuboCop reports and
  Rake/Ruby task output, and `--kind ruby` forces the compressor (also accepted in `[trim] kind`,
  `TOKPRESS_KIND` and `stats --kind`). Detection needs a real Ruby tool marker plus at least two
  removable progress lines, so an application log that merely mentions RSpec or Bundler stays
  generic.
- Only transient progress is removed: per-gem `Fetching`/`Installing`/`Using` rows, the
  `Resolving dependencies...` banner, RSpec/RuboCop dot runs and `Finished in ...` timing,
  `Inspecting N files` and Rake `** Invoke`/`** Execute` rows. Removed lines become one counted
  `[tokpress: N ruby progress line(s) omitted]` marker at the top.
- Everything explaining the result survives verbatim: Bundler resolution failures and
  `Bundle complete!`, RSpec's `Failures:`/`Failure/Error:`/`Failed examples:` blocks with every
  failing example and `# ./spec/...:line:in` backtrace frame, RuboCop's
  `path.rb:line:column: C/W/E: ...` headers with message, source excerpt, caret and
  `files inspected` summary, Rake's `rake aborted!`, exception, `file:line` frames and
  `Tasks: TOP =>` summary. Ruby backtrace frames are also protected from repeat collapse and
  layer-2 pruning. A traceback embedded in Ruby tool output goes through the existing
  stack-frame cleanup.
- The lossy step is on by default and independently configurable with
  `--no-drop-ruby-progress`, `TOKPRESS_DROP_RUBY_PROGRESS=false` and
  `[trim] drop_ruby_progress = false`, with CLI > env > config > default precedence. With the
  step off, fixtures are passed through byte for byte; the never-grow guard applies in both
  modes.
- Unit, CLI, proxy and benchmark tests use project-written fixtures
  (`bundle_install_output.txt`, `bundle_install_failure.txt`, `rspec_output.txt`,
  `rubocop_output.txt`, `rake_failure.txt`) and prove errors, failing examples, offenses,
  `file:line` locations and summaries survive while progress goes. Proxy tests cover an OpenAI
  tool message (RSpec) and an Anthropic `tool_result` (RuboCop), with fake keys forwarded
  untouched and absent from logs/store. Measured with the real pipeline: Bundler success
  **229 → 45 estimated tokens (−80.3%)** and **914 → 178 bytes (−80.5%)**; Bundler failure
  **102 → 68 (−33.3%)** and **406 → 270 bytes (−33.5%)**; RSpec **245 → 220 (−10.2%)** and
  **978 → 878 bytes (−10.2%)**; RuboCop **97 → 91 (−6.2%)** and **387 → 362 bytes (−6.5%)**;
  Rake **105 → 86 (−18.1%)** and **420 → 343 bytes (−18.3%)**. The RuboCop fixture honestly
  reports a small saving because its two progress lines are shorter than the counted marker.
  The expanded 57-fixture corpus measures **15,786 → 9,997 estimated tokens (−36.7%)** and
  **62,894 → 39,872 bytes (−36.6%)**.


### M27 — Layer 1 extension: SwiftPM and Xcode build/test logs

Follow-up to M1's generic log compressor and M12/M20–M26's tool-specific layers. A
cold `swift build` or `xcodebuild` is mostly a compile-step row per source, a
resolution row per package and a `started`/`passed` row per XCTest case even when
the build or test run fails. This milestone removes only that progress.

Acceptance (all met):

- `tokpress trim` auto-detects SwiftPM (`swift build`, `swift test`) and Xcode
  (`xcodebuild`) output and `--kind swift` forces the compressor (also accepted in
  `[trim] kind`, `TOKPRESS_KIND` and `stats --kind`). Detection needs a real
  Swift/Xcode marker plus at least two removable progress lines, so an application
  log that merely mentions Swift stays generic.
- Only transient progress is removed: `[n/m] Compiling/Emitting/Linking/...`
  counters, package fetch/clone/version-resolution chatter, `Building for ...`,
  xcodebuild step banners (`Check dependencies`, `CreateBuildDirectory`,
  `CompileSwiftSources`, `CompileAssetCatalog`, `ProcessInfoPlistFile`, ...), and
  XCTest `started`/`passed` and Swift Testing green-check rows. Removed lines
  become one counted `[tokpress: N swift progress line(s) omitted]` marker at the
  top. The `The following build commands failed:` block is kept verbatim.
- Every diagnostic and result survives verbatim: Swift compiler errors, warnings
  and notes with `file.swift:line:column` locations and source/caret excerpts,
  `=== BUILD TARGET ... ===`, `** BUILD FAILED **` / `** BUILD SUCCEEDED **`,
  failing XCTest cases with their assertion and `file:line`, `Executed N tests,
  with M failures ...` summaries, `Build complete!` and the package-resolution
  result. A traceback embedded in a build step gets the existing stack-frame
  cleanup.
- The lossy step is on by default and independently configurable with
  `--no-drop-swift-progress`, `TOKPRESS_DROP_SWIFT_PROGRESS=false` and
  `[trim] drop_swift_progress = false`, with CLI > env > config > default
  precedence. With the step off, fixtures are passed through byte for byte; the
  never-grow guard applies in both modes.
- Unit, CLI, proxy and benchmark tests use project-written fixtures
  (`swift_build_success.txt`, `swift_build_failure.txt`, `xcodebuild_failure.txt`,
  `swift_test_failure.txt`) and prove errors, warnings, failing cases, messages,
  `file:line` locations, carets, failed-command lists and summaries survive while
  progress goes. Proxy tests cover an OpenAI tool message (Swift compiler failure)
  and an Anthropic `tool_result` (xcodebuild failure), with fake keys forwarded
  untouched and absent from logs/store. Measured with the real pipeline: SwiftPM
  success **326 → 67 estimated tokens (−79.4%)** and **1,303 → 268 bytes (−79.4%)**;
  SwiftPM failure **159 → 92 (−42.1%)** and **634 → 368 bytes (−42.0%)**;
  xcodebuild failure **298 → 194 (−34.9%)** and **1,189 → 773 bytes (−35.0%)**;
  XCTest failure **232 → 116 (−50.0%)** and **928 → 462 bytes (−50.2%)**. The
  expanded 61-fixture corpus measures **16,801 → 10,466 estimated tokens (−37.7%)**
  and **66,948 → 41,743 bytes (−37.6%)**.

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
- 2026-11-28: **M27 complete — SwiftPM / Xcode build and test logs via `--kind swift`.** All numbered milestones through M26 were already ticked, so this completes the next coherent layer-1 chunk: Swift/iOS tool output is common in agent tool results and a cold `swift build` or `xcodebuild` is mostly compile-step, package-resolution and XCTest progress even when it fails. Added the `swift` compressor and `--kind swift` (also `[trim] kind`, `TOKPRESS_KIND` and `stats --kind`). Only `[n/m]` compile counters, package fetch/version chatter, `Building for ...`, xcodebuild step banners and XCTest started/passed rows are counted and removed with one marker at the top; the `The following build commands failed:` block is always kept. Kept verbatim: Swift compiler errors/warnings/notes with `file.swift:line:column` locations and caret excerpts, `=== BUILD TARGET ... ===`, `** BUILD FAILED **`, failing XCTest cases with assertions and `file:line`, `Executed N tests, with M failures` summaries and `Build complete!`. Detection needs a real Swift/Xcode marker plus two progress lines, so an application log that merely mentions Swift is not reclassified. The step is on by default and independently configurable with `--no-drop-swift-progress`, `TOKPRESS_DROP_SWIFT_PROGRESS` and `[trim] drop_swift_progress = false`; never-grow still applies. Added four project-written fixtures, 8 compressor unit tests, 1 detection/negative test, 1 CLI parse test, 1 config test, 4 CLI integration tests, 2 loopback proxy tests and 4 benchmark cases with survival assertions in both `bench.rs` files. Measured with the real pipeline: SwiftPM success **326 → 67 estimated tokens (−79.4%)** and **1,303 → 268 bytes (−79.4%)**; SwiftPM failure **159 → 92 (−42.1%)** and **634 → 368 bytes (−42.0%)**; xcodebuild failure **298 → 194 (−34.9%)** and **1,189 → 773 bytes (−35.0%)**; XCTest failure **232 → 116 (−50.0%)** and **928 → 462 bytes (−50.2%)**. The expanded 61-fixture corpus measures **16,801 → 10,466 estimated tokens (−37.7%)** and **66,948 → 41,743 bytes (−37.6%)**. README, `config.example.toml`, help and env docs are in sync. Suite now has **613 Rust tests** (447 unit, 2 benchmark, 66 CLI, 20 packaging, 41 proxy, 11 release, 8 setup, 1 smoke, 5 transparent, 11 wrap, 1 doctest) plus 16 Python SDK tests. `cargo fmt --all`, `cargo build --workspace`, `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` are green; tests use project-written fixtures, loopback mocks and fake keys only, and no secrets appear in output, logs or the stats store. Next: no numbered milestone remains open; further work needs explicit owner approval.
- 2026-11-28: **M26 complete — Bundler/RSpec/RuboCop/Rake Ruby toolchain logs via `--kind ruby`.** All numbered milestones were already ticked, so this completes the next coherent layer-1 chunk: Ruby tool output is common in agent tool results and a cold install/test/lint run is mostly a progress line per gem, example or inspected file even when it fails. Added the `ruby` compressor and `--kind ruby` (also `[trim] kind`, `TOKPRESS_KIND` and `stats --kind`). Only per-gem `Fetching`/`Installing`/`Using` rows, the resolution banner, RSpec/RuboCop dot runs and `Finished in ...` timing, `Inspecting N files` and Rake `** Invoke`/`** Execute` rows are removed with one counted marker at the top. Kept verbatim: Bundler resolution errors and `Bundle complete!`, every RSpec `Failures:`/`Failure/Error:`/`Failed examples:` entry with failing examples and `# ./spec/...:line:in` frames, RuboCop `path.rb:L:C: C/W/E` offense headers with message/source/caret and `files inspected` summaries, and Rake `rake aborted!`, exceptions, `file:line` frames and `Tasks: TOP =>` summaries. Added Ruby backtrace protection to `util::is_stack_frame_line` so those frames also survive repeat collapse and layer-2 pruning. Detection needs a real Ruby tool marker plus two progress lines, so an application log that merely mentions RSpec or Bundler is not reclassified. The step is on by default and independently configurable with `--no-drop-ruby-progress`, `TOKPRESS_DROP_RUBY_PROGRESS` and `[trim] drop_ruby_progress = false`; never-grow still applies. Added five project-written fixtures, 9 compressor unit tests, 1 detection/negative test, 1 CLI parse test, 1 config test, 4 CLI integration tests, 2 loopback proxy tests and 5 benchmark cases with survival assertions in both `bench.rs` files. Measured with the real pipeline: Bundler success **229 → 45 estimated tokens (−80.3%)** and **914 → 178 bytes (−80.5%)**; Bundler failure **102 → 68 (−33.3%)** and **406 → 270 bytes (−33.5%)**; RSpec **245 → 220 (−10.2%)** and **978 → 878 bytes (−10.2%)**; RuboCop **97 → 91 (−6.2%)** and **387 → 362 bytes (−6.5%)**; Rake **105 → 86 (−18.1%)** and **420 → 343 bytes (−18.3%)**. The RuboCop fixture honestly reports a small saving because its two progress lines are shorter than the counted marker. The expanded 57-fixture corpus measures **15,786 → 9,997 estimated tokens (−36.7%)** and **62,894 → 39,872 bytes (−36.6%)**. Help, README (layers, examples, defaults, env table, kind list, status, measured table), `config.example.toml` and this ROADMAP are in sync. Suite now has **596 Rust tests** (436 unit, 2 benchmark, 62 CLI, 20 packaging, 39 proxy, 11 release, 8 setup, 1 smoke, 5 transparent, 11 wrap, 1 doctest) plus 16 Python SDK tests. `cargo fmt --all`, `cargo build --workspace`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and `sh scripts/test-all.sh` are green; tests use project-written fixtures, loopback mocks and fake keys only, and no credential appears in output, logs or the stats store. Next: no numbered milestone remains open; further work needs explicit owner approval.
- 2026-11-28: **M25 complete — frontend bundler build logs (Vite, webpack, Next.js, Rollup, Astro, Nuxt, Parcel).** All numbered milestones were already ticked, so this completes the next coherent layer-1 chunk: the frontend compressor existed but had no milestone entry, no benchmark cases or measured numbers, no docs, and advertised Astro/Nuxt/Parcel support without fixtures. Added project-written `astro_build_failure.txt`, `nuxt_build_success.txt` and `parcel_build_failure.txt`, plus unit tests for all three (progress gone, failing page/source location/`file:line`/caret/error/summary kept, byte-identical with the step off), CLI coverage for auto-detection and all eight fixtures, `TOKPRESS_KIND=frontend` and `stats --kind frontend`, an Anthropic `tool_result` proxy test for Astro alongside the existing OpenAI/Vite proxy test, and frontend benchmark cases plus survival assertions in both `bench.rs` files. Help, README (layers, examples, defaults, env table, kind list, status), `config.example.toml` and this ROADMAP are in sync. Measured with the real pipeline: webpack **315 → 140 estimated tokens (−55.6%)** and **1,257 → 560 bytes (−55.4%)**; Vite success **99 → 81 (−18.2%)** and **389 → 316 bytes (−18.8%)**; Vite failure **258 → 239 (−7.4%)** and **1,030 → 955 bytes (−7.3%)**; Next.js **179 → 120 (−33.0%)** and **710 → 475 bytes (−33.1%)**; Rollup **129 → 128 (−0.8%)** and **514 → 509 bytes (−1.0%)**; Astro **139 → 110 (−20.9%)** and **552 → 435 bytes (−21.2%)**; Nuxt **70 → 33 (−52.9%)** and **271 → 129 bytes (−52.4%)**; Parcel **156 → 136 (−12.8%)** and **622 → 544 bytes (−12.5%)**. The expanded 52-fixture corpus measures **15,008 → 9,487 estimated tokens (−36.8%)** and **59,789 → 37,841 bytes (−36.7%)**. Suite now has **578 Rust tests** (424 unit, 2 benchmark, 58 CLI, 20 packaging, 37 proxy, 11 release, 8 setup, 1 smoke, 5 transparent, 11 wrap, 1 doctest) plus 16 Python SDK tests. `cargo fmt --all --check`, `cargo build --workspace`, `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` are green; fixtures, loopback mocks and fake keys only, with no credentials in logs, output or the stats store. Next: no numbered milestone remains open; further work needs explicit owner approval.
- 2026-11-28: **Verification fix: green fmt/clippy after the frontend extension.** Two
  verification failures were reported and fixed without weakening or deleting any test or
  touching AGENTS.md/LICENSE/NOTICE. (1) `cargo fmt --all --check` flagged the long
  `--drop-frontend-progress` argument list in `crates/tokpress/tests/cli.rs`; reformatted with
  `cargo fmt --all`. (2) `cargo clippy --workspace --all-targets -- -D warnings` rejected the
  then-unused `VITE_FAILURE` fixture constant in `crates/tokpress/tests/proxy.rs` as dead code;
  instead of deleting it, added the loopback integration test
  `frontend_tool_output_is_compressed_and_keeps_errors_secret_free`, which proves that a Vite
  production build failure is shrunk by the proxy while the `[vite:build-import-analysis]` error,
  the `file: /home/dev/app/src/components/Chart.tsx:12:9` location, the code-frame caret and the
  `error during build:` / `Error: Failed to parse ...` messages all survive verbatim, that savings
  are recorded, and that the fake key and diagnostic text never appear in logs or the stats store.
  All four checks are green: `cargo fmt --all --check`, `cargo build --workspace`,
  `cargo test --workspace` (**573 Rust tests**: 421 unit, 2 benchmark, 57 CLI, 20 packaging,
  36 proxy, 11 release, 8 setup, 1 smoke, 5 transparent, 11 wrap, 1 doctest, plus 16 Python SDK
  tests) and `cargo clippy --workspace --all-targets -- -D warnings`. No numbered milestone is
  open; further work needs explicit owner approval.
- 2026-11-28: **M24 complete — CMake, Ninja/Meson and MSVC native C/C++ build logs.** All
  numbered milestones were already ticked, so this is the next coherent layer-1 chunk: native
  builds are common agent tool output and a cold configure/build is mostly probe and per-object
  progress even when compilation fails. Added the `native` compressor and `--kind native` (also
  `[trim] kind`, `TOKPRESS_KIND` and `stats --kind`). Only CMake compiler-identification/
  detection/check probes, `-- Looking for ...` / `-- Performing Test ...` / `-- Check size of ...`,
  per-object `[ NN%] Building/Linking/Copying/...` rows, Meson's configure preamble, Ninja
  `[n/m] Compiling/Linking/...` rows and MSVC banner/project-start/`Compiling...`/source-name/
  `Generating Code...` rows are counted and removed with one marker at the top. Kept verbatim:
  GCC/Clang `error:`/`warning:`/`note:` diagnostics with source excerpts and carets, MSVC
  `error Cxxxx`/`warning Cxxxx` rows and `file(line,column)` locations, linker errors
  (`undefined reference to ...`, `collect2: error:`), failing `make`/`ninja` rows, CMake
  `-- Configuring done` / `-- Generating done` / `-- Build files have been written to:` /
  `-- Found ...` / `-- Could NOT find ...` results, the final `[100%] Built target ...` row, and
  MSVC `Build FAILED.` / `Build succeeded.` / `========== Build: ... ==========` / `Time Elapsed`
  summaries; a Python/JVM/Node traceback inside a configure or test step gets the existing
  stack-frame cleanup. Detection needs a real CMake/Meson/Ninja/MSVC marker plus two progress
  lines, so an application log that merely mentions CMake or prints a `[ 10%]` row is not
  reclassified. The step is on by default and independently configurable with
  `--no-drop-native-progress`, `TOKPRESS_DROP_NATIVE_PROGRESS` and
  `[trim] drop_native_progress = false`; never-grow still applies. Added four project-written
  fixtures, 9 compressor unit tests, 1 detection/negative test, 1 config test, 1 CLI parse test,
  3 CLI integration tests, 1 loopback proxy test and 4 benchmark cases. Measured with the real
  pipeline: CMake success **311 → 113 estimated tokens (−63.7%)** and **1,243 → 451 bytes
  (−63.7%)**; CMake failure **300 → 233 (−22.3%)** and **1,199 → 929 bytes (−22.5%)**;
  Ninja/Meson **305 → 54 (−82.3%)** and **1,220 → 215 bytes (−82.4%)**; MSVC failure
  **350 → 262 (−25.1%)** and **1,398 → 1,045 bytes (−25.3%)**. The expanded 44-fixture corpus
  measures **13,663 → 8,500 estimated tokens (−37.8%)** and **54,444 → 33,918 bytes (−37.7%)**.
  README, `config.example.toml`, help and env docs are in sync. Suite now has **557 Rust tests**
  (409 unit, 2 benchmark, 54 CLI, 20 packaging, 35 proxy, 11 release, 8 setup, 1 smoke,
  5 transparent, 11 wrap, 1 doctest) plus 16 Python SDK tests. `cargo fmt --all`,
  `cargo build --workspace`, `cargo test --workspace`,
  `cargo clippy --workspace --all-targets -- -D warnings` and `sh scripts/test-all.sh` are green;
  tests use project-written fixtures, loopback mocks and fake keys only. Next: no numbered
  milestone remains open; further work needs explicit owner approval.
- 2026-11-28: **M23 complete — kubectl rollout/apply/describe/port-forward logs.** All numbered
  milestones were already ticked, so this is the next coherent layer-1 chunk: `kubectl` output is
  mostly repeated wait/lifecycle/connection progress even when a rollout or pod is failing. Added
  the `kubernetes` compressor and `--kind kubernetes` (also `[trim] kind`, `TOKPRESS_KIND` and
  `stats --kind`). Only rollout wait timers, `unchanged` apply results, normal container lifecycle
  events and per-connection port-forward rows are counted and removed with one marker at the top.
  Kept verbatim: `created`/`configured`/`deleted` results, rollout success summaries, every
  `Warning` event (`BackOff`, `Unhealthy`, `FailedMount`), probe failures and `prober.go:121`
  locations, container state/reason, exit codes, `Conditions:` rows, `Error from server (Conflict)`
  blocks with detail lines and the `Forwarding from 127.0.0.1:18080 -> 8080` address; a controller
  crash follows the existing stack-frame cleanup. Detection needs a real kubectl marker plus two
  progress lines, so an application log that merely mentions Kubernetes is not reclassified. The
  step is on by default and independently configurable with `--no-drop-kubernetes-progress`,
  `TOKPRESS_DROP_KUBERNETES_PROGRESS` and `[trim] drop_kubernetes_progress = false`; never-grow
  still applies. Added four project-written fixtures, 10 compressor unit tests, 2 detection/never-
  grow tests, 1 CLI parse test, 1 config test, 3 CLI integration tests, 1 loopback proxy test and
  4 benchmark cases. Measured with the real pipeline: rollout **250 → 35 estimated tokens
  (−86.0%)** and **998 → 138 bytes (−86.2%)**; apply **193 → 165 (−14.5%)** and **772 → 660
  bytes (−14.5%)**; describe **530 → 410 (−22.6%)** and **2120 → 1640 bytes (−22.6%)**;
  port-forward **105 → 35 (−66.7%)** and **420 → 140 bytes (−66.7%)**. The expanded 40-fixture
  corpus measures **12,397 → 7,838 estimated tokens (−36.8%)** and **49,384 → 31,278 bytes
  (−36.7%)**. README, `config.example.toml`, help and env docs are in sync. Suite now has
  **541 Rust tests** (397 unit, 2 benchmark, 51 CLI, 20 packaging, 34 proxy, 11 release,
  8 setup, 1 smoke, 5 transparent, 11 wrap, 1 doctest) plus 16 Python SDK tests.
  `cargo fmt --all`, `cargo build --workspace`, `cargo test --workspace`,
  `cargo clippy --workspace --all-targets -- -D warnings` and `sh scripts/test-all.sh` are green;
  tests use project-written fixtures, loopback mocks and fake keys only. Next: no numbered
  milestone remains open; further work needs explicit owner approval.
- 2026-11-28: **M22 complete — Terraform/OpenTofu init, plan and apply logs.** All numbered
  milestones were already ticked, so this is the next coherent layer-1 chunk: a cold
  `terraform plan`/`apply` is mostly refresh and wait progress even when the change is unsafe.
  Added the `terraform` compressor and `--kind terraform` (also `[trim] kind`, `TOKPRESS_KIND`
  and `stats --kind`). Only provider discovery/install/checksum lines, the lock-file paragraph,
  `Reading...` / `Refreshing state...` rows, resource create/destroy/modify starts and
  `Still ...` / `... complete after ...` timers are counted and removed with one marker at the
  top. Kept verbatim: the full plan (resource comments, `+ create`, `~ update in-place`,
  attribute changes and `# forces replacement`), every `Error:`/`Warning:` block with
  `on file.tf line N:` locations, source excerpts and box-drawing context, the provider-resolution
  failure, and `Plan:`, `Apply complete!`, `Destroy complete!`, `No changes.` and `Outputs:`
  summaries; a provider panic in an apply gets the existing stack-frame cleanup. Detection needs
  a real Terraform/OpenTofu marker plus two removable progress lines, so an application log that
  merely mentions Terraform is not reclassified. The step is on by default and independently
  configurable with `--no-drop-terraform-progress`, `TOKPRESS_DROP_TERRAFORM_PROGRESS` and
  `[trim] drop_terraform_progress = false`; the never-grow guard still applies. Added four
  project-written fixtures, 10 unit tests, 1 detection test, 1 CLI parse test, 1 config test,
  3 CLI integration tests, 1 loopback proxy test and 4 benchmark cases. Measured with the real
  pipeline: init **269 → 184 estimated tokens (−31.6%)** and **1,073 → 736 bytes (−31.4%)**; plan
  **287 → 214 (−25.4%)** and **1,146 → 854 bytes (−25.5%)**; failure **222 → 206 (−7.2%)** and
  **876 → 814 bytes (−7.1%)**; apply **142 → 37 (−73.9%)** and **565 → 146 bytes (−74.2%)**.
  The expanded 36-fixture corpus measures **11,319 → 7,193 estimated tokens (−36.5%)** and
  **45,074 → 28,700 bytes (−36.3%)**. README, `config.example.toml`, help and env docs are in
  sync. Suite now has **524 Rust tests** (384 unit, 2 benchmark, 48 CLI, 20 packaging, 33 proxy,
  11 release, 8 setup, 1 smoke, 5 transparent, 11 wrap, 1 doctest) plus 16 Python SDK tests.
  `cargo fmt --all`, `cargo build --workspace`, `cargo test --workspace`,
  `cargo clippy --workspace --all-targets -- -D warnings` and `sh scripts/test-all.sh` are green;
  tests use project-written fixtures, loopback mocks and fake keys only. Next: no numbered
  milestone remains open; further work needs explicit owner approval.
- 2026-11-28: **M21 complete — Gradle, Maven and sbt build logs.** All numbered milestones were
  already ticked, so this is the next coherent layer-1 chunk: JVM build output is common in agent
  tool results (Android, Kotlin, Java, Scala, Spring), and a cold build is mostly transient
  progress even when it fails. Added the `build` compressor and `--kind build` (also `[trim] kind`,
  `TOKPRESS_KIND` and `stats --kind`). Only wrapper/daemon startup, dependency downloads, artifact
  transforms, configuration-cache bookkeeping, `> Task` execution, Maven scan/download/compiler/
  resource-copy progress, surefire passing test-class starts, sbt launcher/loading/resolution/
  compilation progress and passing ScalaTest rows are removed, reported by one counted marker at
  the top. Kept verbatim: Kotlin `e:`/`w:` lines, Java compiler errors with source excerpt and
  caret, `[ERROR]`/`[WARNING]` rows, `* What went wrong:`, `Execution failed for task`,
  `Could not resolve/download/find`, `* Try:` and stack-trace hints, failing `> Task ... FAILED`
  lines, surefire `Tests run:` details, sbt `*** FAILED ***` rows, `BUILD SUCCESSFUL`/
  `BUILD FAILED`, `[INFO] BUILD SUCCESS`/`BUILD FAILURE`, reactor summaries, `[success] Total
  time:` and `[error] Failed: Total ...` summaries. A failed build containing a JVM traceback gets
  the existing std-frame cleanup, keeping application frames and `file:line` locations. Detection
  requires a real Gradle/Maven/sbt marker plus two removable progress lines, so an application log
  that merely mentions a build tool or prints `[INFO] Downloading` is not reclassified. Added five
  project-written fixtures (`gradle_build_output.txt`, `gradle_build_failure.txt`,
  `maven_build_output.txt`, `maven_build_failure.txt`, `sbt_build_output.txt`), 15 unit tests, 2
  CLI tests, a CLI parse test, a config test, an auto-detection test, a loopback proxy test and 5
  benchmark cases. Measured with the real pipeline: Gradle success **410 → 201 estimated tokens
  (−51.0%)** and **1,637 → 801 bytes (−51.1%)**; Gradle failure **328 → 278 (−15.2%)** and
  **1,310 → 1,110 bytes (−15.3%)**; Maven success **646 → 384 (−40.6%)** and **2,584 → 1,535
  bytes (−40.6%)**; Maven failure **1,178 → 501 (−57.5%)** and **4,710 → 2,004 bytes (−57.5%)**;
  sbt **419 → 254 (−39.4%)** and **1,676 → 1,013 bytes (−39.6%)**. The expanded 32-fixture corpus
  measures **10,399 → 6,552 estimated tokens (−37.0%)** and **41,414 → 26,150 bytes (−36.9%)**.
  Suite now has **507 Rust tests** (371 unit, 2 benchmark, 45 CLI, 20 packaging, 32 proxy, 11
  release, 8 setup, 1 smoke, 5 transparent, 11 wrap, 1 doctest) plus 16 Python SDK tests.
  `cargo fmt --all`, `cargo build --workspace`, `cargo test --workspace`,
  `cargo clippy --workspace --all-targets -- -D warnings` and `sh scripts/test-all.sh` are green;
  tests use project-written fixtures, loopback mocks and fake keys only. Next: no numbered
  milestone remains open; further work needs explicit owner approval.
- 2026-11-28: **M20 complete — TypeScript/ESLint/Ruff/mypy diagnostics.** All numbered
  milestones were already ticked, so this is the next coherent layer-1 chunk: compiler and
  linter reports are common tool output, and their source excerpts repeat the location already
  present in the diagnostic header. Added the `diagnostics` compressor and `--kind diagnostics`
  (also `[trim] kind`, `TOKPRESS_KIND`, `stats --kind`). Auto-detection recognises tsc pretty
  headers (`path:line:col - error TSxxxx`), Ruff `path:line:col: CODE` headers, ESLint stylish
  rows and mypy `path:line: error:` headers, and requires a real header plus excerpt lines or a
  tool summary; a generic error log is not reclassified. Only tsc numbered source/caret lines and
  Ruff gutter/source/caret lines are removed, with one counted marker; every header, message,
  note, help line, `file:line:column` location and summary survives, and an excerpt line that
  itself looks like a diagnostic is kept. The step is on by default and independently
  configurable with `--no-drop-diagnostic-context`, `TOKPRESS_DROP_DIAGNOSTIC_CONTEXT` and
  `[trim] drop_diagnostic_context = false`; the never-grow guard still applies. New
  project-written fixtures `tsc_output.txt`, `ruff_output.txt`, `eslint_output.txt` and
  `mypy_output.txt` back 7 unit tests, 2 CLI tests, a proxy tool-result test and benchmark
  assertions. Measured with the real pipeline: tsc **136 → 93 estimated tokens (−31.6%)** and
  **541 → 372 bytes (−31.2%)**; Ruff **162 → 119 (−26.5%)** and **646 → 474 bytes (−26.6%)**;
  ESLint and mypy are detected but intentionally 0.0% because their default formats have no
  source excerpt. The expanded corpus measures **7,418 → 4,934 estimated tokens (−33.5%)** and
  **29,497 → 19,687 bytes (−33.3%)**. README documents the new kind, examples, retention rules
  and opt-out. Suite now has **486 Rust tests** (353 unit, 2 benchmark, 43 CLI, 20 packaging,
  31 proxy, 11 release, 8 setup, 1 smoke, 5 transparent, 11 wrap, 1 doctest) plus 16 Python SDK
  tests. `cargo fmt --all`, `cargo build --workspace`, `cargo test --workspace` and
  `cargo clippy --workspace --all-targets -- -D warnings` are green; tests use project-written
  fixtures and fake data only. Next: no numbered milestone remains open; further work needs
  explicit owner approval.
- 2026-11-28: **M19 complete — native Gemini layer-2 pruning and read dedup.** All numbered
  milestones were already ticked, so this implements the one candidate named in the previous
  "Next" section: Gemini `functionResponse` entries can now take part in the opt-in layer-2
  conversation processing. `--prune` replaces old, large response strings with diagnostic-
  preserving stubs while leaving object keys, `exitCode`-style scalars, array structure, tool
  `name` and all unrelated request fields intact; the newest results and results with too many
  diagnostics stay untouched. `--dedup-reads` rewrites byte-identical repeated reads to a
  "already read above at message N" stub, but only when a read-like tool name maps to exactly one
  file path in the conversation — Gemini has no tool-call IDs, so ambiguous names, error
  responses, mutating tools and changed content are never paired. Both steps are off by default,
  honour the existing Gemini cache boundary (`cache_control` inside `parts` and
  `--protect-prefix-messages`), run before layer 1, and are accepted only when the whole body
  shrinks in tokens and bytes. Added 5 unit tests in `prune.rs` and 5 in `gemini.rs`, plus a
  loopback proxy test and a CLI `serve` test; they prove `error[E0425]`, `test tests::test_div_zero
  ... FAILED`, `test result: FAILED`, `src/lib.rs:5:9` and the panic message survive, that
  `exitCode`/`name`/user text stay, that exact response bytes and the fake `x-goog-api-key` are
  forwarded untouched, and that stats/log/store contain no credentials or diagnostic text.
  Measured with the real pipeline on a project-written body combining two repeated reads and a
  stale cargo failure: **1,169 → 794 estimated tokens (−32.1%)** and **4,676 → 3,175 bytes
  (−32.1%)**, with a test floor guarding the saving. No layer-1 compressor changed, so the
  published corpus numbers stay **6,944 → 4,546 estimated tokens (−34.5%)** and **27,612 → 18,143
  bytes (−34.3%)**. README now documents Gemini layer 2 in the proxy and pruning sections and
  removes the old "not enabled yet" limit. Suite now has **473 Rust tests** (342 unit, 2 benchmark,
  41 CLI, 20 packaging, 31 proxy, 11 release, 8 setup, 1 smoke, 5 transparent, 11 wrap, 1 doctest)
  plus 16 Python SDK tests. `cargo fmt --all`, `cargo build --workspace`, `cargo test --workspace`
  and `cargo clippy --workspace --all-targets -- -D warnings` are green; all network tests use
  loopback mocks and fake keys only. Next: no numbered milestone remains open; further work needs
  explicit owner approval.
- 2026-11-28: **M18 complete — native Google Gemini API support.** The `/gemini` route
  already forwarded native traffic, but only OpenAI/Anthropic request bodies were compressed and
  only those providers reported usage. Native `/v1beta/models/<model>:generateContent` and
  `:streamGenerateContent` paths (with or without the `/gemini` prefix, query strings and trailing
  slashes) are now recognised. Only string values inside
  `contents[].parts[].functionResponse.response` are rewritten with the existing layer-1 pipeline,
  including nested objects/arrays and direct string responses; user/model text, `functionCall.args`,
  tools, `systemInstruction`, `generationConfig`, images and all other fields stay semantically
  untouched. Invalid JSON, unsupported paths and non-shrinking bodies are forwarded byte for byte.
  The layer-3 prefix guard now covers Gemini `contents` (and `cache_control` markers inside
  `parts`); layer-2 pruning/dedup remains OpenAI/Anthropic-only because Gemini function responses
  have no tool-call IDs, and this is documented. Request labels use provider `gemini` and the URL
  `models/<name>` segment (sanitised/lower-cased), so `stats --by-profile`,
  `calibrate --by-profile` and per-profile divisors work without reading prompts or headers.
  `usageMetadata.promptTokenCount` / `candidatesTokenCount` / `cachedContentTokenCount` is read from
  non-streaming JSON, SSE events (including chunk-split events) and JSON-array streams, while
  response bytes/status/headers stay verbatim. Added 11 unit tests (Gemini body rewriting, model
  extraction, cache protection, usage parser) and 3 loopback proxy tests proving compression,
  exact response/SSE pass-through, `x-goog-api-key` forwarding, provider/model labels, usage totals
  and secret-free logs/stats. Measured on a project-written Gemini `functionResponse` body carrying
  the cargo failure fixture: **495 → 386 estimated tokens (−22.0%)** and
  **1,978 → 1,542 bytes (−22.0%)**, with `error[E0425]`, `test result: FAILED` and `src/lib.rs:5:9`
  surviving. Existing corpus numbers are unchanged because no CLI compressor changed. Suite now
  has **478 tests** (333 unit, 2 benchmark, 41 CLI, 20 packaging, 29 proxy, 11 release, 8 setup,
  1 smoke, 5 transparent, 11 wrap, 1 doctest; plus 16 Python SDK tests). `cargo fmt --all`,
  `cargo build --workspace`, `cargo test --workspace`, clippy with `-D warnings` and
  `sh scripts/test-all.sh` are green; all tests use loopback mocks and fake keys, and no secrets
  appear in output, logs or the stats store.
- 2026-11-28: **M17 complete — optional Python SDK.** The roadmap's remaining named candidate is
  now implemented as a dependency-free Python 3.9+ package (`tokpress-sdk`, imported as
  `tokpress`) under `python/`. It is a thin wrapper around the installed binary, not a second
  compressor: `Tokpress` resolves the executable from an explicit path, `TOKPRESS_BIN`, `PATH`, or
  a source checkout's `target/{debug,release}`, and offers `trim`/`trim_bytes`, `count`,
  `count_details`, `version`, `run`, `serve`, `attach` and `environment` plus
  `--config`/`--no-config` isolation. `ProxySession` starts `tokpress serve`, waits for the printed
  address and `/health`, supports `listen="127.0.0.1:0"` for an ephemeral port, exposes
  `openai_base_url`/`anthropic_base_url`/`url`/`request`/`post_json`/`logs`, stops only a process it
  started, and has an idempotent `stop`; `attach` never stops an existing proxy. Loopback requests
  ignore `http_proxy`/`https_proxy`. `environment()` mirrors the setup/wrap base URLs and contains
  no keys. Added 16 Python tests in `python/tests/test_sdk.py`: URL/env mapping, binary resolution
  and clear missing-binary/closed-port errors, trim/count/version, forced kind and divisor, config
  and child-env isolation, non-UTF-8 `trim_bytes`, input-free failure messages, version sync,
  upstream HTTP errors returned without raising, OpenAI tool-output compression through a
  loopback mock upstream with `error[E0425]`, `src/lib.rs:5:9`, `test result: FAILED`, panic text
  and `tests::test_div_zero` surviving while passing tests disappear, byte-exact invalid-JSON
  pass-through, Anthropic `tool_result` compression with `x-api-key` forwarded untouched, Anthropic
  SSE pass-through with provider usage recorded, and `attach`/idempotent `stop`; fake keys are
  asserted absent from the proxy log and stats store. `scripts/test-all.sh` now requires Python 3
  and runs the suite after `cargo test`; CI's check job runs that script. README method 5 and the
  library section document the SDK, and `VERSION.md`, `python/pyproject.toml`,
  `python/tokpress/__init__.py`, packaging docs and `tests/release.rs` stay in sync. Repeated
  full-suite runs exposed a pre-existing `ETXTBSY` race in the tokenizer unit tests: they wrote
  executable helper scripts into `/tmp` while sibling tests were spawning processes. Those helpers
  now live as committed, executable fixtures under `crates/tokpress/tests/fixtures/tokenizers/`, so
  no test rewrites an executable; 20 consecutive `cargo test --workspace` runs stayed green. No
  compressor changed, so the measured corpus is unchanged: **6,944 → 4,546 estimated tokens
  (−34.5%)** and **27,612 → 18,143 bytes (−34.3%)**. Suite now has **464 tests** (448 Rust: 322
  unit, 2 benchmark, 41 CLI, 20 packaging, 26 proxy, 11 release, 8 setup, 1 smoke, 5 transparent,
  11 wrap, 1 doctest; plus 16 Python SDK tests). `cargo fmt --all`, `cargo build --workspace`,
  `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and
  `sh scripts/test-all.sh` are green; all SDK tests use loopback mocks and fake keys, and no
  secrets appear in output, logs or the stats store.
- 2026-11-28: **M16 optional exact token counting via a local tokenizer command.** The estimator
  stays a zero-config, dependency-free heuristic by default, but `tokpress count` can now delegate
  to any local exact tokenizer without bundling model vocabularies. The executable is selected by
  `--tokenizer-command <exe>` (both `--opt value` and `--opt=value`), env
  `TOKPRESS_TOKENIZER_COMMAND`, or `[estimate] tokenizer_command`; `--no-tokenizer-command` opts
  out for one run. tokpress writes the text to its stdin, closes it, and reads one non-negative
  integer from stdout. The command runs directly (no shell, no arguments), stderr is discarded,
  output is capped at 64 KiB, and a 30-second timeout kills the whole Unix process group so helper
  processes cannot keep the CLI waiting. Missing, failing, malformed, oversized or timed-out
  commands exit 1 with a clear error that never echoes input or command output; the heuristic is
  never silently used instead. `count --json` reports `"tokenizer":"command"` or
  `"tokenizer":"heuristic"`; `trim`, `serve`, proxy measurement and calibration intentionally keep
  the in-process heuristic so an external process cannot break a request. Config parsing rejects
  empty commands, and `config.example.toml`, README, crate docs and help text document the
  protocol and limits. Added 7 unit tests (parser, exact count, failures, oversized output,
  timeout/process-group cleanup, empty command) and 3 CLI tests (precedence, secret-free failures,
  trim never invoking the command while cargo diagnostics survive). No compressor changed, so the
  measured corpus is unchanged: **6,944 → 4,546 estimated tokens (−34.5%)** and
  **27,612 → 18,143 bytes (−34.3%)**. Suite now has **448 tests** (322 unit, 2 benchmark, 41 CLI,
  20 packaging, 26 proxy, 11 release, 8 setup, 1 smoke, 5 transparent, 11 wrap, 1 doctest).
  `cargo fmt --all`, `cargo build --workspace`, `cargo test --workspace` and
  `cargo clippy --workspace --all-targets -- -D warnings` are green; tests use fake scripts and
  fake data only, and no secrets appear in output or errors.
- 2026-11-28: **M15 per-provider/model estimator profiles.** M14 calibrated one global divisor;
  M15 lets the proxy and `calibrate` learn per-profile values without shipping tokenizer data.
  Proxy entries now carry optional lower-cased `provider` and `model` labels derived from the
  matched route/host or endpoint shape and the request's `model` field, sanitised to a safe
  character set and length-capped; prompts, headers, bodies and credentials are never stored.
  The JSONL schema stays version 1 (old lines read without a profile) and CSV exports append
  `provider,model` columns. `stats` text gains a `by profile:` section and `--json` gains a
  `by_profile` array with the same totals plus provider-usage calibration and
  `suggested_chars_per_token`. New `[estimate.profiles]` keys (`provider/model`, `provider/*`,
  `*/model`, divisors 1–16) resolve exact > provider-wide > model-wide > global, and the resolved
  divisor drives measurement, never-grow checks and prune/dedup. `tokpress calibrate
  --by-profile [--json] [--apply]` reports one suggestion per profile; `--apply` writes
  `[estimate.profiles]` with the same byte-preserving, validated, idempotent edit as the global
  key (comments, other tables and CRLF kept, malformed configs untouched). Without usage it exits
  1 and JSON has an empty `profiles` array. While stabilising the new loopback tests, the existing
  `Proxy::shutdown` race was fixed: it now waits for in-flight handlers, so stats lines and log
  output are complete when a test (or caller) finishes. Measured corpus is unchanged because no
  compressor changed: **6,944 → 4,546 estimated tokens (−34.5%)** and
  **27,612 → 18,143 bytes (−34.3%)**. Suite now has **438 tests** (315 unit, 2 benchmark, 38 CLI,
  20 packaging, 26 proxy, 11 release, 8 setup, 1 smoke, 5 transparent, 11 wrap, 1 doctest).
  `cargo fmt --all --check`, `cargo build --workspace`, `cargo test --workspace`, clippy with
  `-D warnings` and `sh scripts/test-all.sh` are green; fixtures and tests use fake data only and
  no secrets appear in output or the store.
- 2026-11-28: **M14 configurable estimator divisor + `tokpress calibrate`.** The ASCII divisor is
  now a first-class setting (`--chars-per-token`, `TOKPRESS_CHARS_PER_TOKEN`, `[estimate]
  chars_per_token`, default 4, range 1–16) used by `trim`, `count`, `serve`, proxy measurement and
  the never-grow/prune safety checks. `count --json` reports the divisor, and each stats entry
  records it (old lines read as 4; JSONL stays version 1; CSV columns unchanged). `stats` now also
  prints a suggested divisor, and the new `tokpress calibrate [--json] [--apply] [--since]`
  computes `round(sum(divisor × estimate) / sum(provider input))` from provider-reported usage.
  `--apply` performs a validated, byte-preserving config edit that keeps comments, other tables
  and CRLF, replaces the key in place, creates missing sections/files, and is idempotent; malformed
  configs are never overwritten. Without usage the command exits 1 (JSON `null`). Measured with the
  real binary on the 1,820-byte cargo fixture: 910 estimated tokens at divisor 2, 455 at 4 and 228
  at 8, while `error[E0425]`, `test result: FAILED` and `src/lib.rs:5:9` still survive every
  setting. Tests add divisor math/config/apply/stats/CLI/proxy coverage, including calibrate
  text/JSON/apply/idempotency/no-usage and secret-free output. Suite: 428 tests. `cargo fmt --all`,
  `cargo build --workspace`, `cargo test --workspace` and
  `cargo clippy --workspace --all-targets -- -D warnings` are green.
- 2026-11-28: **M13 provider-reported usage accounting and estimator calibration.** `stats` can now
  show the provider's real token counts next to tokpress's own estimate. The proxy taps response
  bodies read-only: non-streaming JSON is buffered up to 4 MiB and parsed after forwarding, while
  SSE is scanned line by line (512 KiB cap) as chunks arrive, merging `message_start`/
  `message_delta` and `response.completed`/final-usage events. Supported shapes are OpenAI chat
  completions, OpenAI Responses and Anthropic Messages, including cached-input fields. The tap
  runs only for generation endpoints when `--stats` or `--record` is active, is fed before each
  write so a client disconnect still counts usage already received, and records once after the
  response (an upstream failure records the normal entry with no usage). Bytes, status and headers
  are untouched and SSE is still flushed per read. `StatsEntry` gained optional `usage`; the JSONL
  store stays schema version 1, so pre-M13 lines read as zero usage. `Totals`, text/JSON reports
  and CSV expose `requests`, `input_tokens`, `output_tokens`, `cached_input_tokens`,
  `estimated_input_tokens` and `actual_to_estimate_ratio`; text prints `provider usage:` and a
  `calibration:` line (e.g. estimate 100 vs actual input 150 tokens, 1.50x). CSV appends
  `usage_input_tokens,usage_output_tokens,usage_cached_input_tokens`, empty when absent. Tests add
  11 unit tests for parsing/tap limits and 2 stats round-trip/legacy tests, plus 3 loopback proxy
  integration tests proving OpenAI non-streaming, OpenAI streaming and Anthropic streaming usage is
  recorded while response bytes stay identical and fake credentials never appear in the store or
  logs. Suite: 411 tests. `cargo fmt --all`, `cargo build --workspace`, `cargo test --workspace`
  and `cargo clippy --workspace --all-targets -- -D warnings` are green.
- 2026-11-28: **Layer 1 stack-trace extension — Go, JVM, Node.js and .NET.** The existing
  `stacktrace` compressor (and `--kind stacktrace`) now recognises four more trace layouts in
  addition to Rust and Python. Detection is conservative and requires both a header and a real
  frame: Go panics / `fatal error:` / goroutine dumps need a `function(...)` line followed by a
  tab-indented `file.go:line`, JVM needs an exception header plus an
  `at pkg.Class.method(File.java:line)` frame, Node.js needs an `Error`-family header plus an
  `at fn (path:line:column)`/`node:` frame, and .NET needs `Unhandled exception.` or a
  `System.*Exception:` header plus an `at Type.Method(...)` frame. Only library frames are
  dropped (Go `runtime.*`/GOROOT/module cache, JVM `java.*`/`javax.*`/`jdk.*`/`sun.*`/
  `kotlin.*`/`scala.*`/framework, Node `node:internal`/`node:net`/`node_modules`, .NET
  `System.*`/`Microsoft.*`) and only while at least one application frame remains, so a
  library-only trace is left byte-identical. Headers, `[signal ...]`, `goroutine N [...]`,
  `Caused by:`/`Suppressed:`, `--- End of inner exception stack trace ---`, `... N more`,
  `exit status N`, all user frames and every `file:line` survive; removed frames leave one
  `[tokpress: N stdlib frame(s) omitted]` marker and `--no-drop-std-frames` opts out.
  `util::is_stack_frame_line` now protects the new `at ...` and Go tab-indented location lines
  from repeat collapsing and pruning. New project-written fixtures
  `go_panic_output.txt`, `java_exception.txt`, `nodejs_stacktrace.txt` and
  `dotnet_exception.txt` back 7 unit tests, 4 CLI tests, detection/opt-out/library-only safety
  tests and benchmark floors. The wider Node detection also lets an embedded Jest failure drop
  its `node_modules` frame (Jest fixture 277 → 158 tokens, −43.0%, was −39.4%). Measured with
  `cargo run --release --example bench`: Go panic
  297 → 184 tokens (−38.0%), JVM exception 235 → 157 (−33.2%), Node stack 156 → 74 (−52.6%),
  .NET exception 222 → 175 (−21.2%); full corpus **6,944 → 4,546 estimated tokens (−34.5%)**
  and **27,612 → 18,143 bytes (−34.3%)**. Suite now has **397 tests** (282 unit, 2 benchmark,
  35 CLI, 20 packaging, 21 proxy, 11 release, 8 setup, 1 smoke, 5 transparent, 11 wrap,
  1 doctest). `cargo fmt --all --check`, `cargo build --workspace`, `cargo test --workspace`
  and clippy with `-D warnings` are green; fixtures use fake data only and no secrets are
  printed or stored.
- 2026-11-28: **M12 complete — container build and image-transfer logs (owner-requested).**
  Added a `container` compressor and `--kind container` (also accepted by TOML
  `trim.kind` and `TOKPRESS_KIND`) for Docker/BuildKit, `docker compose build`,
  classic `docker build`, `docker pull`/`push` and Podman/buildah output. It removes
  only transient progress: internal build-definition/`.dockerignore`/metadata loading,
  transferring/resolve lines, layer download/extract/verify meters and waiting or
  already-existing layers, cache-hit banners, `DONE` timings, intermediate image and
  container IDs, export-layer progress, Podman signature/blob-copy lines and
  per-layer push status. A counted marker at the top reports the total removed
  (BuildKit interleaves single progress lines between retained steps, so per-run
  markers would spend the saving). Dockerfile `Step N/M : ...` and
  `STEP N/M: ...` instructions, compose `=> [...]` steps, BuildKit command
  output, warnings, compiler/test diagnostics, `ERROR` / `failed to solve` /
  `exit code`, final tags, `writing image`/`naming to` and `Digest:`/`Status:`
  lines are kept verbatim; Rust/Python tracebacks embedded in build output still
  get stack-trace cleanup. Detection requires a strong container marker plus at least two removable
  progress lines, so Docker-mentioning application logs remain generic logs. Auto-
  detection runs before cargo/test (a build step can contain their output) while
  JSON and diff keep precedence. New project-written fixtures
  `docker_build_output.txt` (BuildKit failure), `docker_build_success.txt` and
  `docker_pull_output.txt` back unit tests, CLI tests (auto, forced kind, unknown-text
  pass-through, Docker-mentioning log negative case) and benchmark floors. Measured
  with `cargo run --release --example bench`: build failure 354 → 275 tokens
  (−22.3%), successful multi-stage build 456 → 253 (−44.5%), pull 248 → 54
  (−78.2%); full corpus **6,034 → 3,966 estimated tokens (−34.3%)** and
  **23,977 → 15,832 bytes (−34.0%)**. Suite now has **386 tests** (275 unit,
  2 benchmark, 31 CLI, 20 packaging, 21 proxy, 11 release, 8 setup, 1 smoke,
  5 transparent, 11 wrap, 1 doctest). `cargo fmt --all --check`,
  `cargo build --workspace`, `cargo test --workspace`, clippy with `-D warnings`
  and `sh scripts/test-all.sh` (including the loopback e2e) are green; fixtures use
  fake data only and no secrets are printed or stored.
- 2026-11-28: **M11 complete — deep audit and production readiness.** Audited the proxy
  server (header forwarding, hop-by-hop filtering, body limits, streaming flush, keep-alive),
  cache-prefix protection, conversation pruning, config/env precedence, setup/uninstall
  rollback, wrap session isolation and stale-state recovery, transparent-mode CA key
  permissions and rollback, stats storage, and all layer-1 compressors. One real concurrency
  defect was found and fixed: `StatsStore::record` appended the JSON line and its newline in
  two separate `write_all` calls, so concurrent writers could interleave and corrupt JSONL
  records. It now appends line and newline in one write under `O_APPEND`, with a regression
  test that runs 8 writer threads × 25 records and asserts every line is valid JSON, all 200
  requests are counted and nothing is skipped. No further defects were confirmed; secrets are
  never logged or stored, the CA and wrap/state files stay `0600` in a `0700` directory,
  streaming is flushed per chunk, cache boundaries are never rewritten, and rollback is
  byte-exact and idempotent. Added `scripts/test-all.sh`: it runs fmt, clippy with
  `-D warnings`, a workspace build, the workspace tests, then a loopback e2e with a new
  dependency-free `mock_upstream` example and `tokpress serve` proving a cargo tool result is
  compressed while `error[E0425]`, `src/lib.rs:5:9` and `test result: FAILED` survive, the
  Authorization header is forwarded untouched and never logged, invalid JSON is passed through
  byte for byte, and stats record both requests without the fake key; it also runs
  `setup` → `doctor` → `uninstall` against a disposable prefix and asserts byte-exact config
  and profile rollback plus the second-uninstall no-op. The CI `check` job now runs this
  script. Reordered README so "Quick start for beginners" is first, documented all six setup
  methods in the required order with exact `setup`/`uninstall`/`wrap`/`doctor` examples, moved
  full install options after the methods, and added a production-readiness checklist covering
  the cargo gates, e2e/CI, release workflow, secret redaction, rollback, supported platforms
  and known limits (Cursor/Copilot subscription traffic, certificate pinning, HTTP/1.1-only
  transparent mode, heuristic token counts, 16 MiB caps, opt-in lossy layers). Added a release
  test that requires CI to run the script and checks its gates and e2e assertions. Suite now
  has **369 tests** (260 unit, 2 benchmark, 29 CLI, 20 packaging, 21 proxy, 11 release,
  8 setup, 1 smoke, 5 transparent, 11 wrap, 1 doctest). No compressor changed, so the measured
  corpus is unchanged: **4,976 → 3,384 estimated tokens (−32.0%)** and
  **19,749 → 13,509 bytes (−31.6%)**. `cargo fmt --all --check`, `cargo build --workspace`,
  `cargo test --workspace`, clippy with `-D warnings` and `sh scripts/test-all.sh` are green;
  no secrets appear in code, tests, fixtures, docs or output.
- 2026-11-28: **M10 complete — optional transparent mode.** `tokpress transparent enable`
  (and `tokpress setup --transparent`) now redirects only the listed AI hosts to a local TLS
  listener, which terminates TLS with a freshly generated local CA and forwards the decrypted
  HTTP/1.1 bytes to the normal tokpress proxy; the proxy routes by the original `Host` header
  so `/v1/...` paths stay unchanged. Host policy normalises case/port/trailing dots, rejects
  paths, IP literals and malformed names, deduplicates entries and refuses a host that is both
  allowed and pinned. Known certificate-pinned hosts (`api2.cursor.sh`, Cursor and Copilot
  hosts, `chatgpt.com`, …) are never intercepted, and both the TLS server name and the HTTP
  `Host` header must be allow-listed or the connection is closed/403 before forwarding. The CA
  and leaf private keys are written as `0600` files in a `0700` state directory and never
  logged; only the public CA certificate is copied to the trust directory. `enable` writes a
  pending state before touching anything, is idempotent (a re-enable rolls back first), and a
  failed enable performs a best-effort rollback. `transparent disable`, `uninstall` and
  `setup --undo` restore the exact hosts bytes and any pre-existing trust certificate, remove
  the generated keys/state and refresh the trust store. Unit and loopback integration tests
  cover policy/pinned skip, TLS termination + compression + forwarding, hosts merge
  idempotency, missing hosts files, exact rollback, trust backup/restore, secret-free output
  and the setup/uninstall path, all against fake hosts/trust directories so CI needs no real
  CA. README documents the opt-in flow, rollback, key permissions and the HTTP/1.1 / pinned-app
  limits. Fixed the verification failures: two fsutil tests now create their temp root before
  writing, rollback removes the `backup/` subdirectory before the state directory, clippy's
  `let_unit_value`/`needless_return`/`single_match` were resolved without weakening assertions,
  and rustfmt drift was applied. Suite now has **367 tests** (259 unit, 2 benchmark, 29 CLI,
  20 packaging, 21 proxy, 10 release, 8 setup, 1 smoke, 5 transparent, 11 wrap, 1 doctest).
  No compressor changed, so the measured corpus is unchanged: **4,976 → 3,384 estimated
  tokens (−32.0%)** and **19,749 → 13,509 bytes (−31.6%)**. `cargo fmt --all --check`,
  `cargo build --workspace`, `cargo test --workspace` and clippy with `-D warnings` are green;
  no secrets appear in code, tests, fixtures, docs or output. Next: M11 (deep audit and
  production readiness).
- 2026-11-28: **M9 complete — `VERSION.md` and the GitHub Actions release workflow.**
  `VERSION.md` is now the single source of truth for the release version, with its
  documentation block above the first non-empty, non-comment semver line. The new
  `scripts/version.sh` implements the policy as testable code instead of YAML: `read`
  extracts/normalizes the file value, `normalize`, `compare` and `decide` implement
  strict semver ordering (any-length numeric parts, prerelease rules, build metadata
  ignored), `latest` selects the greatest tag from stdin, and malformed values exit 2
  with a clear error. `.github/workflows/release.yml` runs on push to `main` (and manual
  dispatch). Its `version` job reads `VERSION.md`, finds the greatest existing `v*` tag
  with the same script, and requires a strictly greater version; same/lower versions skip
  the build and release jobs and the workflow still succeeds. The `check` job always runs
  `cargo fmt --all --check`, clippy with `-D warnings` and the workspace tests. When the
  version increased, a six-target native build matrix (linux x64/arm64, macOS
  Intel/arm64, Windows x64/arm64) builds with `--locked`, packages each archive and
  `.sha256` with `scripts/package-release.sh`, and uploads artifacts. The `release` job
  depends on `version`, `check` and every matrix build, creates/pushes tag `vX.Y.Z`, and
  creates the GitHub Release with the six archives, checksums and an aggregated
  `SHA256SUMS`; re-runs reuse the tag/release and re-upload with `--clobber`.
  `cargo publish --locked --package tokpress` and the npm publish run only when
  `CARGO_REGISTRY_TOKEN` / `NPM_TOKEN` exist, so a missing token skips that step without
  failing the workflow. The npm token is written only to a private `RUNNER_TEMP` npmrc,
  never echoed, and permissions are `contents: read` except the release job's
  `contents: write`. `packaging/README.md` documents the workflow, the optional secrets
  and the release checklist; the main README points at `VERSION.md`. Added
  `crates/tokpress/tests/release.rs` with 10 tests: VERSION.md/workspace/npm/platform/
  Formula sync, executable + POSIX syntax + help, comment/leading-`v` reading, semver
  greater/same/lower and prerelease ordering, malformed inputs (`1.2`, `01.2.3`,
  `1.2.3-beta..1`, empty and junk) failing without a panic, strict `decide` policy (no
  tag, same, lower, greater, prerelease), semver `latest` selection, and workflow
  gates/targets/token-safety/docs assertions. Suite now has **329 tests** (226 unit,
  2 benchmark, 29 CLI, 20 packaging, 21 proxy, 10 release, 8 setup, 1 smoke, 11 wrap,
  1 doctest). No compressor changed, so the measured corpus is unchanged:
  **4,976 → 3,384 estimated tokens (−32.0%)** and **19,749 → 13,509 bytes (−31.6%)**.
  `cargo fmt --all --check`, `cargo build --workspace`, `cargo test --workspace` and
  clippy with `-D warnings` are green; no secrets appear in code, workflow, fixtures,
  docs or output. Next: M10 (opt-in transparent mode) and M11 (deep audit / production
  readiness).
- 2026-11-28: **M8 complete — packaging and install methods.** Release packaging now has a
  single source of truth, `packaging/targets.json`: six targets (linux x64/arm64, macOS
  x64/arm64, Windows x64/arm64) mapped to `tokpress-<triple>.tar.gz`, an adjacent
  `.sha256` file and the npm package name for each. `scripts/package-release.sh` stages the
  binary plus LICENSE/NOTICE/README, writes the archive and checksum, and supports
  `--bin` for an already-built binary, `--out`, `--version` and `--print-plan`.
  `scripts/install.sh` is a POSIX shell installer for Linux/macOS: it detects `uname`,
  refuses Windows targets with a pointer to PowerShell, downloads from GitHub releases or a
  mirror (`TOKPRESS_DOWNLOAD_BASE_URL`), verifies SHA-256 by default (`--no-verify` warns
  explicitly), installs by atomic rename into `~/.local/bin` or `--dir`, prints the PATH
  hint and always ends with the `tokpress setup` next step. `scripts/install.ps1` does the
  same for Windows (`RuntimeInformation.OSArchitecture`, `Get-FileHash`, built-in `tar.exe`,
  `%LOCALAPPDATA%\tokpress\bin`, user-PATH update, `-DryRun`, `-NoVerify`). The npm package
  `npm/tokpress` is a thin Node launcher (`bin/tokpress.js`) plus a tested platform table
  (`lib/platform.js`); six `npm/platforms/tokpress-{linux,darwin,win32}-{x64,arm64}` packages
  supply the binary through optionalDependencies and contain no binary in git.
  `scripts/pack-npm.sh` fills them from release archives and optionally runs `npm pack`;
  it refuses version drift between Cargo.toml, the platform packages and
  optionalDependencies. `Formula/tokpress.rb` builds the tagged source release with
  Homebrew's Rust toolchain (git URL, no source checksum), and
  `scripts/update-homebrew.sh --version X.Y.Z` rewrites only the version and tag.
  The crate is publishable: `crates/tokpress/Cargo.toml` now carries authors,
  documentation, readme, `rust-version = "1.82"`, keywords, categories and docs.rs metadata,
  with a crate README and expanded `src/lib.rs` module docs containing a doctest. README
  install order is npm → one-line installers → cargo → Homebrew → manual release binaries,
  each ending in `tokpress setup`, plus a Library / Rust crate API section. `packaging/README.md`
  documents the matrix, asset layout, publish order and the M9 release checklist.
  Measured locally on this machine (release build): `tokpress` binary 4,520,928 bytes,
  `tokpress-x86_64-unknown-linux-gnu.tar.gz` 1,809,125 bytes with SHA-256
  `dc97e261…3541e4e`; nothing generated is committed. Added 20 packaging tests covering the
  target matrix ↔ npm ↔ installer consistency, npm launcher execution (argument and exit-code
  forwarding, missing optional dependency), `node --test`, a loopback mock release server for
  install success / bad checksum / `--no-verify` / unsupported targets / `--dry-run`, POSIX
  syntax + help, archive contents and checksum, npm staging + version-drift rejection,
  Homebrew rendering/update, publishable crate metadata, no committed binaries and README
  method ordering. Suite now has **319 tests** (226 unit, 2 benchmark, 29 CLI, 20 packaging,
  21 proxy, 8 setup, 1 smoke, 11 wrap, 1 doctest). `cargo fmt --all --check`,
  `cargo build --workspace`, `cargo test --workspace` and clippy with `-D warnings` are green;
  no secrets or credentials appear in code, fixtures, docs or output. M9 owns `VERSION.md`,
  the tag, the release workflow and the actual npm/crates.io publish.
- 2026-11-28: **M7b complete — session `wrap` / `unwrap`.** `tokpress wrap <tool>` is a
  session-scoped alternative to `setup`: it checks `GET /health` on the listen address, starts
  a foreground `tokpress serve` when nothing answers (and stops only that process on exit),
  injects base-URL variables into the tool's process tree (`OPENAI_*`, `ANTHROPIC_*`,
  `OPENROUTER_*`, Gemini, Groq, DeepSeek, Together) and launches the tool with any arguments
  after `--`. A proxy that was already running is reused and left running. Durable config edits
  are backed up under the private state dir (`state/wrap/backups/<tool>/`) with a JSON session
  record and restored byte for byte on exit; Cline's `openAiBaseUrl` is patched in place, while
  Continue gets a temporary private `CONTINUE_GLOBAL_DIR` so the user's config is never touched.
  `tokpress unwrap <tool>` replays the recorded restore after a killed wrapper, and the next
  `wrap` of the same tool restores stale state automatically before starting a new session.
  Nothing persistent is installed: no service, profile block, `env.sh` or login env changes.
  Supported launchers: opencode, claude, codex, cline, aider, continue, goose. `wrap cursor`
  prints copy-paste OpenAI/Anthropic base URLs instead of failing; an unknown tool exits 2 with
  the supported-tool list and the Cursor hint. Unknown executables fail with an install hint and
  leave no state. Restoring an edit also removes the empty directories the session created,
  so a tool that had no config file is left with no file and no directories. Added 6 unit tests
  (tool-name parsing, env mapping, Cursor text, secret-free state round-trip, listen validation,
  executable lookup) and 11 end-to-end tests with fake shell-script tools, loopback proxies and a
  temp `HOME`/XDG tree: env injection and argument passthrough with a reused proxy, Continue
  temporary config byte-identical user file, Cline patch + killed-wrapper + `unwrap` restore,
  stale-state recovery on the next wrap, autostart and shutdown of the session proxy, Cursor
  instructions, unknown-tool error, missing-binary error, harmless unwrap no-op, new-config
  directory cleanup, and no service/env/state leftovers. Fake keys are used only to prove
  preservation and never appear in output. CLI parsing covers both `--opt value` forms and `--`
  passthrough. README documents wrap/unwrap as method 2 with examples, cleanup semantics and the
  Cursor path. Suite now has **298 tests** (226 unit, 2 benchmark, 29 CLI, 21 proxy, 8 setup,
  1 smoke, 11 wrap). `cargo fmt --all --check`, `cargo build --workspace`, `cargo test
  --workspace` and clippy with `-D warnings` are green; no secrets or credentials appear in code,
  fixtures, docs or output.
- 2026-11-28: **M7 complete.** Finished and verified beginner-friendly setup. `tokpress setup`
  writes a per-user background service (systemd user unit on Linux, launchd agent on macOS,
  Startup `.cmd` on Windows; the file is always written, service-manager commands are
  best-effort and skipped with `--no-commands`/`TOKPRESS_SETUP_NO_COMMANDS=1`), a managed
  `env.sh` sourced from the shell profile, and the configs of opencode, Claude Code, Cline,
  Continue and Aider. OpenAI-style variables get `http://127.0.0.1:8787/v1`, Anthropic gets the
  root URL, and OpenRouter/Gemini/Groq/DeepSeek/Together get their route prefixes. One listener
  routes by path prefix (`/openrouter/...`, `/anthropic/...`, `/gemini/...`, …) and forwards
  keys/headers untouched. Every changed file is backed up and `tokpress uninstall` /
  `tokpress setup --undo` restores prior bytes exactly, removes setup-created files and empty
  directories, and leaves user-owned files/lines untouched. `tokpress install` installs only the
  persistent service; `tokpress serve` still works unchanged. `tokpress doctor` reports the
  binary, platform, listen address, service file/state, env vars, shell profile, tool configs and
  a local `/health` check without printing keys or tokens. Setup is idempotent and can run again
  after uninstall. Added 8 end-to-end setup tests against a temp `HOME`/XDG tree and fake unit
  dir (writes service/env/profile/tool configs, backups, invalid-config safety, missing vs
  configured doctor state, running-proxy health, exact byte rollback, idempotency, `--undo`,
  install-only, secret-free output) plus routing unit tests (prefix rewrite, query preservation,
  whole-prefix matching, unsafe names). Fixed the verification failures: missing `dirs` in the
  state test, clippy `unnecessary_map_or`/`needless_return`, and rustfmt drift. README now opens
  with a "Quick start for beginners" section documenting `tokpress setup` first, every base URL,
  `doctor`, rollback, install-only, all six methods easiest-first, and setup sandbox variables.
  Suite now has **279 tests** (218 unit, 2 benchmark, 29 CLI, 21 proxy, 8 setup, 1 smoke).
  `cargo fmt --all --check`, `cargo build --workspace`, `cargo test --workspace` and clippy with
  `-D warnings` are green; no secrets or credentials appear in code, fixtures, docs or output.
- 2026-11-27: **Roadmap extended with M7–M11 (owner request).** Added beginner-friendly
  easy setup (`tokpress setup`, doctor, uninstall, persistent service), session
  `wrap`/`unwrap` (M7b), packaging (npm, cargo, curl|sh, PowerShell, Homebrew,
  release binaries), `VERSION.md` plus a GitHub release workflow, optional later
  transparent mode, and a final deep audit / production-readiness milestone.
  README must document every method with `tokpress setup` first. Details are under
  "Upcoming milestones" above. These items are unchecked; implementation is left
  for later cycles.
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
- All numbered milestones (M0–M27) and the requested layer-1 extensions (test runners, search
  results, package installers, container logs, compiler/linter diagnostics, multi-language
  stack traces, JVM/native/frontend builds, Ruby toolchains and SwiftPM/Xcode builds) are
  complete, including M19's opt-in Gemini layer-2 pruning/dedup, M20's diagnostics compressor,
  M26's `ruby` compressor and M27's `swift` compressor.
  Future work should be explicitly requested by the owner; do not start new unnumbered
  follow-up work on your own.
- The M1 exact-tokenizer candidate landed as M16: `tokpress count` can call a local exact-tokenizer
  command without bundling vocabularies. The optional Python SDK candidate landed as M17:
  `python/` (distribution `tokpress-sdk`) drives the same binary and proxy and is covered by 16
  loopback tests.
- Keep the Python SDK version in sync with `VERSION.md` when preparing a release, and run
  `python3 -m unittest discover -s python/tests -v` (also part of `scripts/test-all.sh`).
- For a release, bump `VERSION.md`, the workspace crate version, the npm packages, the Python SDK
  (`python/pyproject.toml` and `python/tokpress/__init__.py`) and `Formula/tokpress.rb` together,
  push to `main`, and let the workflow build the six targets, tag `vX.Y.Z`, attach
  archives/checksums, and publish npm/crates.io only when the optional tokens exist.
- Keep `sh scripts/test-all.sh`, the full suite, the measured-savings floors in
  `tests/bench.rs` (including the container, compiler/linter diagnostics,
  Go/JVM/Node/.NET stack-trace, Ruby toolchain and Swift/Xcode fixtures), the
  secret-free stats assertions and the release-policy tests green. Re-run
  `cargo run --release --example bench` after any compressor change and update the measured
  numbers in README/ROADMAP with the real output.
