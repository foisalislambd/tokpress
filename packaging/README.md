<p align="center">
  <a href="../README.md">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="../assets/logo-wordmark-dark.png">
      <img src="../assets/logo-wordmark.png" alt="tokpress" width="320">
    </picture>
  </a>
</p>

# Packaging and release layout

This directory is the single source of truth for release targets. Binaries are
built by the GitHub Actions release matrix and attached to GitHub Releases; **no
binary is ever committed to git**.

The release version lives in [`../VERSION.md`](../VERSION.md). Its first
non-empty, non-comment line is the semver value; `scripts/version.sh` reads and
validates it. `VERSION.md` is the single source of truth: keep the workspace
crate version, the npm packages (`npm/tokpress`, every
`npm/platforms/tokpress-*` package and their `optionalDependencies`), the
Python SDK (`python/pyproject.toml` and `python/tokpress/__init__.py`) and
`Formula/tokpress.rb` in sync with it. `crates/tokpress/tests/release.rs`
enforces that sync and tests the release policy.

## Targets

| Target triple | OS | Arch | npm package |
| --- | --- | --- | --- |
| `x86_64-unknown-linux-gnu` | Linux | x64 | `tokpress-linux-x64` |
| `aarch64-unknown-linux-gnu` | Linux | arm64 | `tokpress-linux-arm64` |
| `x86_64-apple-darwin` | macOS | x64 | `tokpress-darwin-x64` |
| `aarch64-apple-darwin` | macOS | arm64 | `tokpress-darwin-arm64` |
| `x86_64-pc-windows-msvc` | Windows | x64 | `@tokpress/win32-x64` |
| `aarch64-pc-windows-msvc` | Windows | arm64 | `@tokpress/win32-arm64` |

`packaging/targets.json` is read by `scripts/pack-npm.sh`, the install scripts
and the packaging tests.

## Asset names

For every target the release carries two files, plus one aggregated
`SHA256SUMS` covering all of them:

```text
tokpress-<target>.tar.gz          # tokpress[-.exe], LICENSE, NOTICE, README.md
tokpress-<target>.tar.gz.sha256   # "<sha256>  tokpress-<target>.tar.gz"
SHA256SUMS                        # all six checksum lines, for `sha256sum -c`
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
# Fill binaries from the six release archives, then publish to npmjs
# (platform packages first, then the launcher). Re-running skips versions
# that are already on the registry.
scripts/publish-npmjs.sh --release-dir dist --version 1.0.0
```

`scripts/pack-npm.sh --release-dir dist --pack` only stages and tars, which is
useful for inspection. CI publishes through `scripts/publish-npmjs.sh` from
`.github/workflows/release.yml`.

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
license, repository, readme, keywords, categories and `rust-version`. The release
workflow runs `cargo publish` only when `CARGO_REGISTRY_TOKEN` is present.

## Release workflow

`.github/workflows/release.yml` runs on every push to `main` (and can be
triggered manually). It is intentionally gated by a tested version policy:

1. The `version` job reads `VERSION.md` with `scripts/version.sh read`, finds
   the greatest existing `vX.Y.Z` tag with `scripts/version.sh latest`, and asks
   `scripts/version.sh decide` whether the version is **strictly greater**.
   Same, lower or malformed versions never release; the workflow still succeeds
   for same/lower.
2. The `check` job always runs `cargo fmt --all --check`,
   `cargo clippy --workspace --all-targets -- -D warnings` and
   `cargo test --workspace`.
3. When the version increased, the `build` job builds and packages all six
   targets from `packaging/targets.json`, and the `release` job runs only when
   both `check` and every matrix build passed.
4. The `release` job creates and pushes tag `vX.Y.Z`, then creates the GitHub
   Release with the six archives, their `.sha256` files and an aggregated
   `SHA256SUMS`. Re-running the job is safe: an existing tag/release is reused
   and assets are re-uploaded with `--clobber`.

### Optional crates.io secret

crates.io publishing never blocks a release. Add the repository secret
`CARGO_REGISTRY_TOKEN` to enable `cargo publish --locked --package tokpress`;
when it is absent that step is skipped. The token is never echoed. Never
commit tokens or `.npmrc` files.

| Secret | Publishes |
| --- | --- |
| `CARGO_REGISTRY_TOKEN` | `cargo publish --locked --package tokpress` |

### npmjs.com (Trusted Publishing, no token)

The public npmjs packages are the names that already live in `npm/`. Linux and
macOS stay unscoped. Windows uses the `@tokpress` scope because npm's spam
filter blocks the unscoped `tokpress-win32-*` names:

| Package | Role |
| --- | --- |
| `tokpress` | launcher (`npm install -g tokpress`) |
| `tokpress-linux-x64` | Linux x64 binary |
| `tokpress-linux-arm64` | Linux arm64 binary |
| `tokpress-darwin-x64` | macOS Intel binary |
| `tokpress-darwin-arm64` | macOS Apple Silicon binary |
| `@tokpress/win32-x64` | Windows x64 binary |
| `@tokpress/win32-arm64` | Windows arm64 binary |

The launcher's `optionalDependencies` use these names, so an
`npm install -g tokpress` from the public registry pulls only the matching
platform package. In-repo folders stay `npm/platforms/tokpress-<os>-<arch>`.
GitHub Packages uses a temporary `@foisalislambd/` rewrite of the same tree
(`@tokpress/win32-x64` becomes `@foisalislambd/tokpress-win32-x64`).

Publishing to npmjs happens only in `.github/workflows/release.yml`, via
[npm Trusted Publishing](https://docs.npmjs.com/trusted-publishers/) (OIDC).
There is no `NPM_TOKEN`. The release job grants `id-token: write` (and keeps
`contents: write` and `packages: write`), uses Node 24 with
`registry-url: https://registry.npmjs.org`, upgrades npm to the latest release
(11.5.1 or newer is required), and runs `scripts/publish-npmjs.sh`. Platform
packages are published first, then the launcher. A name@version that is already
on npmjs is skipped, so retries are safe. Provenance is attached automatically
when the job runs in GitHub Actions. Do not pass `--provenance`.

A GitHub Release created with `GITHUB_TOKEN` does not start another workflow,
so npmjs publishing stays in `release.yml`. `packages.yml` only backfills
GitHub Packages / GHCR via `workflow_dispatch`. Each npmjs package's Trusted
Publisher must therefore name this filename exactly:

- Organization or user: `foisalislambd`
- Repository: `tokpress`
- Workflow filename: `release.yml`
- Environment name: leave blank (no GitHub Environment is used)
- Allowed actions: enable **Allow `npm publish`**. New Trusted Publisher
  entries default to staged publishing only; this workflow calls `npm publish`
  directly.

Trusted Publishing cannot create a brand-new package. A maintainer publishes
the first version of each of the seven packages from their own computer
(after `npm login`) with:

```sh
mkdir -p dist
gh release download v1.0.0 --repo foisalislambd/tokpress --dir dist \
  --pattern 'tokpress-*.tar.gz'
gh release download v1.0.0 --repo foisalislambd/tokpress --dir dist \
  --pattern 'tokpress-*.tar.gz.sha256'
gh release download v1.0.0 --repo foisalislambd/tokpress --dir dist \
  --pattern 'SHA256SUMS'
(cd dist && sha256sum -c --ignore-missing SHA256SUMS)
sh scripts/publish-npmjs.sh --release-dir dist --version 1.0.0
```

Then add the Trusted Publisher settings above on every package at
`https://www.npmjs.com/package/<name>/access`. Later versions publish
automatically from `release.yml` when `VERSION.md` is strictly newer than the
latest tag. Merging this documentation does not itself publish.

### GitHub Packages (no extra secret)

After the GitHub Release exists, the same `release` job publishes:

- the scoped npm package `@foisalislambd/tokpress` and the six scoped platform
  packages (`@foisalislambd/tokpress-linux-x64`, and the other `os`/`cpu`
  variants, including `@foisalislambd/tokpress-win32-x64`) to
  `https://npm.pkg.github.com`;
- the container image `ghcr.io/foisalislambd/tokpress` tagged `<version>` and
  `latest`, for `linux/amd64` and `linux/arm64`.

These steps use `GITHUB_TOKEN` with `permissions: packages: write`. They do not
need `NPM_TOKEN` or any other new secret. Linux and macOS names in git are
unscoped; Windows packages are `@tokpress/win32-*`. `scripts/publish-github-npm.sh`
rewrites every name to `@foisalislambd/<folder>` on a temporary copy.

Packages from a public repository may still be private until a repository admin
makes them public under the repository's Packages settings.

To publish GitHub Packages for an already-released tag (for example v1.0.0)
**without** moving the tag or recreating the GitHub Release, run
`.github/workflows/packages.yml` via `workflow_dispatch` and pass the tag.
That workflow does not publish to npmjs.
`scripts/publish-ghcr.sh` builds the image from the Linux archives using the
root `Dockerfile` (OCI labels for source, license and description).

Cargo and PyPI are not published to GitHub Packages; they stay as release
assets and (when their tokens exist) crates.io / PyPI.

## Release checklist

1. Bump the workspace version in `Cargo.toml`, every npm package version and
   `optionalDependencies`, `python/pyproject.toml`, the Python
   `__version__`, `Formula/tokpress.rb` and `VERSION.md`.
2. Run `scripts/update-homebrew.sh --version <X.Y.Z>` to rewrite the formula
   version and tag.
3. Locally verify `sh scripts/version.sh read` and `sh scripts/version.sh decide
   <X.Y.Z> <latest-tag>`; commit and push to `main`.
4. The release workflow builds the six targets, creates `vX.Y.Z`, attaches the
   archives/checksums, publishes GitHub Packages (npm + GHCR) with
   `GITHUB_TOKEN`, publishes npmjs from `release.yml` with Trusted Publishing,
   and publishes to crates.io only if `CARGO_REGISTRY_TOKEN` exists.
5. Never commit `dist/`, binaries, npm tarballs or generated `LICENSE` copies
   under `npm/`.
