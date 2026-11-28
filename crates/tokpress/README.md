<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/foisalislambd/tokpress/main/assets/logo-wordmark-dark.png">
    <img src="https://raw.githubusercontent.com/foisalislambd/tokpress/main/assets/logo-wordmark.png" alt="tokpress" width="400">
  </picture>
</p>

# tokpress (Rust crate)

`tokpress` is a lightweight token-compression library, CLI and local proxy for
OpenAI- and Anthropic-compatible LLM APIs. It is written from scratch in Rust
and has a small dependency tree.

Install the command-line tool:

```sh
cargo install tokpress
tokpress setup
```

Use the library:

```rust
use tokpress::compress::{compress, Kind, Options};
use tokpress::tokens;

let raw = "running 1 test\n\
           test tests::it_works ... ok\n\
           test result: ok. 1 passed; 0 failed; 0 ignored\n";

let outcome = compress(raw, &Options::default());
assert_eq!(outcome.kind, Kind::Cargo);
assert!(outcome.trimmed);

let before = tokens::estimate(raw);
let after = tokens::estimate(&outcome.text);
assert!(after < before);
```

Public modules:

* `compress` — layer-1 tool-output compressors and auto-detection.
* `tokens` — the documented token estimator.
* `tokenizer` — optional bridge to a local exact-tokenizer command.
* `config` — optional TOML configuration.
* `proxy` — the local HTTP proxy and request pruning.
* `stats` — the local savings store.
* `setup` / `wrap` — installation and session helpers used by the CLI.

The full README, configuration reference, measured savings and setup methods
live at <https://github.com/foisalislambd/tokpress#readme>.

License: Apache-2.0.
