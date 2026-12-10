<p align="center">
  <a href="../README.md">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="../assets/logo-wordmark-dark.png">
      <img src="../assets/logo-wordmark.png" alt="tokpress" width="320">
    </picture>
  </a>
</p>

# Architecture, testing and release process

Back to the [README](../README.md).

## Architecture

tokpress is one Rust crate (`crates/tokpress`, library plus binary) with a small
dependency tree: `serde_json`, `tiny_http`, `ureq` (rustls), and `rcgen`, `rustls`
and `pem` for transparent mode. All compression logic is original code.

```text
crates/tokpress/src
├── compress/        Layer 1: tool-output compressors
│   ├── mod.rs         detect() + compress(), Kind, Options, never-grow guard
│   ├── cargo.rs test.rs search.rs install.rs container.rs build.rs native.rs
│   ├── terraform.rs kubernetes.rs frontend.rs ruby.rs swift.rs diagnostics.rs
│   └── diff.rs stacktrace.rs json.rs log.rs ansi.rs util.rs
├── proxy/           Local HTTP proxy
│   ├── server.rs      listener, routing, streaming pass-through, /health
│   ├── openai.rs anthropic.rs gemini.rs   request-body rewriting per API shape
│   ├── prune.rs       Layer 2: stale-result stubs and repeated-read dedup
│   ├── cache.rs       Layer 3: cache-boundary and prefix protection
│   ├── usage.rs       passive provider-usage extraction (incl. SSE)
│   └── body.rs        JSON body helpers
├── setup/           setup / install / doctor / uninstall (service, env, tool configs)
├── transparent/     opt-in local CA, hosts redirect, TLS listener, rollback state
├── wrap.rs          session-scoped wrap / unwrap
├── stats.rs         JSONL store, filters, CSV export, usage aggregation
├── tokens.rs        documented heuristic estimator and profiles
├── tokenizer.rs     optional exact tokenizer command for `count`
├── config.rs        TOML config (file < env < CLI), unknown keys are errors
└── cli.rs           the complete command-line interface
```

Request flow in proxy mode:

1. A client sends an OpenAI, Anthropic or Gemini request to tokpress.
2. The route table picks the upstream; the prefix (`/openai`, `/gemini`, ...) is stripped.
3. Layer 2 (opt-in) prunes stale tool results and deduplicates repeated reads.
4. Layer 1 compresses tool-result text through `compress()`.
5. Layer 3 leaves the protected prefix (up to the last `cache_control` marker, plus `--protect-prefix-messages`) byte-identical.
6. The body is forwarded with the client's own headers. If nothing shrank, or the JSON is invalid or unsupported, the original bytes are forwarded.
7. The response (including streams) is passed through unchanged; usage is read passively and recorded when measuring.

Design rules that the tests enforce: compression never grows the output, errors
and `file:line` locations survive, credentials are forwarded but never logged or
stored, and every lossy step has an opt-out.

Other top-level directories:

| Path | Purpose |
| --- | --- |
| `npm/` | `tokpress` launcher package and six per-platform packages |
| `python/` | dependency-free Python SDK (`tokpress-sdk`) and its tests |
| `packaging/` | release target table, asset names, release notes (`targets.json`) |
| `scripts/` | `test-all.sh`, install scripts, `version.sh`, `pack-npm.sh`, `package-release.sh`, `update-homebrew.sh`, `publish-github-npm.sh`, `publish-ghcr.sh`, `publish-npmjs.sh` |
| `Formula/` | Homebrew formula (builds the tagged source) |
| `.github/workflows/release.yml` | checks, release builds, tag, GitHub release, GitHub Packages, npmjs Trusted Publishing |
| `.github/workflows/packages.yml` | `workflow_dispatch` publish of GitHub Packages for an existing tag |
| `Dockerfile` | GHCR image, built from the Linux release binaries |

## Testing

Requirements: Rust 1.88+, Python 3.9+, `curl`, and a POSIX shell. Node.js 18+ is
only needed for the npm launcher test. All network traffic in tests is loopback.

```sh
sh scripts/test-all.sh        # the full gate, same as CI
```

The script runs, in order:

1. `cargo fmt --all --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo build --workspace`
4. `cargo test --workspace`
5. the Python SDK tests (`python3 -m unittest discover -s python/tests`)
6. an end-to-end check: a loopback mock upstream plus `tokpress serve`, proving
   that a cargo tool result is compressed while its errors survive, that invalid
   JSON and credentials are forwarded untouched, and that `setup` → `doctor` →
   `uninstall` round-trips a disposable prefix byte for byte.

Individual pieces:

```sh
cargo test --workspace                       # 623 Rust tests
python3 -m unittest discover -s python/tests # 16 Python SDK tests
node --test npm/tokpress/test/platform.test.js   # 3 npm launcher tests
cargo run --release --example bench          # fixture savings table
```

Rust test breakdown at the final commit: 448 unit tests, plus integration suites
`cli` (66), `proxy` (43), `packaging` (20), `release` (11), `wrap` (11),
`setup` (8), `transparent` (5), `bench` (2), `smoke` (1) and 1 doc-test.

## Contributing notes

* Keep `cargo fmt`, clippy with `-D warnings`, build and tests green.
* Use loopback mock servers only; never call real LLM endpoints or use real keys in tests.
* Keep files under 1 MB and never commit binaries.
* New compressors need fixtures under `crates/tokpress/tests/fixtures`, tests that
  assert diagnostics survive, and a row in the bench table.
* Dependencies must be Apache-2.0 compatible (MIT, Apache-2.0, BSD, ISC); GPL, LGPL and AGPL are not allowed.
* `AGENTS.md` holds the project rules; do not edit `LICENSE` or `NOTICE` without approval.

## Release process

`VERSION.md` at the repository root is the single source of truth for the
release version (first non-empty, non-comment line, plain `X.Y.Z`).

1. Bump `VERSION.md`.
2. Keep every copy in sync: the workspace crate version, `npm/tokpress/package.json`,
   the six `npm/platforms/*/package.json` files and the `optionalDependencies`,
   `python/pyproject.toml`, `python/tokpress/__init__.py` and `Formula/tokpress.rb`
   (`scripts/update-homebrew.sh --version X.Y.Z` updates the formula). The
   `release` integration test fails when they drift.
3. Merge to `main`.
4. `.github/workflows/release.yml` runs on every push to `main`:
   * the `version` job compares `VERSION.md` with the greatest existing `vX.Y.Z` tag using `scripts/version.sh` (real semver ordering);
   * the `check` job runs `scripts/test-all.sh`;
   * only when the version is strictly newer **and** the checks pass, `build` creates archives for six targets (Linux, macOS, Windows × x64, arm64) and `publish` tags `vX.Y.Z`, creates the GitHub release with archives, `.sha256` files and `SHA256SUMS`, publishes the scoped npm package and GHCR image to GitHub Packages with `GITHUB_TOKEN`, publishes npmjs with npm Trusted Publishing (OIDC, no `NPM_TOKEN`), and publishes to crates.io only when the `CARGO_REGISTRY_TOKEN` secret exists.
   * To publish GitHub Packages for an already-released tag without moving the tag or recreating the release, run `.github/workflows/packages.yml` with `workflow_dispatch`. npmjs publishing stays in `release.yml`: a GitHub Release created with `GITHUB_TOKEN` does not start another workflow.
5. No tag is created when the version did not increase, so ordinary merges do not release.

Details of the asset names, targets and npm layout are in [`packaging/README.md`](../packaging/README.md).
