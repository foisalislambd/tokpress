# tokpress version

<!--
This file is the single source of truth for the tokpress release version.
The release workflow reads the first non-empty, non-comment line below and
compares it with the greatest existing `vX.Y.Z` tag. Keep the crate version,
the npm packages (`npm/tokpress`, `npm/platforms/*` and their
optionalDependencies), the Python SDK (`python/pyproject.toml` and
`python/tokpress/__init__.py`) and `Formula/tokpress.rb` in sync with this
value. The `crates/tokpress/tests/release.rs` test enforces the sync.
-->

0.0.1
