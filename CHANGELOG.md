# Changelog

All notable changes to tokpress are recorded here. The release version lives in
[`VERSION.md`](VERSION.md); format follows [Keep a Changelog](https://keepachangelog.com/).

## [Unreleased]

### Packaging
- GitHub Packages: scoped npm package `@foisalislambd/tokpress` (and scoped platform
  packages) on `npm.pkg.github.com`, and `ghcr.io/foisalislambd/tokpress` tagged
  `<version>` and `latest` (linux/amd64, linux/arm64). Published with `GITHUB_TOKEN`
  on each release. `.github/workflows/packages.yml` can backfill an existing tag
  without moving it or recreating the GitHub Release.
- npmjs.com: `tokpress` launcher, four unscoped linux/darwin packages, and
  `@tokpress/win32-x64` / `@tokpress/win32-arm64`, published from
  `.github/workflows/release.yml` with npm Trusted Publishing (OIDC, no
  `NPM_TOKEN`). Already-published versions are skipped. The first version of each
  package is published once from a maintainer machine; later versions publish
  automatically. `packages.yml` stays a GitHub Packages / GHCR backfill
  (`workflow_dispatch` only), because a Release created with `GITHUB_TOKEN` does
  not start another workflow.

### Documentation
- Community files for a public project: contributing guide, Contributor Covenant 2.1,
  security policy (private GitHub advisories), issue and pull-request templates,
  Dependabot, CODEOWNERS, and README CI/release badges.
- Project logos and icons in [`assets/`](assets/) (wordmark, transparent wordmark, 512px icon,
  favicons, 1280×640 social preview), used in the README and docs.
- Refreshed every asset in [`assets/`](assets/) from the new stacked-layers icon: transparent
  512/192/180 icons, favicons, a navy wordmark plus a light dark-mode variant, and a 1280×640
  social preview with the one-line description. README and docs use `<picture>` with
  `prefers-color-scheme` to pick the wordmark.

## [1.0.0] - 2026-11-28 (first release)

First release; feature complete. Milestones M0–M27 are done (see [ROADMAP.md](ROADMAP.md)).

### Layer 1: tool-output compression (`tokpress trim`)
- Compressors for cargo, pytest / `go test` / Jest / Vitest, grep / ripgrep,
  npm / pip / Yarn / pnpm installs, Docker / BuildKit / Compose / Podman (M12),
  Gradle / Maven / sbt (M21), CMake / Ninja / Meson / MSVC (M24),
  Terraform / OpenTofu (M22), kubectl (M23), Vite / webpack / Next.js / Rollup /
  Astro / Nuxt / Parcel (M25), Bundler / RSpec / RuboCop / Rake (M26),
  SwiftPM / Xcode / XCTest (M27), TypeScript / ESLint / Ruff / mypy (M20),
  git diffs, JSON, Rust / Python / Go / JVM / Node.js / .NET stack traces,
  repeated lines and ANSI noise.
- Never-grow guarantee; errors, failing tests and `file:line` locations are kept.

### Layers 2 and 3, proxy and API support
- OpenAI-compatible (chat completions, Responses), Anthropic Messages (M2, M3)
  and native Google Gemini (M18) proxy with streaming pass-through.
- Opt-in conversation pruning and repeated-read dedup, including Gemini (M4, M19).
- Cache-friendly prompt prefixes and `cache_control` protection (M5).

### Measurement
- `tokpress stats` with filters, JSON and CSV export (M6).
- Provider-reported usage accounting (M13), `tokpress calibrate` and a
  configurable divisor (M14), per-provider/model profiles (M15), optional exact
  tokenizer command for `count` (M16).

### Setup and distribution
- `tokpress setup`, `doctor`, `install`, `uninstall`, `wrap` / `unwrap` (M7, M7b).
- Optional transparent mode with a local CA and clean rollback (M10).
- npm launcher with six platform packages, install scripts, Homebrew formula,
  `cargo install`, and release archives (M8).
- `VERSION.md`-gated release workflow (M9); deep audit and production checklist (M11).
- Dependency-free Python SDK (M17).

### Production hardening (final pass)
- Fixed `.github/workflows/release.yml` (`secrets` moved to job-level `env`), added `ci.yml`
  (fmt, clippy, tests, Python SDK, e2e, npm launcher test, build on the minimum Rust version),
  a `dry_run` dispatch input, and a smoke test of each natively runnable release binary.
- Proxy: cap on simultaneous requests (`503` + `Retry-After`), panic containment per request,
  poison-tolerant in-flight counter, warning when bound to a non-loopback address.
- Minimum supported Rust version corrected from 1.82 to 1.88: the committed `Cargo.lock`
  does not build on older toolchains, and CI now verifies 1.88.

### Release
- Version 1.0.0 (the 0.0.1 development version was never released). Prebuilt archives and
  `.sha256` files for Linux, macOS and Windows on x64 and arm64, plus an aggregated `SHA256SUMS`,
  are attached to the GitHub release.
- crates.io and npm packages are not published (no registry tokens are configured).

### Documentation
- Rewritten README and a `docs/` reference (setup, compressors, proxy, measuring,
  configuration, library, benchmarks, development, production readiness).

