<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/foisalislambd/tokpress/main/assets/logo-wordmark-dark.png">
    <img src="https://raw.githubusercontent.com/foisalislambd/tokpress/main/assets/logo-wordmark.png" alt="tokpress" width="400">
  </picture>
</p>

# tokpress Python SDK

A thin, dependency-free Python wrapper around the `tokpress` binary. It drives
the same `trim` / `count` filters and the same local OpenAI/Anthropic-compatible
proxy as the CLI, so there is only one compressor implementation to trust.

The SDK does **not** bundle the binary. Install tokpress first with
`npm install -g tokpress`, `cargo install tokpress`, Homebrew, or a release
installer. The SDK finds `tokpress` on `PATH`, uses `TOKPRESS_BIN` if set, or
falls back to `target/debug/tokpress` / `target/release/tokpress` in a source
checkout.

## Install the SDK

From a checkout:

```sh
pip install ./python
```

When the package is published, `pip install tokpress-sdk` is the equivalent.
Python 3.9 or newer is required. There are no runtime dependencies.

## Run a proxy for one block

```python
from tokpress import Tokpress

with Tokpress().serve(upstream="https://api.openai.com", args=["--record"]) as proxy:
    print(proxy.openai_base_url)      # http://127.0.0.1:<port>/v1
    print(proxy.anthropic_base_url)   # http://127.0.0.1:<port>
    # Pass proxy.openai_base_url to an OpenAI client, or proxy.anthropic_base_url
    # to an Anthropic client. Keys stay in the client and are forwarded untouched.
```

`listen="127.0.0.1:0"` asks the OS for a free port; read the real address from
`proxy.base_url`. A proxy started by the SDK is stopped when the `with` block
exits. Use `Tokpress.attach(url)` to talk to a proxy that is already running;
attached sessions never stop it.

Send a request through the proxy without an SDK dependency:

```python
from tokpress import Tokpress

with Tokpress().serve(upstream="https://api.openai.com") as proxy:
    response = proxy.post_json(
        "/v1/chat/completions",
        {
            "model": "gpt-4o-mini",
            "messages": [{"role": "user", "content": "hello"}],
        },
        headers={"Authorization": "Bearer $OPENAI_API_KEY"},
    )
    print(response.status, response.json())
```

Tool/function results are compressed by the proxy. Errors, failing test names,
panic messages and `file:line` locations are preserved.

## Compress or count text directly

```python
from tokpress import Tokpress

sdk = Tokpress()

compressed = sdk.trim("running 2 tests\ntest a ... ok\ntest b ... ok\n")
tokens = sdk.count(compressed)
details = sdk.count_details(compressed)  # full `count --json` object
print(sdk.version())
```

`trim(..., kind="cargo")` forces a compressor; `trim(..., strip_ansi=False)`
keeps escape sequences. `trim_bytes` is the byte-preserving variant.

## Base-URL variables

`tokpress.environment()` returns the same variables that `tokpress setup`
writes, without changing the current process:

```python
from tokpress import environment

for name, value in environment("127.0.0.1:8787").items():
    print(f"{name}={value}")
```

## Configuration and isolation

```python
Tokpress(config=False)          # pass --no-config (reproducible tests/scripts)
Tokpress(config="tokpress.toml")  # pass --config <path>
Tokpress(env={"TOKPRESS_CHARS_PER_TOKEN": "3"})
Tokpress(binary="/opt/tokpress/bin/tokpress")
```

## Security notes

* The SDK never logs request headers, bodies or environment variables.
* `ProxySession.logs` is the proxy's own stderr, which never contains API keys.
* The proxy forwards credentials unchanged; the local stats store contains only
  sizes, labels and counts.
* All SDK test traffic uses loopback mock servers; no real LLM is called.

License: Apache-2.0.
