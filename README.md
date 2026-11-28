# tokpress

All-in-one, lightweight AI token compression tool written in Rust, from scratch.

One small binary that runs as a **local proxy** between your AI apps (opencode, Cursor, scripts)
and LLM APIs (OpenAI-compatible, Anthropic-compatible and native Google Gemini, streaming
included). You only change the base URL. It also works as a **CLI filter**
(`cargo test 2>&1 | tokpress trim`).

Layers:
1. Tool output trimming (build/test logs, package-manager install logs, container build/pull logs, JVM build-tool logs, native CMake/Ninja/MSVC build logs, frontend bundler build logs (Vite/webpack/Next.js/Rollup/Astro/Nuxt/Parcel), Ruby toolchain logs (Bundler/RSpec/RuboCop/Rake), SwiftPM/Xcode build and test logs, TypeScript/ESLint/Ruff/mypy diagnostics, grep results, git diffs, stack traces, JSON, repeated lines, ANSI noise), keeping errors intact.
2. Conversation pruning (old large tool results become short stubs; repeated file reads are deduplicated).
3. Cache-friendly ordering (stable prompt prefixes stay byte-identical so provider prompt caching hits).
4. Measurement (tokens before/after per request, `tokpress stats`).

## Quick start for beginners

Get the binary once (the npm one-liner is shown here; every install method is
listed under [Install the binary](#install-the-binary)):

```sh
npm install -g tokpress
```

Then run the one recommended command:

```sh
tokpress setup
```

That one command is the recommended path:

1. Installs a **per-user background service** that starts the proxy on login: a
   systemd user unit on Linux, a launchd agent on macOS, or a Startup entry on
   Windows. It runs `tokpress serve --listen 127.0.0.1:8787`; the foreground
   `tokpress serve` command keeps working exactly as before.
2. Writes **base-URL environment variables** into a managed `env.sh` and sources it
   from your shell profile (`~/.profile`, plus an existing `.bashrc`/`.zshrc`/
   `.zprofile`). Open a new shell afterwards, or source the file.
3. Updates the **config files** of opencode, Claude Code, Cline, Continue and Aider.
   Every file that changes is backed up first, and user settings are merged, never
   replaced. Invalid JSON/YAML is left untouched with a warning.

It is safe to run twice: existing output is rewritten only when it differs.

Prefer not to install anything persistent? `tokpress wrap <tool>` points one tool at a
temporary proxy for a single session (see method 2 below) and undoes its changes on exit.

| Variable / client | Local base URL |
| --- | --- |
| `OPENAI_BASE_URL`, `OPENAI_API_BASE` | `http://127.0.0.1:8787/v1` |
| `ANTHROPIC_BASE_URL` | `http://127.0.0.1:8787` |
| `OPENROUTER_BASE_URL`, `OPENROUTER_API_BASE` | `http://127.0.0.1:8787/openrouter/v1` |
| `GEMINI_BASE_URL`, `GEMINI_API_BASE`, `GOOGLE_GEMINI_BASE_URL` | `http://127.0.0.1:8787/gemini/v1beta/openai` |
| `GROQ_BASE_URL` | `http://127.0.0.1:8787/groq/v1` |
| `DEEPSEEK_BASE_URL` | `http://127.0.0.1:8787/deepseek/v1` |
| `TOGETHER_BASE_URL` | `http://127.0.0.1:8787/together/v1` |

Native Google GenAI clients can set their API base to `http://127.0.0.1:8787/gemini`
(`/v1beta/models/...:generateContent` is forwarded unchanged); the variables above
keep the OpenAI-compatible Gemini endpoint for clients that use it.

OpenAI-style clients need the `/v1` suffix; Anthropic SDKs use the root because they
append `/v1/messages` themselves. One listener serves every provider: request paths
are matched against the built-in route table (`/openai`, `/anthropic`, `/openrouter`,
`/gemini`, `/groq`, `/deepseek`, `/together`), the matching prefix is removed and the
rest is forwarded to that provider. Requests without a route prefix use the default
upstream. Keys and other headers are forwarded untouched and never logged. The `/gemini`
route also compresses native `functionResponse.response` tool output.

Check the installation (binary, service state, listen address, env vars, tool
configs, and a local `/health` check if the proxy is running):

```sh
tokpress doctor
```

The report never contains API keys or tokens. To undo everything:

```sh
tokpress uninstall          # same as: tokpress setup --undo
```

Uninstall stops and removes only the service tokpress installed, removes the managed
env file and profile block, and restores every backed-up tool config byte for byte.
Other software and your own settings are left alone. A second uninstall reports
`nothing to remove`.

### Setup methods, easiest first

| # | Method | Command |
| --- | --- | --- |
| 1 | One-command setup (recommended) | `tokpress setup` |
| 2 | Session-scoped wrapper | `tokpress wrap opencode` (or `claude`, `codex`, `cline`, `aider`, `continue`, `goose`) |
| 3 | Persistent service only | `tokpress install` |
| 4 | Foreground proxy + manual base URL | `tokpress serve` and set the URL yourself |
| 5 | Library / SDK APIs | Rust crate, or the Python SDK |
| 6 | Pipe filter, no proxy | `tokpress trim` |

### 1. One-command setup (recommended)

This is the [Quick start](#quick-start-for-beginners) above:

```sh
tokpress setup       # service + base-URL env vars + known tool configs
tokpress doctor      # verify every piece without printing keys
tokpress uninstall   # undo everything, byte for byte
```

`setup` is safe to run twice. Prefer not to install anything persistent? Use
method 2 for a single session.

### 2. Session-scoped wrapping and unwrapping

Use `wrap` when you want tokpress for one session without installing a background
service or changing anything permanently (a container, a shared machine, a quick
experiment):

```sh
tokpress wrap codex                 # start a temporary proxy, then launch Codex
tokpress wrap aider -- --model gpt-4o-mini   # pass arguments after `--`
tokpress wrap opencode --listen 127.0.0.1:9000
```

`wrap` starts a session proxy if nothing answers `/health` on the listen address,
injects base URLs into the tool's process tree (OpenAI, Anthropic, OpenRouter, Gemini,
Groq, DeepSeek and Together variables), and launches the tool. Session-only changes are
undone when the tool exits:

* A proxy that `wrap` started is stopped again; a proxy that was already running is left
  alone and reused.
* Durable config edits (for example Cline's `openAiBaseUrl`) are backed up under the
  private tokpress state directory and restored byte for byte. Continue gets a temporary
  `CONTINUE_GLOBAL_DIR` instead of a rewritten user config.
* No login service is installed and no persistent environment variables are changed.

If the wrapper is killed, `tokpress unwrap <tool>` restores the recorded files. Running
`wrap` for the same tool also restores a stale session first, so recovery is automatic.
`wrap` works with `opencode`, `claude`, `codex`, `cline`, `aider`, `continue` and
`goose`. Cursor cannot be launched from a terminal, so `tokpress wrap cursor` prints the
base URLs to paste into Cursor's settings. An unknown tool name exits non-zero and lists
the supported tools. See `tokpress --help` for `--command`, `--no-start-proxy` and the
other wrap options.

### 3. Persistent service only

Install or enable just the background service, without writing environment
variables or touching any tool configuration:

```sh
tokpress install
tokpress install --listen 127.0.0.1:9000
tokpress install --no-commands --no-start   # write files, run nothing (containers/CI)
tokpress uninstall
```

`tokpress setup` calls the same service code and adds the env vars and tool
configs on top. Use `install` when you manage client settings yourself.

### 4. Foreground proxy plus a manual base URL

Run the proxy in the current terminal and point clients at it yourself:

```sh
tokpress serve --upstream https://api.openai.com --record --stats
tokpress serve --upstream https://api.anthropic.com --record --stats
```

Then use `http://127.0.0.1:8787/v1` for OpenAI-style clients and
`http://127.0.0.1:8787` for Anthropic SDKs. This is a good first experiment and
needs no service; see [Local HTTP proxy](#local-http-proxy-openai--anthropic-available-now)
and [Use with opencode, Cursor and scripts](#use-with-opencode-cursor-and-scripts).

### 5. Library / SDK APIs

Use the same compressors and proxy in-process from Rust, or drive the installed
binary from Python:

```toml
# Rust
[dependencies]
tokpress = "0.0.1"
```

```python
# Python (the tokpress binary must be installed first)
from tokpress import Tokpress

with Tokpress().serve(upstream="https://api.openai.com") as proxy:
    print(proxy.openai_base_url)   # http://127.0.0.1:<port>/v1
```

See [Library / Rust crate API](#library--rust-crate-api) and
[Python SDK](#python-sdk) for runnable examples and the public modules.

### 6. Pipe filter, no proxy

Compress one command's output through stdin/stdout, with no listener or
configuration at all:

```sh
cargo test 2>&1 | tokpress trim
./gradlew build 2>&1 | tokpress trim
mvn test 2>&1 | tokpress trim
cmake --build build 2>&1 | tokpress trim
ninja -C build 2>&1 | tokpress trim
git diff | tokpress trim --kind diff
rg -n "fetch_user" src | tokpress trim --kind search
```

See [CLI](#cli-available-now) for every kind and opt-out flag.

### Optional transparent mode (advanced, opt-in)

Some applications ignore base-URL environment variables and always call
`https://api.openai.com` or `https://api.anthropic.com` directly. Transparent mode
redirects only the hosts you list to a local TLS listener, then forwards the
decrypted request to the same tokpress proxy used by `setup` and `wrap`. It is
**off by default** and is never enabled by plain `tokpress setup`.

```sh
# Usually needs sudo: it edits the hosts file and the system trust store.
tokpress transparent enable
tokpress transparent status
tokpress transparent run        # foreground TLS listener on 127.0.0.1:443
```

`tokpress setup --transparent` enables it after the normal setup. Use
`--host <host>` one or more times to replace the built-in AI host list, and
`--port` / `--proxy` if the listener or local proxy uses non-default addresses:

```sh
tokpress transparent enable --host api.example.com --port 443 --proxy 127.0.0.1:8787
```

What it changes, and how rollback works:

* A local CA is generated for the listed hosts. The private CA and leaf keys live
  in a private `0700` state directory as `0600` files and are never logged. The
  CA certificate is copied into the platform trust directory (on Linux
  `/usr/local/share/ca-certificates`, refreshed with `update-ca-certificates`).
* A clearly marked `127.0.0.1 <host>` block is added to the hosts file. The original
  bytes are backed up first; all other hosts and lines are left untouched.
* `tokpress transparent disable` restores the original hosts file and trust-store
  certificate byte for byte, removes the generated keys/state and refreshes the
  trust store. `tokpress uninstall` and `tokpress setup --undo` also run this
  rollback, so there is no separate cleanup step.

Certificate-pinned applications cannot be intercepted by a local CA. Known pinned
hosts (`api2.cursor.sh`, `api.githubcopilot.com`, `chatgpt.com`, …) are always
skipped, even if passed with `--host`; Cursor, Copilot and similar tools should use
`tokpress wrap cursor` or a manual base URL instead. Transparent mode also
advertises HTTP/1.1 only, because HTTP/2-only clients cannot be terminated this
way; use `tokpress serve` / `wrap` for those. Tests use fake hosts and trust
directories, so CI never installs a real CA.

Useful setup flags: `--listen <addr>` (also `[serve] listen`), `--no-env`,
`--no-tools`, `--no-start` (write files but do not enable/start the service),
`--no-commands` (never run `systemctl`/`launchctl`; useful in containers and tests),
and `--undo`. `TOKPRESS_SETUP_NO_COMMANDS=1` has the same effect as `--no-commands`.
For test sandboxes the locations can be redirected with `TOKPRESS_CONFIG_DIR`,
`TOKPRESS_STATE_DIR`, `TOKPRESS_ENV_FILE`, `TOKPRESS_PROFILE`, `TOKPRESS_SYSTEMD_DIR`,
`TOKPRESS_LAUNCHD_DIR` and `TOKPRESS_STARTUP_DIR`, together with `HOME`,
`XDG_CONFIG_HOME` and `XDG_STATE_HOME`.

## Install the binary

Every method installs the same single binary. Pick the easiest one for your
machine; afterwards run [`tokpress setup`](#quick-start-for-beginners) once.

### npm (recommended if Node.js is installed)

```sh
npm install -g tokpress
tokpress --version
```

The `tokpress` npm package is a thin launcher. A matching prebuilt binary is
installed from one of its optional dependencies (`tokpress-linux-x64`,
`tokpress-darwin-arm64`, `tokpress-win32-x64`, …) for Linux, macOS and Windows on
x64 and arm64. No compiler is needed.

### One-line installers

Linux and macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/foisalislambd/tokpress/main/scripts/install.sh | sh
```

Windows PowerShell:

```powershell
irm https://raw.githubusercontent.com/foisalislambd/tokpress/main/scripts/install.ps1 | iex
```

Both scripts detect the OS and CPU, download the matching release archive,
verify its SHA-256 checksum, install into a per-user directory and add it to
`PATH` (shell scripts print the export line; PowerShell updates the user PATH).
They never use `sudo` and never ask for an administrator password. Pass
`--dir` / `-InstallDir` to choose another location, `--version` / `-Version` to
pin a release, or `--no-verify` / `-NoVerify` only if you trust the download.
Open a new terminal after the PowerShell installer changes `PATH`.

### Cargo

```sh
cargo install tokpress
```

Requires Rust 1.82 or newer. This is also the fallback for platforms without a
prebuilt binary.

### Homebrew (macOS and Linuxbrew)

This builds the tagged source release with Homebrew's Rust toolchain:

```sh
curl -fsSL https://raw.githubusercontent.com/foisalislambd/tokpress/main/Formula/tokpress.rb -o tokpress.rb
brew install --build-from-source ./tokpress.rb
```

### Prebuilt release binaries

Download `tokpress-<target>.tar.gz` and its `.sha256` file from the
[releases page](https://github.com/foisalislambd/tokpress/releases), verify the
checksum, extract `tokpress` (or `tokpress.exe` on Windows) and put it on your
`PATH`. Supported targets are Linux, macOS and Windows on x64 and arm64; asset
names are listed in [packaging/README.md](packaging/README.md).

Release versions live in [`VERSION.md`](VERSION.md), the single source of truth.
A push to `main` creates a `vX.Y.Z` tag and release only when that version is
strictly newer than the greatest existing tag and every format, clippy, test and
build job passes. The optional `NPM_TOKEN` / `CARGO_REGISTRY_TOKEN` secrets
enable npm and crates.io publishing; without them the workflow skips those
steps. See [packaging/README.md](packaging/README.md#release-workflow).

## CLI (available now)

```sh
# Compress whatever a tool printed. Auto-detects cargo output, pytest / go test /
# Jest reports, npm / pip / Yarn / pnpm install logs, Docker/BuildKit/Podman
# build and image-transfer logs, Gradle / Maven / sbt build logs, CMake / Ninja /
# Meson / MSVC native build logs, Terraform / OpenTofu init/plan/apply logs,
# kubectl rollout/apply/describe/port-forward
# logs, Vite / webpack / Next.js / Rollup / Astro / Nuxt / Parcel build logs,
# Bundler / RSpec / RuboCop / Rake tool output, SwiftPM / Xcode build and test logs,
# TypeScript / ESLint / Ruff / mypy
# diagnostics, grep/ripgrep results,
# diffs, JSON, Rust/Python/Go/JVM/Node.js/.NET stack traces, and generic logs.
cargo test 2>&1 | tokpress trim
pytest 2>&1 | tokpress trim --kind test
npm install 2>&1 | tokpress trim
pip install -r requirements.txt 2>&1 | tokpress trim --kind install
docker build . 2>&1 | tokpress trim --kind container
./gradlew build 2>&1 | tokpress trim
mvn test 2>&1 | tokpress trim
terraform plan 2>&1 | tokpress trim
tofu apply 2>&1 | tokpress trim --kind terraform
kubectl rollout status deployment/web 2>&1 | tokpress trim
kubectl describe pod web-7d9f8c6b4-x2kqp 2>&1 | tokpress trim --kind kubernetes
npm run build 2>&1 | tokpress trim --kind frontend
bundle install 2>&1 | tokpress trim --kind ruby
bundle exec rspec 2>&1 | tokpress trim --kind ruby
bundle exec rubocop 2>&1 | tokpress trim --kind ruby
swift build 2>&1 | tokpress trim --kind swift
swift test 2>&1 | tokpress trim --kind swift
xcodebuild -scheme App build 2>&1 | tokpress trim --kind swift
tsc --noEmit 2>&1 | tokpress trim
ruff check . 2>&1 | tokpress trim
npx eslint . 2>&1 | tokpress trim
rg -n "fetch_user" src | tokpress trim
git diff | tokpress trim --kind diff
curl -s localhost:8080/api | tokpress trim --kind json

# Count estimated tokens.
cat prompt.txt | tokpress count
cat prompt.txt | tokpress count --json
cat prompt.txt | tokpress count --chars-per-token 3

# See what was saved (stderr only, stdout stays pipeable).
cargo test 2>&1 | tokpress trim --stats > test.txt

# Keep selected lossy categories instead of using their defaults.
cargo test 2>&1 | tokpress trim --no-drop-passing-tests
git diff | tokpress trim --no-elide-diff-context
tokpress trim --kind stacktrace --no-drop-std-frames < backtrace.txt
tokpress trim --kind diagnostics --no-drop-diagnostic-context < tsc.txt
tokpress trim --kind native --no-drop-native-progress < build.log
tokpress trim --kind terraform --no-drop-terraform-progress < plan.txt
tokpress trim --kind kubernetes --no-drop-kubernetes-progress < describe.txt
tokpress trim --kind frontend --no-drop-frontend-progress < build.log
tokpress trim --kind ruby --no-drop-ruby-progress < rspec.log
tokpress trim --kind swift --no-drop-swift-progress < build.log
tokpress trim --kind log --no-collapse-repeats < repeated.log
```

By default, `trim` strips ANSI escapes, drops passing test lines (cargo, pytest, `go test`,
Jest/Vitest, Maven surefire test-class starts and sbt ScalaTest rows), elides long unchanged diff
context, drops library stack frames from Rust, Python,
Go, JVM, Node.js and .NET traces (only when an application frame remains), removes source
excerpts from TypeScript/ESLint/Ruff/mypy diagnostics, drops Terraform/OpenTofu provider discovery,
refresh and wait progress, drops kubectl rollout waits, unchanged apply results and normal
describe/port-forward events, drops frontend bundler banners and phase progress, drops Bundler gem
rows, RSpec/RuboCop dot runs and Rake task progress, drops SwiftPM compile-step/package-fetch
and xcodebuild step progress plus XCTest started/passed rows, and collapses consecutive repeated lines. Each lossy category has an independent opt-out flag shown
above; error and diagnostic retention checks remain active in every configuration. Stack traces
always keep the panic/exception header, every `Caused by:`/inner-exception message, every
application frame with its `file:line` location, and a counted marker for removed library frames;
a trace made only of library frames is left unchanged. Test reports
keep every `FAILED`/`FAIL`/`✕` line, exception or error message, `file:line` location, application
stack frame and result summary, and replace the removed passes with a counted marker; library
frames inside an embedded trace follow the same rules. Grep/ripgrep result
lists are regrouped under one `path:` header per run of matches from the same file: every line
number and every byte of matched content is kept, and any line that looks like a diagnostic
(`error`, `warning`, panic, assertion, `file:line`, stack frame) stays completely verbatim with
its full path. Package-manager install logs keep every `WARN`/`ERR!`/`ERROR`/`WARNING` line,
deprecation and peer-dependency notice, collected package, existing installation, dependency
summary and final result; only transient progress (registry fetches, cache hits, download
meters, step banners, spinner frames, release notices) is replaced by a counted marker, and a
failed registry fetch with an HTTP 4xx/5xx status is retained as diagnostic context. Container
build/pull logs keep every Dockerfile step, BuildKit command output, warning or compiler
diagnostic, failing instruction and final image tag/digest; only layer meters, cache banners,
internal loading, export-layer progress and intermediate IDs are counted and removed.
JVM build logs (Gradle, Maven, sbt) keep every Kotlin `e:`/`w:` line, Java compiler error with
its source excerpt and caret, `[ERROR]`/`[WARNING]` row, stack trace and `file:line` location,
failing task/test line, `* What went wrong:`/`* Try:` hint, `BUILD FAILURE`/`BUILD FAILED`,
`[INFO] BUILD FAILURE`, `[error] Failed: Total ...` summary and the final `Total time` line;
only wrapper/daemon startup, dependency downloads, artifact transforms, configuration-cache
bookkeeping, per-task execution, compiler/resource-copy progress and passing test rows are
counted and removed. A failed Gradle/Maven build can still contain a Java/Scala traceback, which
follows the stack-frame rules above.
Native CMake/Ninja/Meson/MSVC build logs keep every compiler diagnostic (`error:`/`warning:`/
`note:`, MSVC `error Cxxxx`), source excerpt and caret, `file:line:column` or
`file(line,column)` location, linker error (`undefined reference to ...`, `collect2: error:`),
failing `make`/`ninja` row, CMake `-- Configuring done` / `-- Generating done` / `-- Found ...`
result, the final `[100%] Built target ...` row, and every MSVC `Build FAILED.` /
`Build succeeded.` / `========== Build: ... ==========` / `Time Elapsed` summary. Only CMake
configure probes, per-object build rows, Meson's configure preamble, Ninja step rows and MSVC
source-name/compile progress are counted and removed; detection needs a real tool marker plus two
progress rows, so an application log that merely mentions CMake or prints a `[ 10%]` row stays
generic.
Terraform/OpenTofu logs keep the whole plan (every `# resource will ...` comment and attribute
change, including `# forces replacement`), every `Error:`/`Warning:` block with its
`on file.tf line N:` location and source excerpt, and the `Plan:`, `Apply complete!`,
`Destroy complete!`, `No changes.` and `Outputs:` summaries; only provider discovery/download,
`Reading...` / `Refreshing state...` rows and per-resource wait timers are counted and removed.
A provider panic inside an apply follows the stack-frame rules above.
kubectl output keeps every `created` / `configured` / `deleted` result and rollout success
summary, every `Warning` event (`BackOff`, `Unhealthy`, `FailedMount`, ...), probe failure,
`file:line` log location, container state/reason, exit code and `Conditions:` row, and every
`Error from server (...)` block with its detail lines; only rollout wait timers, `unchanged`
apply results, normal container lifecycle events and per-connection port-forward rows are
counted and removed. A controller crash inside kubectl output follows the stack-frame rules
above. Detection needs a real kubectl marker plus two progress lines, so an application log
that merely mentions Kubernetes stays generic.
Frontend bundler logs (Vite, webpack, Next.js, Rollup, Astro, Nuxt and Parcel) keep every bundler
error/warning (`ERROR in ...`, `[vite:...]`, `[!]`, `@parcel/...`, `Failed to compile.`), source
file and `file:line:column` location, code frame and caret, emitted asset table, Next.js route
table and final build summary; only banners, phase lines, module inventories and timing progress
are counted and removed. A Node.js/plugin traceback inside a build follows the stack-frame rules
above. Detection needs a real bundler marker plus two progress lines, so an application log that
merely mentions Vite or webpack stays generic.
Ruby toolchain logs keep Bundler resolution errors and `Bundle complete!`, RSpec's `Failures:` /
`Failed examples:` blocks with every `Failure/Error:`, failing example, backtrace `file:line` frame
and `N examples, M failures` summary, RuboCop's `path.rb:line:column: C/W/E: ...` offense headers
with message, source excerpt, caret and `files inspected` summary, and Rake's `rake aborted!`,
exception, task frames and `Tasks: TOP =>` summary. Only gem fetch/install/use rows, resolution and
`Inspecting N files` banners, dot progress runs, RSpec timing and Rake invoke/execute rows are
counted and removed. Detection needs a real Ruby tool marker plus two progress lines, so an
application log that merely mentions RSpec or Bundler stays generic.
SwiftPM/Xcode logs keep Swift compiler errors, warnings, notes, `file.swift:line:column` locations and
source/caret excerpts, `** BUILD FAILED **` and `=== BUILD TARGET ... ===`, the
`The following build commands failed:` block, every XCTest failing case with its assertion and
`Executed N tests, with M failures` summary, and `Build complete!`. Only compile-step counters,
package fetch/version chatter, xcodebuild step banners and XCTest started/passed rows are counted
and removed. Detection needs a real Swift/Xcode marker plus two progress lines, so an application
log that merely mentions Swift stays generic.
TypeScript/ESLint/Ruff/mypy diagnostics keep every header, error/warning message, note, help
line, `file:line:column` location and summary; only the repeated source excerpt (the numbered
code line and its caret underline, or Ruff's gutter) is replaced by one counted marker.
Detection requires a real tool header plus excerpt lines or a tool summary, so a generic
application log that merely contains the word `error` is not reclassified.

`trim` never makes output larger in estimated tokens or bytes: if compression cannot help (or
the input is malformed, unknown, or not UTF-8), the original text is passed through unchanged.
Errors, failing test names, panic messages, exception types and `file:line` locations are
preserved by design; removed runs are replaced with `[tokpress: N ... omitted]` markers.
`trim` and `count` reject stdin larger than 16 MiB (16,777,216 bytes) to bound memory use.

## Local HTTP proxy: OpenAI + Anthropic + Gemini (available now)

```sh
# Listen locally and forward to OpenAI (the default upstream).
tokpress serve --stats

# Or select an Anthropic or other compatible upstream and local address.
tokpress serve --upstream https://api.anthropic.com --stats
tokpress serve --listen 127.0.0.1:8787 --upstream https://api.example.com
```

For OpenAI-style clients, set the base URL to `http://127.0.0.1:8787/v1`. For Anthropic SDKs,
set it to the root `http://127.0.0.1:8787` because the SDK appends `/v1/messages` itself. Use the
corresponding root upstream (`https://api.anthropic.com`, not `https://api.anthropic.com/v1`);
request paths are appended verbatim. The proxy supports `/v1/chat/completions`, `/v1/responses`,
`/v1/models`, Anthropic `/v1/messages`, and native Gemini `/v1beta/models/<model>:generateContent`
and `:streamGenerateContent`; other paths are forwarded unchanged. Both ordinary responses and
streaming SSE responses are passed through, with streamed chunks flushed as they arrive. Anthropic
event streams (including `message_start`, content-block deltas, and `message_stop`) and Gemini SSE
events are forwarded without rewriting. API keys, other end-to-end headers, and query strings are
forwarded to the upstream and are never logged.

On supported OpenAI requests, only tool/function result text is compressed. On Anthropic messages
requests, only string `tool_result` content and text blocks inside `tool_result` content arrays
are compressed. On native Gemini requests, only string values inside a
`contents[].parts[].functionResponse.response` object are compressed (for example the `result`
field returned by a shell tool). System prompts, ordinary messages, model text, function-call
arguments, tool definitions, images, documents, `cache_control` markers, and other fields are left
semantically untouched. Invalid JSON, unsupported request shapes, and requests that would not
shrink are forwarded byte for byte. On a representative Gemini `functionResponse` body carrying the
cargo failure fixture, the layer-1 rewrite measured **495 → 386 estimated tokens (−22.0%)** and
**1,978 → 1,542 bytes (−22.0%)** while keeping `error[E0425]`, `test result: FAILED` and
`src/lib.rs:5:9`. The layer-3 prefix guard protects leading Gemini `contents` exactly as it does
for OpenAI and Anthropic. Use `--no-compress` to disable rewriting completely. Request bodies are
capped at 16 MiB by default (`--max-body-bytes <n>`); `TOKPRESS_LISTEN`, `TOKPRESS_UPSTREAM`,
and `TOKPRESS_MAX_BODY_BYTES`
provide environment-variable defaults. `GET /health` is a local health check and does not contact
the upstream.

### Conversation pruning (opt-in)

Two lossy conversation-level steps are available and **off by default**, because they rewrite
older turns and can therefore reduce a provider prompt-cache hit:

```sh
# Replace old, large tool results with short stubs that keep every diagnostic.
tokpress serve --prune --stats

# Also replace repeated byte-identical file reads with a pointer to the first read.
tokpress serve --prune --dedup-reads --stats
```

`--keep-recent <n>` (default 2) always keeps the most recent tool results verbatim,
`--prune-min-bytes <n>` (default 2048) is the minimum result size considered for pruning, and
`--max-kept-lines <n>` (default 32) leaves a result completely intact if it contains more
diagnostic lines than that. `--dedup-min-bytes <n>` (default 256) is the minimum read size for
deduplication. Only explicit file-read tools (arguments with `file_path`/`path`/`filename` and a
read-like name, never `write`/`edit`/`shell`/search tools) are deduplicated, and only when the
content is byte-identical. Message roles, tool call IDs, `is_error`, images, documents and
`cache_control` markers are preserved. Native Gemini `functionResponse.response` string values
take part too: old large strings are replaced by diagnostic-preserving stubs while keys and
scalars such as `exitCode` remain, and a repeated read is only linked to a file when its tool name
maps to one unambiguous read path in the conversation (an ambiguous name is never deduplicated).
Diagnostics are never dropped: a stub keeps every error,
warning, panic line, failing-test line, `file:line` location and stack frame it can, and if there
is too much diagnostic content the result is left untouched. The same environment variables
(`TOKPRESS_PRUNE`, `TOKPRESS_DEDUP_READS`, `TOKPRESS_KEEP_RECENT`,
`TOKPRESS_PRUNE_MIN_BYTES`, `TOKPRESS_DEDUP_MIN_BYTES`, `TOKPRESS_MAX_KEPT_LINES`) are supported.
On a project-written Gemini body combining two repeated reads and one stale cargo failure, layer 2
measured **1,169 → 794 estimated tokens (−32.1%)** and **4,676 → 3,175 bytes (−32.1%)** while
keeping `error[E0425]`, `test result: FAILED` and `src/lib.rs:5:9`.

### Cache-friendly prompt prefixes (layer 3)

tokpress never reorders messages, tool definitions or other request fields, and serialisation is
deterministic, so an untouched prefix serialises to the same bytes on every turn. By default the
last Anthropic `cache_control` marker defines the cache boundary: every message up to and including
that marker is left completely unchanged, and content after it may still be compressed. Use
`--no-respect-cache-control` (or env `TOKPRESS_RESPECT_CACHE_CONTROL=0`) to allow rewriting inside
the marked prefix. `--protect-prefix-messages <n>` (default 0; env
`TOKPRESS_PROTECT_PREFIX_MESSAGES`) additionally keeps the first n messages/items verbatim for
clients that delimit cache prefixes differently.

Because pruning and dedup rewrite older turns, combining them with a cache boundary can reduce
provider cache hits. A marker on a tool result therefore protects that result from pruning unless
marker protection is explicitly disabled; markers themselves are always preserved on rewritten
blocks. Tests assert byte-identical serialised message prefixes across turns for OpenAI chat,
OpenAI Responses and Anthropic messages requests. Layer 3 is about cache stability, not additional
token savings, so no new savings are claimed for it.

Token estimates use a documented heuristic: one token per `chars_per_token` ASCII characters
(default 4, range 1–16) plus one token per non-ASCII code point. Set the divisor with
`--chars-per-token <n>`, env `TOKPRESS_CHARS_PER_TOKEN`, or `[estimate] chars_per_token`; it also
drives the never-grow safety checks. Different providers and models tokenize differently, so the
proxy can also use per-provider/model overrides from `[estimate.profiles]`
(`provider/model`, `provider/*` or `*/model`; exact beats provider-wide, then model-wide, then the
global divisor). `tokpress calibrate` suggests a global value and
`tokpress calibrate --by-profile` suggests one per profile from the provider's own usage counts
(see below).

For model-exact counts, `tokpress count` can call a local tokenizer executable instead of the
heuristic. tokpress writes the UTF-8 text to its stdin and reads one non-negative integer from
stdout:

```sh
# Any script or program that prints an exact count for stdin works.
tokpress count --tokenizer-command ~/bin/count-tokens < prompt.txt
TOKPRESS_TOKENIZER_COMMAND=~/bin/count-tokens tokpress count < prompt.txt

# Or make it the default for `count`:
# [estimate]
# tokenizer_command = "/home/me/bin/count-tokens"
```

The command is run directly (no shell, no arguments; use a wrapper script if your tokenizer needs
options), stderr is discarded, and output is capped at 64 KiB with a 30-second timeout. A missing,
failing or malformed command makes `count` exit 1 with a clear error instead of silently returning
a heuristic number. `--no-tokenizer-command` ignores a configured command for one run. Only
`count` uses the command: `trim` and the proxy keep the in-process heuristic so per-request
compression stays fast and cannot fail because of an external process. `count --json` reports
`"tokenizer":"command"` or `"tokenizer":"heuristic"`.

## Measuring savings

Recording is opt-in, and measurement never breaks a request or a filter run:

```sh
# Record each filter run in the local store.
cargo test 2>&1 | tokpress trim --record > test.txt

# Record proxy requests too (combine with --stats for a stderr line per request).
tokpress serve --record --stats

# Report cumulative savings, as JSON, or just the store path.
tokpress stats
tokpress stats --json
tokpress stats --path

# Narrow a report to one source, kind or time window.
tokpress stats --source trim --kind cargo
tokpress stats --source proxy --since 7d

# Export matching entries as CSV (stdout or a private file).
tokpress stats --csv --source proxy
tokpress stats --export ~/savings.csv --since 30d
```

The store is an append-only JSONL file (one small object per run). It contains only a timestamp,
source (`trim`/`proxy`), compressor kind or request path, token/byte sizes, edit counts and (when the
provider reported it) the provider's own token usage. Request bodies, prompts, headers, API keys and
response text are never written. On Unix the file is created with mode `0600`. A missing file reads
as an empty store, and malformed or older-version lines are skipped and counted instead of failing
the command. The text and JSON reports also total compressed tool outputs, pruned results and deduped
reads when those layers ran. The path is resolved in this order:

1. `TOKPRESS_STATS_PATH`
2. `[stats] path` in the config file
3. `$TOKPRESS_DATA_DIR/stats.jsonl`
4. `$XDG_DATA_HOME/tokpress/stats.jsonl`
5. `$HOME/.local/share/tokpress/stats.jsonl`

`--record` / `--no-record` (env `TOKPRESS_RECORD_STATS`, config `[stats] record`) controls
recording independently of `--stats`, which only prints a line to stderr.

### Provider-reported usage

When the proxy is measuring (`--stats` or `--record`), it passively reads the provider's usage
object from generation responses and records the real input, output and cached-input token counts
next to tokpress's own estimates. The response bytes, status and headers are still forwarded
verbatim, and streamed SSE chunks are inspected without being buffered or delayed.

Supported shapes are OpenAI chat completions (`usage.prompt_tokens`, `usage.completion_tokens`,
`usage.prompt_tokens_details.cached_tokens`), OpenAI Responses (`usage.input_tokens`,
`usage.output_tokens`, `usage.input_tokens_details.cached_tokens`), Anthropic Messages
(`usage`/`message.usage` with `input_tokens`, `output_tokens` and `cache_read_input_tokens`,
including `message_start`/`message_delta` streaming events) and native Gemini
`usageMetadata.promptTokenCount` / `candidatesTokenCount` / `cachedContentTokenCount`
(non-streaming, SSE, and JSON-array streams). A provider that does not return usage,
or a client that streams OpenAI chat completions without `stream_options.include_usage`, simply
records no provider usage for that request. `tokpress stats` then prints:

```text
provider usage: 2 request(s), input 150 tokens, output 25, cached 40
calibration: estimate 100 vs actual input 150 tokens (1.50x actual/estimate)
```

The `usage` object in `--json` reports has the same totals per group (`requests`, `input_tokens`,
`output_tokens`, `cached_input_tokens`, `estimated_input_tokens`,
`actual_to_estimate_ratio` and `suggested_chars_per_token`), while `trim` entries always report
zero usage. Proxy entries also carry short, lower-cased `provider` and `model` labels derived from
the matched route and the request's `model` field or native Gemini URL path (never from prompts or
headers), and `--json` adds a `by_profile` array with the same totals per `provider/model`. This is a calibration signal,
not a replacement for the estimator: provider input counts include protocol overhead, tool
definitions and system text, so a ratio above 1.0 is normal.

### Calibrating the estimator

Each proxy entry records the divisor that produced its estimate. `tokpress calibrate` combines
those with provider input counts and suggests the divisor that would have matched them best:

```sh
tokpress calibrate
tokpress calibrate --json
tokpress calibrate --since 7d
tokpress calibrate --apply

# One suggestion per provider/model, optionally written to [estimate.profiles].
tokpress calibrate --by-profile
tokpress calibrate --by-profile --json
tokpress calibrate --by-profile --apply
```

The text report shows the provider totals, the current divisor and the suggestion. `--apply`
writes `[estimate] chars_per_token` into the config file as a minimal byte-preserving edit:
comments, other tables and line endings are kept, an existing key is replaced in place, and the
edit is validated before the file is replaced. Running it again with the same suggestion changes
nothing. A malformed config is never overwritten, and `--apply` can create a missing config file.
Without provider usage the command exits 1 with a clear message (JSON reports
`"suggested_chars_per_token": null`). The suggestion is a heuristic: it uses recorded estimates,
not an exact tokenizer.

`--by-profile` groups the same usage by `provider/model` and suggests a divisor for each. With
`--apply` it writes `[estimate.profiles]` entries instead of the global key, using the same
byte-preserving, idempotent edit and refusing to write an invalid config:

```toml
[estimate.profiles]
openai/gpt-4o = 4
anthropic/* = 3
```

Keys are lower-cased. `provider/model` is exact, `provider/*` applies to every model of a
provider, and `*/model` applies to that model at any provider. The proxy resolves them in that
order (exact, provider-wide, model-wide, global) for measurement, never-grow checks and
pruning/dedup decisions, and records the divisor it used with each entry. Profiles with no
provider-reported usage are not invented; the command reports only what the store measured.

`stats --source trim|proxy`, `--kind <kind>` and `--since <duration>` filter entries before
aggregation; a kind is an exact compressor kind (`cargo`, `test`, `search`, `install`, `container`,
`build`, `native`, `frontend`, `ruby`, `swift`, `diff`, `json`, `diagnostics`, `stacktrace`, `log`, `auto`) or request route (`/v1/chat/completions`, `/v1/responses`,
`/v1/messages`). A duration is a
non-negative number of seconds with an optional `s`/`m`/`h`/`d`/`w` suffix (`90s`, `2h`, `7d`),
meaning "recorded at or after now minus that window". Filters can be combined, apply to the text,
JSON and CSV reports, and are echoed in JSON under `filters` alongside `filtered_lines`. Malformed
lines remain counted separately under `skipped_lines`.

`--csv` prints one row per matching entry with columns
`timestamp,source,kind,before_tokens,after_tokens,before_bytes,after_bytes,tool_outputs,pruned_results,deduped_reads,usage_input_tokens,usage_output_tokens,usage_cached_input_tokens,provider,model`
(timestamp is Unix seconds; kinds containing commas or quotes are CSV-escaped; the three usage
columns are empty when the provider reported none, and the two profile columns are empty for
`trim` entries and older records). `--export <path>` writes the same CSV to a file
created with mode `0600` on Unix. Neither contains bodies, prompts, headers or credentials.
`--json`, `--csv` and `--export` are mutually exclusive; `--path` still wins and prints only the
store path.

## Configuration

Zero configuration works. An optional TOML file supplies defaults; command-line flags win over
environment variables, which win over the file, which wins over the built-in defaults. The default
path is `$TOKPRESS_CONFIG`, else `$XDG_CONFIG_HOME/tokpress/config.toml`, else
`$HOME/.config/tokpress/config.toml`. Use `--config <path>` for another file or `--no-config` to
ignore configuration files. Unknown tables or keys are errors, so typos fail loudly.

A complete, copyable example lives in [config.example.toml](config.example.toml). A minimal one:

```toml
[serve]
listen = "127.0.0.1:8787"
upstream = "https://api.openai.com"
stats = true

[serve.prune]
enabled = true
dedup_reads = true

[serve.cache]
protect_prefix_messages = 2

[estimate]
chars_per_token = 4

[estimate.profiles]
openai/gpt-4o = 4
anthropic/* = 3

[stats]
record = true
# path = "~/.local/share/tokpress/stats.jsonl"
```

Environment variables mirror the flags:

| Area | Variables |
| --- | --- |
| Config | `TOKPRESS_CONFIG` |
| `trim` | `TOKPRESS_KIND`, `TOKPRESS_STRIP_ANSI`, `TOKPRESS_DROP_PASSING_TESTS`, `TOKPRESS_ELIDE_DIFF_CONTEXT`, `TOKPRESS_DROP_STD_FRAMES`, `TOKPRESS_DROP_NATIVE_PROGRESS`, `TOKPRESS_DROP_TERRAFORM_PROGRESS`, `TOKPRESS_DROP_KUBERNETES_PROGRESS`, `TOKPRESS_DROP_FRONTEND_PROGRESS`, `TOKPRESS_DROP_RUBY_PROGRESS`, `TOKPRESS_DROP_SWIFT_PROGRESS`, `TOKPRESS_DROP_DIAGNOSTIC_CONTEXT`, `TOKPRESS_COLLAPSE_REPEATS` |
| Estimate | `TOKPRESS_CHARS_PER_TOKEN` |
| `serve` | `TOKPRESS_LISTEN`, `TOKPRESS_UPSTREAM`, `TOKPRESS_COMPRESS`, `TOKPRESS_MAX_BODY_BYTES`, `TOKPRESS_STATS` |
| Pruning | `TOKPRESS_PRUNE`, `TOKPRESS_DEDUP_READS`, `TOKPRESS_KEEP_RECENT`, `TOKPRESS_PRUNE_MIN_BYTES`, `TOKPRESS_DEDUP_MIN_BYTES`, `TOKPRESS_MAX_KEPT_LINES` |
| Cache | `TOKPRESS_PROTECT_PREFIX_MESSAGES`, `TOKPRESS_RESPECT_CACHE_CONTROL` |
| Stats | `TOKPRESS_RECORD_STATS`, `TOKPRESS_STATS_PATH`, `TOKPRESS_DATA_DIR` |
| Setup (test/sandbox) | `TOKPRESS_SETUP_NO_COMMANDS`, `TOKPRESS_CONFIG_DIR`, `TOKPRESS_STATE_DIR`, `TOKPRESS_ENV_FILE`, `TOKPRESS_PROFILE`, `TOKPRESS_SYSTEMD_DIR`, `TOKPRESS_LAUNCHD_DIR`, `TOKPRESS_STARTUP_DIR` |

Boolean environment variables accept `1/0`, `true/false`, `yes/no` and `on/off`.

## Library / Rust crate API

The same compression pipeline is available as a library:

```toml
[dependencies]
tokpress = "0.0.1"
```

```rust
use tokpress::compress::{compress, detect, Kind, Options};
use tokpress::{proxy::ProxyConfig, tokens};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let raw = "running 2 tests\n\
               test tests::it_adds ... ok\n\
               test tests::it_subtracts ... ok\n\
               test result: ok. 2 passed; 0 failed; 0 ignored\n";

    assert_eq!(detect(raw), Kind::Cargo);
    let outcome = compress(raw, &Options::default());
    println!(
        "{} -> {} estimated tokens",
        tokens::estimate(raw),
        tokens::estimate(&outcome.text)
    );

    // Or run the same local proxy in-process:
    let _config = ProxyConfig::default();
    Ok(())
}
```

Public modules:

| Module | What it provides |
| --- | --- |
| `compress` | Layer-1 compressors, `detect`, `Kind`, `Options`, `Outcome` |
| `tokens` | The documented token estimator (`estimate`, `measure`) |
| `config` | Optional TOML configuration (`Config`, `load`, `parse`) |
| `proxy` | `Proxy`, `ProxyConfig`, `Route`, `PruneConfig`, `CacheConfig` |
| `stats` | `StatsStore`, `StatsEntry`, `StatsFilter`, `TokenUsage` |
| `setup` / `wrap` | The installation and session helpers used by the CLI |
| `cli` | The complete command-line interface (`run`) |

`compress` never grows its input, keeps errors and `file:line` locations, and
returns the original text when a candidate is not smaller in both estimated
tokens and bytes. Build the API docs locally with `cargo doc --open`, or read
them at <https://docs.rs/tokpress>. The crate is Apache-2.0.

### Python SDK

`python/` contains a dependency-free SDK that drives the same binary and proxy.
Install it from a checkout (or `pip install tokpress-sdk` once published):

```sh
pip install ./python
```

The SDK does not bundle the binary. Install tokpress first (`npm install -g
tokpress`, `cargo install tokpress`, Homebrew, or a release installer); the SDK
finds it on `PATH`, honours `TOKPRESS_BIN`, and also uses
`target/debug/tokpress` in a source checkout.

```python
from tokpress import Tokpress

with Tokpress().serve(upstream="https://api.openai.com", args=["--record"]) as proxy:
    response = proxy.post_json(
        "/v1/chat/completions",
        {"model": "gpt-4o-mini", "messages": [{"role": "user", "content": "hello"}]},
        headers={"Authorization": "Bearer $OPENAI_API_KEY"},
    )
    print(proxy.openai_base_url, response.status)

sdk = Tokpress()
compressed = sdk.trim("running 1 test\ntest a ... ok\ntest result: ok. 1 passed\n")
print(sdk.count(compressed), sdk.count_details(compressed))
```

`proxy.anthropic_base_url` is the root URL for Anthropic clients.
`listen="127.0.0.1:0"` picks a free port; a session started by the SDK stops on
exit, and `Tokpress.attach(url)` attaches to an existing proxy without stopping
it. `tokpress.environment()` returns the same base-URL variables as
`tokpress setup`. See [python/README.md](python/README.md) for configuration,
`trim_bytes`, and the security notes.

## Use with opencode, Cursor and scripts

Start the proxy once, then point clients at it. The proxy forwards each client's own key and
headers to the upstream; it never stores or logs them. If you already ran `tokpress setup`, the
background service and base URLs are configured for you — the manual steps below are the
foreground method, useful for a first experiment or a machine where you do not want a service.

```sh
tokpress serve --upstream https://api.openai.com --record --stats
# or, for Anthropic-compatible clients:
tokpress serve --upstream https://api.anthropic.com --record --stats
```

- **OpenAI-compatible clients (opencode, Cursor, scripts):** set the base URL to
  `http://127.0.0.1:8787/v1`. In Cursor this is Settings → Models → OpenAI API → *Override OpenAI
  Base URL*. For opencode, point the provider's base URL at the same address (or export
  `OPENAI_BASE_URL` where the client honours it). Keep using your normal API key.
- **Anthropic-compatible clients:** set the base URL to the root `http://127.0.0.1:8787`
  (for example `ANTHROPIC_BASE_URL=http://127.0.0.1:8787`), because the SDK appends
  `/v1/messages` itself.
- **Scripts:** `OPENAI_BASE_URL=http://127.0.0.1:8787/v1` with the OpenAI SDK, or a plain request:

  ```sh
  curl http://127.0.0.1:8787/v1/chat/completions \
    -H "Authorization: Bearer $OPENAI_API_KEY" \
    -H "Content-Type: application/json" \
    -d '{"model":"gpt-4o-mini","messages":[{"role":"user","content":"hello"}]}'
  ```

`GET http://127.0.0.1:8787/health` is a local health check and never contacts the upstream.

## Measured savings

`cargo run --release --example bench` runs the default `trim` pipeline over the test fixtures and
prints this table (run it to reproduce the numbers; nothing is estimated by hand). The corpus
includes four inputs that layer 1 deliberately cannot shrink, so the total is not inflated:

| Fixture | Detected kind | Tokens | Saved | Bytes | Saved |
| --- | --- | ---: | ---: | ---: | ---: |
| `cargo_test_output.txt` | cargo | 455 → 349 | 23.3% | 1820 → 1395 | 23.4% |
| `cargo_test_embedded_diff.txt` | cargo | 464 → 408 | 12.1% | 1856 → 1629 | 12.2% |
| `pytest_output.txt` | test | 494 → 393 | 20.4% | 1974 → 1569 | 20.5% |
| `go_test_output.txt` | test | 117 → 80 | 31.6% | 468 → 317 | 32.3% |
| `jest_output.txt` | test | 277 → 158 | 43.0% | 1090 → 629 | 42.3% |
| `grep_output.txt` | search | 339 → 283 | 16.5% | 1353 → 1131 | 16.4% |
| `npm_install_output.txt` | install | 692 → 223 | 67.8% | 2739 → 890 | 67.5% |
| `pip_install_output.txt` | install | 657 → 323 | 50.8% | 2538 → 1291 | 49.1% |
| `docker_build_output.txt` | container | 354 → 275 | 22.3% | 1413 → 1100 | 22.2% |
| `docker_build_success.txt` | container | 456 → 253 | 44.5% | 1824 → 1009 | 44.7% |
| `docker_pull_output.txt` | container | 248 → 54 | 78.2% | 991 → 214 | 78.4% |
| `gradle_build_output.txt` | build | 410 → 201 | 51.0% | 1637 → 801 | 51.1% |
| `gradle_build_failure.txt` | build | 328 → 278 | 15.2% | 1310 → 1110 | 15.3% |
| `maven_build_output.txt` | build | 646 → 384 | 40.6% | 2584 → 1535 | 40.6% |
| `maven_build_failure.txt` | build | 1178 → 501 | 57.5% | 4710 → 2004 | 57.5% |
| `sbt_build_output.txt` | build | 419 → 254 | 39.4% | 1676 → 1013 | 39.6% |
| `cmake_build_output.txt` | native | 311 → 113 | 63.7% | 1243 → 451 | 63.7% |
| `cmake_build_failure.txt` | native | 300 → 233 | 22.3% | 1199 → 929 | 22.5% |
| `ninja_build_output.txt` | native | 305 → 54 | 82.3% | 1220 → 215 | 82.4% |
| `msvc_build_failure.txt` | native | 350 → 262 | 25.1% | 1398 → 1045 | 25.3% |
| `webpack_build_success.txt` | frontend | 315 → 140 | 55.6% | 1257 → 560 | 55.4% |
| `vite_build_success.txt` | frontend | 99 → 81 | 18.2% | 389 → 316 | 18.8% |
| `vite_build_failure.txt` | frontend | 258 → 239 | 7.4% | 1030 → 955 | 7.3% |
| `nextjs_build_failure.txt` | frontend | 179 → 120 | 33.0% | 710 → 475 | 33.1% |
| `rollup_build_failure.txt` | frontend | 129 → 128 | 0.8% | 514 → 509 | 1.0% |
| `astro_build_failure.txt` | frontend | 139 → 110 | 20.9% | 552 → 435 | 21.2% |
| `nuxt_build_success.txt` | frontend | 70 → 33 | 52.9% | 271 → 129 | 52.4% |
| `parcel_build_failure.txt` | frontend | 156 → 136 | 12.8% | 622 → 544 | 12.5% |
| `bundle_install_output.txt` | ruby | 229 → 45 | 80.3% | 914 → 178 | 80.5% |
| `bundle_install_failure.txt` | ruby | 102 → 68 | 33.3% | 406 → 270 | 33.5% |
| `rspec_output.txt` | ruby | 245 → 220 | 10.2% | 978 → 878 | 10.2% |
| `rubocop_output.txt` | ruby | 97 → 91 | 6.2% | 387 → 362 | 6.5% |
| `rake_failure.txt` | ruby | 105 → 86 | 18.1% | 420 → 343 | 18.3% |
| `swift_build_success.txt` | swift | 326 → 67 | 79.4% | 1303 → 268 | 79.4% |
| `swift_build_failure.txt` | swift | 159 → 92 | 42.1% | 634 → 368 | 42.0% |
| `xcodebuild_failure.txt` | swift | 298 → 194 | 34.9% | 1189 → 773 | 35.0% |
| `swift_test_failure.txt` | swift | 232 → 116 | 50.0% | 928 → 462 | 50.2% |
| `terraform_init_output.txt` | terraform | 269 → 184 | 31.6% | 1073 → 736 | 31.4% |
| `terraform_plan_output.txt` | terraform | 287 → 214 | 25.4% | 1146 → 854 | 25.5% |
| `terraform_plan_failure.txt` | terraform | 222 → 206 | 7.2% | 876 → 814 | 7.1% |
| `terraform_apply_output.txt` | terraform | 142 → 37 | 73.9% | 565 → 146 | 74.2% |
| `kubectl_rollout_output.txt` | kubernetes | 250 → 35 | 86.0% | 998 → 138 | 86.2% |
| `kubectl_apply_failure.txt` | kubernetes | 193 → 165 | 14.5% | 772 → 660 | 14.5% |
| `kubectl_describe_failure.txt` | kubernetes | 530 → 410 | 22.6% | 2120 → 1640 | 22.6% |
| `kubectl_portforward_output.txt` | kubernetes | 105 → 35 | 66.7% | 420 → 140 | 66.7% |
| `tsc_output.txt` | diagnostics | 136 → 93 | 31.6% | 541 → 372 | 31.2% |
| `ruff_output.txt` | diagnostics | 162 → 119 | 26.5% | 646 → 474 | 26.6% |
| `eslint_output.txt` | diagnostics (unchanged) | 96 → 96 | 0.0% | 381 → 381 | 0.0% |
| `mypy_output.txt` | diagnostics (unchanged) | 80 → 80 | 0.0% | 317 → 317 | 0.0% |
| `git_diff.txt` | diff | 365 → 309 | 15.3% | 1457 → 1234 | 15.3% |
| `rust_backtrace.txt` | stacktrace | 200 → 100 | 50.0% | 799 → 400 | 49.9% |
| `python_traceback.txt` | stacktrace | 173 → 78 | 54.9% | 691 → 311 | 55.0% |
| `go_panic_output.txt` | stacktrace | 297 → 184 | 38.0% | 1185 → 734 | 38.1% |
| `java_exception.txt` | stacktrace | 235 → 157 | 33.2% | 940 → 627 | 33.3% |
| `nodejs_stacktrace.txt` | stacktrace | 156 → 74 | 52.6% | 622 → 293 | 52.9% |
| `dotnet_exception.txt` | stacktrace | 222 → 175 | 21.2% | 888 → 697 | 21.5% |
| `repeated_log.txt` | log | 127 → 91 | 28.3% | 508 → 362 | 28.7% |
| `ansi_log.txt` | log | 63 → 41 | 34.9% | 250 → 163 | 34.8% |
| `pretty.json` | json | 59 → 44 | 25.4% | 233 → 175 | 24.9% |
| `invalid.json` | log (unchanged) | 15 → 15 | 0.0% | 60 → 60 | 0.0% |
| `repeated_file_read.txt` | log (unchanged) | 479 → 479 | 0.0% | 1913 → 1913 | 0.0% |
| **Total** | | **16801 → 10466** | **37.7%** | **66948 → 41743** | **37.6%** |

Layer-2 pruning and repeated-read deduplication are measured separately in the M4 notes in
[ROADMAP.md](ROADMAP.md); layer 3 intentionally claims no token savings, only byte-identical
prefixes.

## Production readiness checklist

Use this list before deploying tokpress or cutting a release:

- **Cargo gates.** `cargo fmt --all --check`, `cargo build --workspace`,
  `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`
  must all pass. `sh scripts/test-all.sh` runs them in that order.
- **End-to-end gate.** The same script starts a loopback mock upstream and
  `tokpress serve`, proves that a cargo tool result is compressed while its error
  and failing-test lines survive, proves that invalid JSON and credentials are
  forwarded untouched, and runs `setup` → `doctor` → `uninstall` against a
  disposable prefix with byte-for-byte rollback assertions. CI runs the script on
  every push to `main`.
- **Release workflow.** `VERSION.md` is the single source of truth. A push to
  `main` tags and releases only when the version is strictly greater than the
  latest `vX.Y.Z` tag and every check passes; the six platform archives,
  checksums and `SHA256SUMS` are attached to the GitHub release. npm and
  crates.io publishing run only when `NPM_TOKEN` / `CARGO_REGISTRY_TOKEN` exist,
  and tokens are never echoed.
- **Secret redaction.** API keys and `Authorization` headers are forwarded to the
  upstream untouched but never logged, stored in stats, written to configs or
  printed by `doctor`. The stats store contains only timestamps, labels, sizes
  and counts and is created as a private `0600` file on Unix. Tests use fake keys
  only and assert that no output contains them.
- **Rollback.** `tokpress uninstall` / `tokpress setup --undo` stop and remove only
  the service tokpress installed, remove the managed env file and profile block,
  and restore every changed tool config byte for byte. `tokpress unwrap <tool>` (or
  the next `wrap`) restores an interrupted session. `tokpress transparent disable`
  restores the hosts file and trust-store certificate exactly. A second uninstall
  is a harmless `nothing to remove`.
- **Supported platforms.** Linux, macOS and Windows on x64 and arm64 (prebuilt,
  npm, Cargo, Homebrew from source). `setup` uses a systemd user unit on Linux, a
  launchd agent on macOS and a Startup entry on Windows. Rust 1.82 or newer is
  required to build from source. Transparent mode is an advanced opt-in path and
  normally needs administrator rights.
- **Known limits.** Cursor and GitHub Copilot subscription traffic often goes to
  certificate-pinned endpoints and is not interceptable by a local CA; use
  `tokpress wrap cursor` for copy-paste settings, Cursor's OpenAI base-URL
  override where available, or a custom OpenAI-compatible endpoint. Transparent
  mode skips pinned hosts and advertises HTTP/1.1 only, so HTTP/2-only clients
  need `serve`/`wrap` instead. Gemini function responses have no tool-call IDs,
  so read dedup only applies when a tool name maps to one unambiguous file path.
  Token counts use the documented heuristic, not an
  exact model tokenizer. `trim` and `count` cap stdin at 16 MiB, and the proxy
  caps request bodies at 16 MiB by default. Conversation pruning and read dedup
  are opt-in because they can reduce a provider prompt-cache hit.

Status: M1 (CLI filter), M2 (OpenAI-compatible proxy), M3 (Anthropic-compatible proxy), M4
(conversation pruning + repeated-read dedup), M5 (cache-friendly ordering), M6 (stats, config
docs, client usage, measured benchmark), M7 (one-command setup, doctor, uninstall), M7b
(session wrap/unwrap), M8 (packaging and install methods), M9 (`VERSION.md` + release workflow),
M10 (optional transparent mode), M11 (deep audit and production readiness), M12
(container build/pull/push logs), M13 (provider usage accounting), M14 (configurable divisor and
`calibrate`), M15 (per-provider/model profiles), M16 (optional exact tokenizer command), M17
(optional Python SDK), M18 (native Google Gemini API support), M19 (Gemini layer-2
pruning and read dedup), M20 (TypeScript/ESLint/Ruff/mypy diagnostics), M21
(Gradle/Maven/sbt build logs), M22 (Terraform/OpenTofu logs), M23 (kubectl
rollout/apply/describe/port-forward logs), M24 (CMake/Ninja/MSVC native
build logs), M25 (Vite/webpack/Next.js/Rollup/Astro/Nuxt/Parcel frontend build
logs), M26 (Bundler/RSpec/RuboCop/Rake Ruby toolchain logs) and M27 (SwiftPM/Xcode build and
test logs) complete. Layer 1
additionally handles pytest, `go test`,
Jest/Vitest reports (the `test` compressor), grep/ripgrep result lists (the `search`
compressor), npm/pip/Yarn/pnpm install logs (the `install` compressor),
Docker/BuildKit/Compose/Podman build and image-transfer logs (the `container` compressor),
Gradle/Maven/sbt build logs (the `build` compressor),
CMake/Ninja/Meson/MSVC native build logs (the `native` compressor),
Terraform/OpenTofu init/plan/apply logs (the `terraform` compressor),
kubectl rollout/apply/describe/port-forward logs (the `kubernetes` compressor),
Vite/webpack/Next.js/Rollup/Astro/Nuxt/Parcel build logs (the `frontend` compressor),
Bundler/RSpec/RuboCop/Rake tool output (the `ruby` compressor),
SwiftPM/xcodebuild/XCTest output (the `swift` compressor)
and TypeScript/ESLint/Ruff/mypy diagnostics (the `diagnostics` compressor),
with the savings measured in the table above.

License: Apache-2.0.
