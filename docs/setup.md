<p align="center">
  <a href="../README.md">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="../assets/logo-wordmark-dark.png">
      <img src="../assets/logo-wordmark.png" alt="tokpress" width="320">
    </picture>
  </a>
</p>

# Setup, wrap, install and transparent mode

How to connect tools to tokpress, easiest first. Back to the [README](../README.md).

## One-command setup

Get the binary once. The quickest working way is a release archive from the
[releases page](https://github.com/foisalislambd/tokpress/releases) (see
[Install](../README.md#install)); the npm package is not published yet, so the
npm one-liner below is shown for when it is:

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

This is the quick start in the [README](../README.md#quick-start):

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
needs no service; see [Local HTTP proxy](proxy.md)
and [Use with opencode, Cursor and scripts](proxy.md#use-with-opencode-cursor-and-scripts).

### 5. Library / SDK APIs

Use the same compressors and proxy in-process from Rust, or drive the installed
binary from Python:

```toml
# Rust
[dependencies]
tokpress = { git = "https://github.com/foisalislambd/tokpress", tag = "v1.0.0" }
```

```python
# Python (the tokpress binary must be installed first)
from tokpress import Tokpress

with Tokpress().serve(upstream="https://api.openai.com") as proxy:
    print(proxy.openai_base_url)   # http://127.0.0.1:<port>/v1
```

See [Library / Rust crate API](library.md) and
[Python SDK](library.md#python-sdk) for runnable examples and the public modules.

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

See [compressors](compressors.md) for every kind and opt-out flag.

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
