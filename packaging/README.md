# Packaging and release layout

This directory is the single source of truth for release targets. Binaries are
built by the M9 GitHub Actions matrix and attached to GitHub Releases; **no
binary is ever committed to git**.

## Targets

| Target triple | OS | Arch | npm package |
| --- | --- | --- | --- |
| `x86_64-unknown-linux-gnu` | Linux | x64 | `tokpress-linux-x64` |
| `aarch64-unknown-linux-gnu` | Linux | arm64 | `tokpress-linux-arm64` |
| `x86_64-apple-darwin` | macOS | x64 | `tokpress-darwin-x64` |
| `aarch64-apple-darwin` | macOS | arm64 | `tokpress-darwin-arm64` |
| `x86_64-pc-windows-msvc` | Windows | x64 | `tokpress-win32-x64` |
| `aarch64-pc-windows-msvc` | Windows | arm64 | `tokpress-win32-arm64` |

`packaging/targets.json` is read by `scripts/pack-npm.sh`, the install scripts
and the packaging tests.

## Asset names

For every target the release carries exactly two files:

```text
tokpress-<target>.tar.gz          # tokpress[-.exe], LICENSE, NOTICE, README.md
tokpress-<target>.tar.gz.sha256   # "<sha256>  tokpress-<target>.tar.gz"
```

Names are unversioned so GitHub's
`https://github.com/foisalislambd/tokpress/releases/latest/download/<asset>` URL
stays valid. The version lives in the release tag and in the archive contents.

Build and package one target locally:

```sh
scripts/package-release.sh --target x86_64-unknown-linux-gnu
# or package an already-built binary:
scripts/package-release.sh --target x86_64-apple-darwin --bin target/release/tokpress
```

Output goes to `dist/`, which is gitignored.

## Install scripts

* `scripts/install.sh` — Linux/macOS. Detects `uname`, downloads the matching
  archive, requires the SHA-256 checksum by default, installs to
  `$HOME/.local/bin` (or `--dir`), and prints the `tokpress setup` next step.
* `scripts/install.ps1` — Windows. Detects `RuntimeInformation.OSArchitecture`,
  verifies `Get-FileHash`, unpacks with the built-in `tar`, installs to
  `%LOCALAPPDATA%\tokpress\bin` and adds that directory to the user PATH.

Both accept version, mirror, target and no-verify overrides through flags and
`TOKPRESS_*` environment variables, and both are tested against a loopback
mock release server (Unix shell path) or content assertions (PowerShell path).

## npm packages

`npm/tokpress` is the thin launcher; `npm/platforms/<package>` are the
per-platform optional dependencies. In git the platform packages contain only
`package.json` and `index.js`; `bin/tokpress[.exe]` is filled from release
archives at publish time:

```sh
scripts/pack-npm.sh --release-dir dist --pack
# then publish platform packages first, then npm/tokpress (the script prints
# the exact commands)
```

The launcher forwards stdin/stdout/stderr, arguments and the exit code, and
never reads credentials. It falls back to `target/release/tokpress` for
contributors running it from a checkout.

## Homebrew

`Formula/tokpress.rb` builds the tagged source release with Homebrew's Rust
toolchain. Update it at release time:

```sh
scripts/update-homebrew.sh --version 0.1.0
```

## cargo

```sh
cargo install tokpress
```

The crate is publishable: `crates/tokpress/Cargo.toml` carries the description,
license, repository, readme, keywords, categories and `rust-version`. The M9
workflow runs `cargo publish` only when `CARGO_REGISTRY_TOKEN` is present.

## Release checklist for M9

1. Bump the crate version, `npm/tokpress/package.json`, every platform
   package, `optionalDependencies`, and `VERSION.md`.
2. Run `scripts/update-homebrew.sh --version <X.Y.Z>`.
3. Build and package all six targets with `scripts/package-release.sh`.
4. Collect the `.sha256` files, create the `vX.Y.Z` tag and GitHub Release.
5. `scripts/pack-npm.sh --release-dir <assets>` then publish npm and crates.io
   only if their tokens are configured.
6. Never commit `dist/`, binaries, npm tarballs or generated `LICENSE` copies
   under `npm/`.
