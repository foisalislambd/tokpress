<p align="center">
  <a href="../README.md">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="../assets/logo-wordmark-dark.png">
      <img src="../assets/logo-wordmark.png" alt="tokpress" width="320">
    </picture>
  </a>
</p>

# Production readiness checklist

Back to the [README](../README.md).

Use this list before deploying tokpress or cutting a release:

- **Cargo gates.** `cargo fmt --all --check`, `cargo build --workspace`,
  `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`
  must all pass. `sh scripts/test-all.sh` runs them in that order.
- **End-to-end gate.** The same script starts a loopback mock upstream and
  `tokpress serve`, proves that a cargo tool result is compressed while its error
  and failing-test lines survive, proves that invalid JSON and credentials are
  forwarded untouched, and runs `setup` → `doctor` → `uninstall` against a
  disposable prefix with byte-for-byte rollback assertions. CI runs the script on
  every push to `main`.
- **Release workflow.** `VERSION.md` is the single source of truth. A push to
  `main` tags and releases only when the version is strictly greater than the
  latest `vX.Y.Z` tag and every check passes; the six platform archives,
  checksums and `SHA256SUMS` are attached to the GitHub release. The scoped npm
  package and the GHCR image are published to GitHub Packages with `GITHUB_TOKEN`.
  npmjs publishing uses npm Trusted Publishing (OIDC, no `NPM_TOKEN`) in `release.yml`
  for the launcher, the unscoped linux/darwin packages, and `@tokpress/win32-*`.
  crates.io publishing runs only when `CARGO_REGISTRY_TOKEN` exists, and tokens are never echoed.
- **Secret redaction.** API keys and `Authorization` headers are forwarded to the
  upstream untouched but never logged, stored in stats, written to configs or
  printed by `doctor`. The stats store contains only timestamps, labels, sizes
  and counts and is created as a private `0600` file on Unix. Tests use fake keys
  only and assert that no output contains them.
- **Resource limits and failure handling.** The proxy caps request bodies (16 MiB by
  default, `413` beyond it), caps simultaneous requests at 256 (extra requests get an
  immediate `503` with `Retry-After: 1`), uses a 10 s connect and 300 s response-header
  timeout upstream, passes upstream error statuses and bodies through unchanged, answers
  `502` when the upstream is unreachable, and contains a panic in one request handler so
  the proxy keeps serving. `trim` and `count` cap stdin at 16 MiB. Malformed config files,
  flags and environment values exit with a clear error (exit code 2) instead of panicking.
- **Safe defaults.** The proxy listens on `127.0.0.1:8787`. Binding a non-loopback address
  prints a warning at startup because the proxy has no authentication.
- **Rollback.** `tokpress uninstall` / `tokpress setup --undo` stop and remove only
  the service tokpress installed, remove the managed env file and profile block,
  and restore every changed tool config byte for byte. `tokpress unwrap <tool>` (or
  the next `wrap`) restores an interrupted session. `tokpress transparent disable`
  restores the hosts file and trust-store certificate exactly. A second uninstall
  is a harmless `nothing to remove`.
- **Supported platforms.** Linux, macOS and Windows on x64 and arm64 (prebuilt,
  npm, Cargo, Homebrew from source). `setup` uses a systemd user unit on Linux, a
  launchd agent on macOS and a Startup entry on Windows. Rust 1.88 or newer is
  required to build from source. Transparent mode is an advanced opt-in path and
  normally needs administrator rights.
- **Known limits.** Cursor and GitHub Copilot subscription traffic often goes to
  certificate-pinned endpoints and is not interceptable by a local CA; use
  `tokpress wrap cursor` for copy-paste settings, Cursor's OpenAI base-URL
  override where available, or a custom OpenAI-compatible endpoint. Transparent
  mode skips pinned hosts and advertises HTTP/1.1 only, so HTTP/2-only clients
  need `serve`/`wrap` instead. Gemini function responses have no tool-call IDs,
  so read dedup only applies when a tool name maps to one unambiguous file path.
  Token counts use the documented heuristic, not an
  exact model tokenizer. `trim` and `count` cap stdin at 16 MiB, and the proxy
  caps request bodies at 16 MiB by default. Conversation pruning and read dedup
  are opt-in because they can reduce a provider prompt-cache hit.
