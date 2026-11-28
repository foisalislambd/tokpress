<p align="center">
  <a href="../README.md">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="../assets/logo-wordmark-dark.png">
      <img src="../assets/logo-wordmark.png" alt="tokpress" width="320">
    </picture>
  </a>
</p>

# Rust library and Python SDK

Back to the [README](../README.md).

## Library / Rust crate API

The same compression pipeline is available as a library:

```toml
[dependencies]
tokpress = { git = "https://github.com/foisalislambd/tokpress", tag = "v1.0.0" }  # not on crates.io yet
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
`tokpress setup`. See [python/README.md](../python/README.md) for configuration,
`trim_bytes`, and the security notes.
