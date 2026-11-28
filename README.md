<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo-wordmark-dark.png">
  <img src="assets/logo-wordmark.png" alt="tokpress" width="480">
</picture>

# tokpress

**Send fewer tokens to your LLM. Keep every error.**

A small, fast, single-binary token-compression **proxy** and **CLI filter** written in Rust.
Point your AI tools at it, or pipe a noisy log through it, and get the same information in far fewer tokens.

[![CI](https://github.com/foisalislambd/tokpress/actions/workflows/ci.yml/badge.svg)](https://github.com/foisalislambd/tokpress/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/foisalislambd/tokpress)](https://github.com/foisalislambd/tokpress/releases/latest)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-orange.svg)](https://www.rust-lang.org/)

</div>

```text
$ cargo test 2>&1 | tokpress trim --stats > /dev/null
tokpress: kind=cargo tokens 48789 -> 4963 (89.8% saved), bytes 195154 -> 19852
```

> **Status: v1.0.0, feature complete.** Milestones M0–M27 are done. 623 Rust tests, 16 Python SDK
> tests and 3 npm launcher tests pass, and release binaries for six platforms are published on the
> [releases page](https://github.com/foisalislambd/tokpress/releases) with SHA-256 checksums.
> The crates.io crate is **not published** yet (no `CARGO_REGISTRY_TOKEN`). The public npmjs
> `tokpress` package is published from CI with Trusted Publishing after a one-time manual first
> publish; until that first version is on npmjs, use the release binaries or GitHub Packages.
> The scoped GitHub Packages npm package and the GHCR image **are** published; see [Install](#install).

## Table of contents

- [What is tokpress?](#what-is-tokpress)
- [Why use it?](#why-use-it)
- [How it works](#how-it-works)
- [Features](#features)
- [Install](#install)
- [Quick start](#quick-start)
- [CLI reference](#cli-reference)
- [Proxy mode and provider routes](#proxy-mode-and-provider-routes)
- [Configuration](#configuration)
- [Library and Python SDK](#library--rust-crate-api)
- [Measured savings](#measured-savings)
- [Architecture](#architecture)
- [Testing and development](#testing-and-development)
- [Release process](#release-process)
- [Limitations](#limitations)
- [Documentation index](#documentation-index)
- [License](#license)

## What is tokpress?

AI coding agents and chat tools spend most of their tokens on **tool output**: thousands of
passing-test lines, package-install progress bars, build banners, repeated file reads. That text
costs money, fills the context window and hides the one line that matters.

tokpress removes the noise and keeps the signal. It runs in two ways:

- **Local proxy.** It sits between your tool (opencode, Cursor, Claude Code, scripts, ...) and the
  LLM API (OpenAI-compatible, Anthropic-compatible and native Google Gemini, streaming included).
  You only change the base URL.
- **CLI filter.** `cargo test 2>&1 | tokpress trim` compresses any command's output on the way to
  your terminal, a file, or a prompt.

It is one small Rust binary with a deliberately small dependency tree. All compression logic is
original code, and there are no LLM calls: compression is deterministic and local.

## Why use it?

- **Fewer tokens, lower cost, more room in the context window.** On the real logs measured below,
  tokpress saved 36–90% of tokens on large build and test logs.
- **Safe by design.** Errors, failing test names, panic messages, exception types and `file:line`
  locations are kept. Output never grows. Anything tokpress does not understand (invalid JSON,
  unknown formats, non-UTF-8) is passed through unchanged.
- **Drop-in.** Change one base URL. Your API keys and headers are forwarded untouched and never
  logged or stored.
- **Cache friendly.** Prompt prefixes stay byte-identical and `cache_control` markers are respected,
  so provider prompt caching keeps working.
- **Measurable.** Every number is recorded locally on request (`tokpress stats`), and calibrated
  against the provider's own usage counts (`tokpress calibrate`).
- **Reversible.** `setup`, `wrap` and `transparent` all back up what they touch and restore it
  byte for byte.

## How it works

tokpress has three compression layers and a measurement layer:

| Layer | What it does | Default |
| --- | --- | --- |
| **1. Tool-output trimming** | Compressors for build/test/install/infra logs, diffs, stack traces, JSON, repeated lines and ANSI noise. Errors are kept; progress and repetition are replaced with `[tokpress: N ... omitted]` markers. | on |
| **2. Conversation pruning** | Old, large tool results become short stubs that keep every diagnostic; repeated identical file reads point back to the first read. | **off** (opt-in) |
| **3. Cache-friendly ordering** | Nothing is reordered; the prefix up to the last `cache_control` marker (plus an optional number of leading messages) stays byte-identical. | on |
| **Measurement** | Tokens and bytes before/after per run or request, plus provider-reported usage. | opt-in (`--record`) |

```text
 your tool ──► tokpress serve ──► LLM API
              │  1. trim tool results (layer 1)
              │  2. prune stale results (layer 2, opt-in)
              │  3. keep the cache prefix identical (layer 3)
              └─ forward with the client's own keys; stream the reply back unchanged
```

## Features

### Layer-1 compressors

`tokpress trim` auto-detects the input type. Force one with `--kind <kind>`.

| Kind | Detects and compresses | What is kept |
| --- | --- | --- |
| `cargo` | `cargo build/test/clippy` output | errors, warnings, failing tests, `file:line`, summaries |
| `test` | pytest, `go test`, Jest, Vitest | every failure, message, app frame, summary |
| `search` | grep / ripgrep results | all matches (regrouped by file), diagnostics verbatim |
| `install` | npm, pip, Yarn, pnpm | warnings, errors, deprecations, summary |
| `container` | Docker, BuildKit, Compose, Podman | steps, warnings, failing instruction, image tag/digest |
| `build` | Gradle, Maven, sbt | compiler errors, failing tasks/tests, `BUILD FAILED/FAILURE`, totals |
| `native` | CMake, Ninja, Meson, MSVC | compiler/linker diagnostics, failing rows, build summaries |
| `terraform` | Terraform / OpenTofu init, plan, apply | the whole plan, errors with locations, summaries |
| `kubernetes` | kubectl rollout/apply/describe/port-forward | results, warning events, probe failures, errors |
| `frontend` | Vite, webpack, Next.js, Rollup, Astro, Nuxt, Parcel | errors, locations, code frames, asset tables, summary |
| `ruby` | Bundler, RSpec, RuboCop, Rake | failures, backtraces, offenses, summaries |
| `swift` | SwiftPM, xcodebuild, XCTest | compiler errors, failing cases, `file:line`, summaries |
| `diagnostics` | TypeScript, ESLint, Ruff, mypy | every message and location; repeated source excerpts counted |
| `diff` | git diffs | all changed lines; long unchanged context elided |
| `stacktrace` | Rust, Python, Go, JVM, Node.js, .NET | header, causes, every application frame; library frames counted |
| `json` | JSON documents | compact form with the same data |
| `log` | anything else | repeated lines collapsed, ANSI stripped |

Each lossy step has its own opt-out flag (for example `--no-drop-passing-tests`,
`--no-elide-diff-context`, `--no-drop-std-frames`). Details, detection rules and what is removed
for each compressor are in [docs/compressors.md](docs/compressors.md).

### Proxy

- **OpenAI-compatible** (`/v1/chat/completions`, `/v1/responses`, `/v1/models`), **Anthropic**
  (`/v1/messages`) and **native Google Gemini** (`generateContent`, `streamGenerateContent`).
- Built-in route table for OpenAI, Anthropic, OpenRouter, Gemini, Groq, DeepSeek and Together on
  **one listener**; other paths go to the default upstream unchanged.
- Streaming responses (SSE) are flushed as they arrive and never rewritten.
- Only tool/function-result text is compressed. System prompts, messages, tool definitions,
  images, `cache_control` markers and everything else are left alone.
- `GET /health` is a local health check. Body size is capped (16 MiB by default).

### Setup and session tools

- **`tokpress setup`**: one command installs a per-user background service (systemd user unit,
  launchd agent or Windows Startup entry), writes base-URL environment variables, and updates the
  configs of opencode, Claude Code, Cline, Continue and Aider. Backups first, merge never replace.
- **`tokpress wrap <tool>`**: temporary proxy and base URLs for one session of `opencode`,
  `claude`, `codex`, `cline`, `aider`, `continue` or `goose`; `wrap cursor` prints the URLs to
  paste into Cursor. Everything is undone on exit; `tokpress unwrap` repairs an interrupted session.
- **`tokpress doctor`**: reports the binary, service state, listen address, env vars and tool
  configs, plus a live `/health` check. It never prints keys.
- **`tokpress uninstall`**: restores every file byte for byte.

### Transparent mode (opt-in, advanced)

For apps that ignore base-URL variables and call `api.openai.com` or `api.anthropic.com`
directly. `tokpress transparent enable` creates a local CA, redirects only the hosts you list to a
local TLS listener through the hosts file, and forwards to the same proxy. Certificate-pinned
hosts (Cursor, Copilot, ...) are always skipped. `tokpress transparent disable` (or `uninstall`)
restores the hosts file and trust store exactly. See [docs/setup.md](docs/setup.md).

### Measurement, usage accounting and calibration

- **`tokpress stats`**: cumulative savings from a local, append-only JSONL store (`0600`, no
  prompts, bodies, headers or keys), filterable by `--source`, `--kind`, `--since`, with JSON and
  CSV export.
- **Provider usage accounting**: the proxy passively reads the provider's own `usage` /
  `usageMetadata` (OpenAI chat and Responses, Anthropic, Gemini; streaming included) and records
  input, output and cached tokens next to its own estimate.
- **`tokpress calibrate`**: suggests the `chars_per_token` divisor that best matches real usage,
  and `--apply` writes it into your config with a byte-preserving edit.
- **Profiles**: per-provider/model divisors under `[estimate.profiles]`
  (`openai/gpt-4o`, `anthropic/*`, `*/gemini-2.5-pro`), filled in by `calibrate --by-profile --apply`.
- **Tokenizer command**: `tokpress count --tokenizer-command <exe>` uses your own exact tokenizer
  instead of the heuristic (no shell, 30 s timeout, 64 KiB output cap).

See [docs/measuring.md](docs/measuring.md).

### Libraries

- **Rust crate** `tokpress`: `compress`, `tokens`, `config`, `proxy`, `stats`, `setup`, `wrap`, `cli`.
- **Python SDK** (`python/`, dependency-free): `Tokpress().trim()`, `.count()`, `.serve()` as a
  context manager, `Tokpress.attach(url)`, `tokpress.environment()`.

See [docs/library.md](docs/library.md).

## Install

Pick one. The prebuilt binaries, the installer scripts, the GitHub Packages npm package and
the GHCR image work today. The public npmjs package is published from
`.github/workflows/packages.yml` (Trusted Publishing) once the first version has been
uploaded; the crates.io crate is listed because the packaging exists, but it is **not
published** yet.

### Release binaries (recommended today)

Linux x86_64 example (replace the target for other platforms; see the table below):

```sh
VERSION=v1.0.0
TARGET=x86_64-unknown-linux-gnu
curl -fsSLO https://github.com/foisalislambd/tokpress/releases/download/$VERSION/tokpress-$TARGET.tar.gz
curl -fsSLO https://github.com/foisalislambd/tokpress/releases/download/$VERSION/tokpress-$TARGET.tar.gz.sha256
sha256sum -c tokpress-$TARGET.tar.gz.sha256        # macOS: shasum -a 256 -c ...
tar -xzf tokpress-$TARGET.tar.gz
install -m 0755 tokpress ~/.local/bin/tokpress      # or any directory on your PATH
tokpress --version                                  # tokpress 1.0.0
```

| Platform | `TARGET` |
| --- | --- |
| Linux x64 / arm64 | `x86_64-unknown-linux-gnu` / `aarch64-unknown-linux-gnu` |
| macOS Intel / Apple Silicon | `x86_64-apple-darwin` / `aarch64-apple-darwin` |
| Windows x64 / arm64 | `x86_64-pc-windows-msvc` / `aarch64-pc-windows-msvc` |

Every release also carries one `SHA256SUMS` file covering all archives
(`sha256sum -c --ignore-missing SHA256SUMS`). Details: [packaging/README.md](packaging/README.md).

### From source

Requires Rust 1.88 or newer.

```sh
git clone https://github.com/foisalislambd/tokpress
cd tokpress
git checkout v1.0.0
cargo install --path crates/tokpress     # installs `tokpress` into ~/.cargo/bin
# or:  cargo install --git https://github.com/foisalislambd/tokpress --tag v1.0.0 tokpress
tokpress --version
```

### npm

Prebuilt binary for Linux, macOS and Windows on x64 and arm64; no compiler needed.
Install the unscoped launcher from the public npmjs registry; npm pulls only the
matching `tokpress-<platform>` optional dependency for your machine:

```sh
npm install -g tokpress
tokpress --version
```

Later versions are published automatically from `.github/workflows/packages.yml`
with [npm Trusted Publishing](https://docs.npmjs.com/trusted-publishers/) (OIDC,
no `NPM_TOKEN`) when a GitHub Release is published. The first version of each
package is published once from a maintainer machine; until that lands, use the
[GitHub Packages](#github-packages) install below, or the release binaries above.
Details: [packaging/README.md](packaging/README.md).

### GitHub Packages

The scoped npm package and the container image are published on every release (and were
published for v1.0.0) with `GITHUB_TOKEN`; no extra secret is required. Packages from a
public repository may still be **private** until a repository admin makes them public
under the repository's Packages settings. If they are private, authenticate with a token
that can read packages.

**npm** (`@foisalislambd/tokpress` on `npm.pkg.github.com`), plus the matching scoped
platform packages the launcher needs:

```sh
# In a user or project .npmrc — do not commit a token.
# A GitHub token with `read:packages` is enough once the package is public to you.
printf '@foisalislambd:registry=https://npm.pkg.github.com\n//npm.pkg.github.com/:_authToken=%s\n' "$GITHUB_TOKEN" > .npmrc
npm install -g @foisalislambd/tokpress
tokpress --version
```

**Container image** (`ghcr.io/foisalislambd/tokpress`), multi-arch `linux/amd64` and
`linux/arm64`, tagged `1.0.0` and `latest`:

```sh
docker pull ghcr.io/foisalislambd/tokpress:1.0.0
docker run --rm ghcr.io/foisalislambd/tokpress:1.0.0 --version
# also: docker pull ghcr.io/foisalislambd/tokpress:latest
```

If the image is private, run `docker login ghcr.io` first. Cargo and PyPI are not
published to GitHub Packages; those install paths stay as release assets and
(when tokens exist) crates.io / PyPI.

### One-line installers

They detect the OS and CPU, verify the SHA-256
checksum, install into a per-user directory and never use `sudo`.

```sh
# Linux and macOS
curl -fsSL https://raw.githubusercontent.com/foisalislambd/tokpress/main/scripts/install.sh | sh
```

```powershell
# Windows PowerShell
irm https://raw.githubusercontent.com/foisalislambd/tokpress/main/scripts/install.ps1 | iex
```

### Cargo

```sh
cargo install tokpress          # needs Rust 1.88+; NOT on crates.io yet, use the source install above
```

### Homebrew

Builds the tagged source release with Homebrew's Rust toolchain (macOS and Linuxbrew):

```sh
curl -fsSL https://raw.githubusercontent.com/foisalislambd/tokpress/main/Formula/tokpress.rb -o tokpress.rb
brew install --build-from-source ./tokpress.rb
```

### Prebuilt release binaries

See [Release binaries](#release-binaries-recommended-today) above for the download, checksum and
install commands for all six targets.

## Quick start

**1. Recommended: one command.**

```sh
tokpress setup      # service + base-URL env vars + known tool configs
tokpress doctor     # verify every piece (no keys printed)
# open a new shell, then use your tools as usual
tokpress uninstall  # undo everything, byte for byte
```

**2. Try it for one session without installing anything persistent.**

```sh
tokpress wrap opencode            # or: claude, codex, cline, aider, continue, goose
tokpress wrap aider -- --model gpt-4o-mini
```

**3. Run the proxy yourself and set the base URL.**

```sh
tokpress serve --upstream https://api.openai.com --record --stats
export OPENAI_BASE_URL=http://127.0.0.1:8787/v1          # OpenAI-style clients
export ANTHROPIC_BASE_URL=http://127.0.0.1:8787          # Anthropic SDKs (root URL)
curl http://127.0.0.1:8787/health                        # {"status":"ok","service":"tokpress"}
```

**4. Or just filter a command's output.**

```sh
cargo test 2>&1 | tokpress trim
git diff | tokpress trim --kind diff
```

Then see what you saved: `tokpress stats`.

All setup methods, ranked from easiest, with rollback details: [docs/setup.md](docs/setup.md).

## CLI reference

```text
tokpress setup [--listen <addr>] [--no-env] [--no-tools] [--no-start] [--no-commands] [--transparent] | --undo
tokpress uninstall [--no-stop] [--no-commands]
tokpress doctor [--listen <addr>] [--no-commands]
tokpress install [--listen <addr>] [--no-start] [--no-commands]
tokpress wrap <tool> [--listen <addr>] [--command <exe>] [--no-start-proxy] [-- <tool args...>]
tokpress unwrap <tool>
tokpress trim  [--kind <kind>] [--no-ansi] [--stats] [--record|--no-record] [--chars-per-token <n>]
tokpress count [--json] [--chars-per-token <n>] [--tokenizer-command <exe>|--no-tokenizer-command]
tokpress serve [--listen <addr>] [--upstream <url>] [--no-compress] [--max-body-bytes <n>]
               [--stats] [--record|--no-record] [--prune|--no-prune] [--keep-recent <n>]
               [--prune-min-bytes <n>] [--max-kept-lines <n>] [--dedup-reads|--no-dedup-reads]
               [--dedup-min-bytes <n>] [--protect-prefix-messages <n>] [--no-respect-cache-control]
               [--chars-per-token <n>]
tokpress stats [--json] [--csv] [--export <path>] [--source <trim|proxy>] [--kind <kind>]
               [--since <duration>] [--path]
tokpress calibrate [--json] [--apply] [--by-profile] [--since <duration>]
tokpress transparent enable|disable|status|run [--host <host>]... [--pin <host>]... [--port <n>] [--proxy <addr>]
tokpress --help | --version          global: --config <path> | --no-config
```

Run `tokpress --help` for the full text. Examples (run against a pre-1.0.0 build; the compressors are unchanged in 1.0.0):

```sh
# Compress a build or test log; the one-line report goes to stderr, stdout stays pipeable
cargo test 2>&1 | tokpress trim --stats > test.txt
#   tokpress: kind=cargo tokens 11931 -> 3511 (70.6% saved), bytes 47723 -> 14044

# Python traceback: header, message and your frames stay; stdlib frames are counted
python3 job.py 2>&1 | tokpress trim --kind stacktrace --stats
#   [tokpress: 2 stdlib frame(s) omitted]
#   tokpress: kind=stacktrace tokens 176 -> 107 (39.2% saved), bytes 703 -> 425

# Keep a lossy category you care about
cargo test 2>&1 | tokpress trim --no-drop-passing-tests
tokpress trim --kind stacktrace --no-drop-std-frames < backtrace.txt

# Other tools
docker build . 2>&1 | tokpress trim --kind container
terraform plan 2>&1 | tokpress trim
kubectl describe pod web-7d9f8c6b4-x2kqp 2>&1 | tokpress trim --kind kubernetes
tsc --noEmit 2>&1 | tokpress trim
rg -n "fetch_user" src | tokpress trim --kind search

# Count tokens (heuristic, or your own exact tokenizer)
cat prompt.txt | tokpress count --json
#   {"tokens":176,"chars":702,"bytes":702,"lines":26,"chars_per_token":4,"tokenizer":"heuristic"}
echo "hello brave new world" | tokpress count --tokenizer-command ./tok.sh --json
#   {"tokens":4,"chars":22,"bytes":22,"lines":1,"chars_per_token":4,"tokenizer":"command"}

# Proxy with measurement, pruning and dedup
tokpress serve --prune --dedup-reads --record --stats

# Savings and calibration
tokpress stats --source proxy --since 7d
tokpress stats --export ~/savings.csv --since 30d
tokpress calibrate --by-profile --apply
```

`trim` and `count` accept up to 16 MiB on stdin. Exit codes: `0` success, `1` runtime error
(for example a failing tokenizer command or `calibrate` without usage), `2` usage error.

## Proxy mode and provider routes

One listener serves every provider. The first path segment selects the upstream, the prefix is
removed, and the rest is forwarded. Paths without a prefix go to `--upstream` (default
`https://api.openai.com`).

| Variable / client | Local base URL |
| --- | --- |
| `OPENAI_BASE_URL`, `OPENAI_API_BASE` | `http://127.0.0.1:8787/v1` |
| `ANTHROPIC_BASE_URL` | `http://127.0.0.1:8787` |
| `OPENROUTER_BASE_URL`, `OPENROUTER_API_BASE` | `http://127.0.0.1:8787/openrouter/v1` |
| `GEMINI_BASE_URL`, `GEMINI_API_BASE`, `GOOGLE_GEMINI_BASE_URL` | `http://127.0.0.1:8787/gemini/v1beta/openai` |
| `GROQ_BASE_URL` | `http://127.0.0.1:8787/groq/v1` |
| `DEEPSEEK_BASE_URL` | `http://127.0.0.1:8787/deepseek/v1` |
| `TOGETHER_BASE_URL` | `http://127.0.0.1:8787/together/v1` |

Native Google GenAI clients use `http://127.0.0.1:8787/gemini` as their API base. OpenAI-style
clients need the `/v1` suffix; Anthropic SDKs use the root because they append `/v1/messages`.

What is compressed per API shape:

| API | Rewritten | Left untouched |
| --- | --- | --- |
| OpenAI chat / Responses | tool/function result text | system and user messages, model text, tool calls and definitions |
| Anthropic Messages | string `tool_result` content and text blocks inside it | everything else, `cache_control` markers |
| Gemini | string values in `functionResponse.response` | contents, function calls, tool definitions |

Invalid JSON, unsupported shapes and requests that would not shrink are forwarded byte for byte.
More (pruning, dedup, cache prefixes, token estimates, using it with opencode and Cursor):
[docs/proxy.md](docs/proxy.md).

## Configuration

Zero configuration works. Optionally, a TOML file supplies defaults. Precedence, highest first:
**CLI flags > `TOKPRESS_*` environment variables > config file > built-in defaults.** The file is
`$TOKPRESS_CONFIG`, else `$XDG_CONFIG_HOME/tokpress/config.toml`, else
`~/.config/tokpress/config.toml`; unknown keys are errors so typos fail loudly.

```toml
[serve]
listen = "127.0.0.1:8787"
upstream = "https://api.openai.com"
stats = true

[serve.prune]            # layer 2, opt-in
enabled = true
dedup_reads = true

[serve.cache]            # layer 3
protect_prefix_messages = 2

[estimate]
chars_per_token = 4

[estimate.profiles]      # exact > provider/* > */model > global
openai/gpt-4o = 4
anthropic/* = 3

[stats]
record = true
```

A complete, commented example with every default is in [config.example.toml](config.example.toml).
The full variable table is in [docs/configuration.md](docs/configuration.md).

## Measured savings

All numbers below were measured on 2026-11-28 with a pre-1.0.0 build of the same compressors (1.0.0 only adds proxy hardening). "Errors kept"
means that every diagnostic line of the original (errors, `FAILED`, panics, `file:line`
locations) is still present in the output, except the locations of standard-library frames, which
are replaced by a counted marker.

**Real logs through `tokpress trim`**

| Input | Tokens | Saved | Errors kept |
| --- | ---: | ---: | :---: |
| `cargo test` of a Rust service (all passing, many warnings) | 48,789 → 4,963 | **89.8%** | ✅ 33/33 |
| `cargo test` of tokpress itself (613 tests) | 11,931 → 3,511 | **70.6%** | ✅ 51/51 |
| `RUST_BACKTRACE=1 cargo test` panic | 523 → 215 | **58.9%** | ✅ message + app frames |
| Large Rust workspace build/test log (reed) | 90,322 → 51,451 | **43.0%** | ✅ 565/565 |
| Same workspace, later test log | 44,948 → 28,899 | **35.7%** | ✅ 355/355 |
| Python `JSONDecodeError` traceback | 176 → 107 | **39.2%** | ✅ 2/2 |
| Failing 3-test `cargo test`, compile-error build | 176 → 174, 132 → 131 | ~1% | ✅ all |
| 316 KB `git diff` of source changes | 79,077 → 79,062 | 0.0% | ✅ 232/232 |

Small failing logs and source diffs have little redundancy, so tokpress leaves them nearly
untouched rather than risk losing information.

**Proxy, three providers** (the 195 KB cargo log above as a tool result, local mock upstream):

| Route | Tool-output tokens | Request bytes |
| --- | ---: | ---: |
| OpenAI `/v1/chat/completions` | 49,335 → 5,095 (−89.7%) | 197,340 → 20,380 |
| Anthropic `/v1/messages` | 49,310 → 5,073 (−89.7%) | 197,239 → 20,290 |
| Gemini `:generateContent` | 49,302 → 5,066 (−89.7%) | 197,206 → 20,261 |

**Fixture benchmark** (`cargo run --release --example bench`, 61 fixtures, reproducible):
**16,801 → 10,466 tokens (−37.7%)** and 66,948 → 41,743 bytes (−37.6%) in total, including
inputs that cannot be shrunk. Selected rows:

| Fixture | Tokens | Saved |
| --- | ---: | ---: |
| `kubectl_rollout_output.txt` | 250 → 35 | 86.0% |
| `ninja_build_output.txt` | 305 → 54 | 82.3% |
| `bundle_install_output.txt` | 229 → 45 | 80.3% |
| `swift_build_success.txt` | 326 → 67 | 79.4% |
| `docker_pull_output.txt` | 248 → 54 | 78.2% |
| `terraform_apply_output.txt` | 142 → 37 | 73.9% |
| `npm_install_output.txt` | 692 → 223 | 67.8% |
| `cmake_build_output.txt` | 311 → 113 | 63.7% |
| `maven_build_failure.txt` | 1178 → 501 | 57.5% |
| `webpack_build_success.txt` | 315 → 140 | 55.6% |
| `python_traceback.txt` | 173 → 78 | 54.9% |
| `jest_output.txt` | 277 → 158 | 43.0% |
| `cargo_test_output.txt` | 455 → 349 | 23.3% |
| `git_diff.txt` | 365 → 309 | 15.3% |
| `eslint_output.txt` | 96 → 96 | 0.0% (unchanged on purpose) |

The full table, the notes on each real log and the Gemini layer-1/layer-2 figures are in
[docs/benchmarks.md](docs/benchmarks.md). Savings depend on how noisy your tool output is: the
numbers above are token counts from tokpress's heuristic estimator, not provider bills.

## Library / Rust crate API

The same pipeline is available in-process:

```toml
[dependencies]
tokpress = { git = "https://github.com/foisalislambd/tokpress", tag = "v1.0.0" }   # not on crates.io yet
```

```rust
use tokpress::compress::{compress, detect, Kind, Options};
use tokpress::tokens;

let raw = "running 2 tests\n\
           test tests::it_adds ... ok\n\
           test tests::it_subtracts ... ok\n\
           test result: ok. 2 passed; 0 failed; 0 ignored\n";

assert_eq!(detect(raw), Kind::Cargo);
let outcome = compress(raw, &Options::default());
println!("{} -> {} estimated tokens", tokens::estimate(raw), tokens::estimate(&outcome.text));
```

Public modules: `compress`, `tokens`, `config`, `proxy`, `stats`, `setup`, `wrap`, `cli`.
`compress` never grows its input. Build the API docs with `cargo doc --open`.

### Python SDK

`python/` holds a dependency-free SDK that drives the installed binary and proxy
(`pip install ./python`; it finds `tokpress` on `PATH`, or via `TOKPRESS_BIN`):

```python
from tokpress import Tokpress

sdk = Tokpress()
print(sdk.count(sdk.trim("running 1 test\ntest a ... ok\ntest result: ok. 1 passed\n")))

with sdk.serve(upstream="https://api.openai.com", args=["--record"]) as proxy:
    print(proxy.openai_base_url)      # http://127.0.0.1:<port>/v1
```

More in [docs/library.md](docs/library.md) and [python/README.md](python/README.md).

## Architecture

```text
crates/tokpress/src
├── compress/      layer 1: one module per compressor + detect() / compress()
├── proxy/         HTTP proxy: openai, anthropic, gemini rewriting; prune (L2); cache (L3); usage
├── setup/         setup / install / doctor / uninstall
├── transparent/   opt-in local CA, hosts redirect, TLS listener, rollback
├── wrap.rs        session wrap / unwrap
├── stats.rs       JSONL store, filters, CSV
├── tokens.rs      heuristic estimator and profiles      tokenizer.rs  optional exact tokenizer
├── config.rs      TOML config                           cli.rs        the full CLI
npm/  python/  packaging/  scripts/  Formula/  Dockerfile  .github/workflows/release.yml  packages.yml
```

Dependencies: `serde_json`, `tiny_http`, `ureq` (rustls), `rcgen`, `rustls`, `pem`, all
permissively licensed. Request flow and module details: [docs/development.md](docs/development.md).

## Testing and development

```sh
sh scripts/test-all.sh     # fmt, clippy -D warnings, build, tests, Python SDK, end-to-end
```

At the final commit: **623 Rust tests** (448 unit, 174 integration across 9 suites, 1 doc-test),
**16 Python SDK tests** and **3 npm launcher tests** all pass; `cargo fmt --check`,
`cargo clippy --all-targets -- -D warnings` and `cargo build --release` are clean. The end-to-end
step starts a loopback mock upstream plus `tokpress serve`, proves that errors survive and
credentials are forwarded untouched, and round-trips `setup` → `doctor` → `uninstall`
byte for byte. Tests only use loopback servers and fake keys.

Contributor notes (adding a compressor, dependency rules): [docs/development.md](docs/development.md).
Before deploying, see the [production readiness checklist](docs/production-readiness.md).

## Release process

`VERSION.md` is the single source of truth for the version. A push to `main` runs
`.github/workflows/release.yml`; a `vX.Y.Z` tag and GitHub release (six platform archives,
checksums, `SHA256SUMS`) are created **only** when `VERSION.md` is strictly newer than the greatest
existing tag **and** all checks and builds pass. The scoped GitHub Packages npm package and
the GHCR image are published with `GITHUB_TOKEN` (no extra secret). To publish those packages for
an already-released tag without moving the tag or recreating the release, run
`.github/workflows/packages.yml`. The same workflow publishes the public npmjs packages with
Trusted Publishing (OIDC, no `NPM_TOKEN`) when a GitHub Release is published.
crates.io publishing runs only when `CARGO_REGISTRY_TOKEN` exists. To release: bump `VERSION.md`, keep the crate,
npm, Python and Homebrew versions in sync (a test enforces it), and merge. Details:
[docs/development.md](docs/development.md#release-process) and [packaging/README.md](packaging/README.md).

## Limitations

- Token counts use a documented heuristic (4 ASCII characters per token by default), not an exact
  model tokenizer. Calibrate with `tokpress calibrate` or plug in your own tokenizer for `count`.
- Layer 2 pruning and read dedup are opt-in because they rewrite older turns and can reduce a
  provider prompt-cache hit.
- Cursor and GitHub Copilot subscription traffic often goes to certificate-pinned endpoints that a
  local CA cannot intercept; use `tokpress wrap cursor` or a custom OpenAI-compatible endpoint.
- Transparent mode advertises HTTP/1.1 only and normally needs administrator rights.
- Gemini function responses carry no tool-call IDs, so read dedup applies only when a tool name
  maps to one unambiguous file path.
- Source diffs and short failing logs compress very little by design.
- The crates.io crate is not published yet. The public npmjs package is published from
  `packages.yml` with Trusted Publishing after a one-time manual first publish; the GitHub
  Packages npm package and GHCR image already are (see [Install](#install)). Release binaries,
  the installers and source builds also work today.

## Documentation index

| Document | Contents |
| --- | --- |
| [docs/setup.md](docs/setup.md) | `setup`, `wrap`, `install`, `serve`, transparent mode, environment variables |
| [docs/compressors.md](docs/compressors.md) | every compressor in detail, opt-out flags |
| [docs/proxy.md](docs/proxy.md) | proxy behavior, pruning, dedup, cache prefixes, estimates, client setup |
| [docs/measuring.md](docs/measuring.md) | `stats`, usage accounting, `calibrate`, profiles |
| [docs/configuration.md](docs/configuration.md) | config file and all environment variables |
| [docs/library.md](docs/library.md) | Rust crate API and Python SDK |
| [docs/benchmarks.md](docs/benchmarks.md) | every measured number and how to reproduce it |
| [docs/development.md](docs/development.md) | architecture, testing, contributing, release process |
| [docs/production-readiness.md](docs/production-readiness.md) | deployment checklist |
| [CHANGELOG.md](CHANGELOG.md), [ROADMAP.md](ROADMAP.md) | history and milestone status |
| [CONTRIBUTING.md](CONTRIBUTING.md), [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md), [SECURITY.md](SECURITY.md) | how to contribute, conduct and private vulnerability reports |
| [assets/](assets/) | logos, icons, favicons and the GitHub social preview image |
| [packaging/README.md](packaging/README.md), [python/README.md](python/README.md), [npm/tokpress/README.md](npm/tokpress/README.md) | packaging, Python SDK, npm launcher |

## License

[Apache-2.0](LICENSE). Third-party attributions are in [NOTICE](NOTICE).
