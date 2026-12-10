<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/foisalislambd/tokpress/main/assets/logo-wordmark-dark.png">
    <img src="https://raw.githubusercontent.com/foisalislambd/tokpress/main/assets/logo-wordmark.png" alt="tokpress" width="400">
  </picture>
</p>

# tokpress (npm)

Thin npm launcher for [tokpress](https://github.com/foisalislambd/tokpress), a
lightweight token-compression proxy and CLI for OpenAI- and Anthropic-compatible
LLM APIs.

```sh
npm install -g tokpress
tokpress setup
```

The `tokpress` package contains only a small JavaScript launcher. The native
binary is supplied by one of these optional dependencies, selected by npm for
your OS and CPU:

| OS | x64 | arm64 |
| --- | --- | --- |
| Linux | `tokpress-linux-x64` | `tokpress-linux-arm64` |
| macOS | `tokpress-darwin-x64` | `tokpress-darwin-arm64` |
| Windows | `@tokpress/win32-x64` | `@tokpress/win32-arm64` |

If your platform has no prebuilt binary, install with `cargo install tokpress`.
No binary is committed to git; the packages are filled from GitHub Releases.

Usage is identical to the native binary:

```sh
tokpress --version
tokpress doctor
cargo test 2>&1 | tokpress trim
tokpress serve --listen 127.0.0.1:8787
```

The launcher forwards arguments, standard input/output/error and the exit code
unchanged, and never reads or prints API keys. See the
[main README](https://github.com/foisalislambd/tokpress#readme) for every setup
method, configuration and the measured savings table.

License: Apache-2.0.
