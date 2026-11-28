# Changelog

All notable changes to tokpress are recorded here. The release version lives in
[`VERSION.md`](VERSION.md); format follows [Keep a Changelog](https://keepachangelog.com/).

## [0.0.1] - 2026-11-28 (development complete, first release pending)

First feature-complete version. Milestones M0–M27 are done (see [ROADMAP.md](ROADMAP.md)).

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

### Documentation
- Rewritten README and a `docs/` reference (setup, compressors, proxy, measuring,
  configuration, library, benchmarks, development, production readiness).

### Known issues
- `.github/workflows/release.yml` was rejected by GitHub as an invalid workflow file ("workflow file issue"; most likely
  `secrets` used in a step-level `if:`), so no release has been cut yet.
