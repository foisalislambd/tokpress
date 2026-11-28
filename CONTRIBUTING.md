# Contributing to tokpress

Thank you for considering a contribution. By participating you agree to the
[Code of Conduct](CODE_OF_CONDUCT.md).

## What to work on

Bug reports and pull requests are welcome. Please search existing
[issues](https://github.com/foisalislambd/tokpress/issues) and
[pull requests](https://github.com/foisalislambd/tokpress/pulls) first.

- For a security vulnerability, follow [SECURITY.md](SECURITY.md). Do not file a
  public issue.
- For a usage question, check the [README](README.md) and the documents under
  [`docs/`](docs/) first.
- New compressors should come with fixtures under
  `crates/tokpress/tests/fixtures`, tests that prove diagnostics survive, and a
  row in the fixture benchmark (`cargo run --release --example bench`).

## Development setup

You need Rust 1.88 or newer, Python 3.9+, `curl` and a POSIX shell. Node.js 18+
is only required for the npm launcher tests.

```sh
git clone https://github.com/foisalislambd/tokpress
cd tokpress
sh scripts/test-all.sh
```

`scripts/test-all.sh` is the same gate CI runs: `cargo fmt --all --check`,
`clippy` with `-D warnings`, a workspace build and tests, the Python SDK tests
and an end-to-end loopback check of the proxy plus `setup` / `doctor` /
`uninstall`.

Useful individual commands:

```sh
cargo test --workspace
python3 -m unittest discover -s python/tests
node --test npm/tokpress/test/platform.test.js
cargo run --release --example bench
```

## Pull requests

1. Fork the repository (or push a branch, if you have write access) and open a
   pull request against `main`.
2. Keep the change focused. Do not mix an unrelated refactor with a bug fix.
3. Add or update tests for the behaviour you change.
4. Do not weaken, ignore or delete existing tests.
5. All network in tests must be loopback. Never call a real LLM endpoint or use
   a real API key in a test, example, fixture or log.
6. Never commit secrets, binaries, or files larger than 1 MB.
7. Dependencies must be Apache-2.0 compatible (MIT, Apache-2.0, BSD, ISC).
   GPL, LGPL and AGPL are not allowed.
8. Please do not edit `LICENSE` or `NOTICE` unless a maintainer asked you to.

Commits on `main` are made through a reviewed pull request (no direct pushes,
no force-pushes). CI must be green.

## Reporting bugs

Use the bug report issue template and include `tokpress --version`, the command
you ran, the relevant output (redact keys and tokens) and, when you can, a
short input that reproduces the problem.

## License

tokpress is licensed under the [Apache License 2.0](LICENSE). Contributions
are accepted under the same license.
