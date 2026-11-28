<p align="center">
  <a href="../README.md">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="../assets/logo-wordmark-dark.png">
      <img src="../assets/logo-wordmark.png" alt="tokpress" width="320">
    </picture>
  </a>
</p>

# Measured savings

Every number on this page was produced by running tokpress, not estimated by
hand. Token counts use the built-in heuristic (4 ASCII characters per token plus
one token per non-ASCII code point) unless stated otherwise; see
[Proxy and token estimates](proxy.md#cache-friendly-prompt-prefixes-layer-3).
Back to the [README](../README.md).

Measured on 2026-11-28 with a pre-1.0.0 release build (`main` at PR #41; the compressors are unchanged in 1.0.0).

## 1. Real logs through `tokpress trim`

Real tool output, piped through `tokpress trim` with default options. "Diagnostic
lines kept" counts the lines of the original that contain `error`, `FAILED`,
`panicked`, `Traceback`, `assertion` or a `.rs:LINE` location and appear
byte-for-byte in the output.

| Input | Detected kind | Tokens | Saved | Bytes | Diagnostic lines kept |
| --- | --- | ---: | ---: | ---: | ---: |
| `cargo test` of tokpress itself (613 tests, `--test-threads=1`) | cargo | 11,931 → 3,511 | **70.6%** | 47,723 → 14,044 | 51 / 51 |
| `cargo test` of an unrelated Rust service (all passing, many warnings) | cargo | 48,789 → 4,963 | **89.8%** | 195,154 → 19,852 | 33 / 33 |
| `cargo build` + `cargo test` workspace log of a large Rust project (reed, "red" build) | cargo | 90,322 → 51,451 | **43.0%** | 361,285 → 205,801 | 565 / 565 |
| Same project, later workspace test log | cargo | 44,948 → 28,899 | **35.7%** | 179,791 → 115,596 | 355 / 355 |
| Same project, single-scope test run | cargo | 17,934 → 17,932 | 0.0% | 71,735 → 71,727 | 250 / 250 |
| `cargo test` with one failing assertion (3 tests) | cargo | 176 → 174 | 1.1% | 702 → 695 | 5 / 5 |
| `cargo build` with a compile error (`cannot find value`) | cargo | 132 → 131 | 0.8% | 528 → 521 | 4 / 4 |
| `RUST_BACKTRACE=1 cargo test` panic (index out of bounds) | cargo | 523 → 215 | **58.9%** | 2,090 → 857 | see note |
| Python `JSONDecodeError` traceback through 3 frames | stacktrace | 176 → 107 | **39.2%** | 703 → 425 | 2 / 2 |
| `git diff HEAD~15 HEAD -- crates/tokpress/src` (316 KB source diff) | diff | 79,077 → 79,062 | 0.0% | 316,245 → 316,187 | 232 / 232 |

Notes:

* Small failing logs and raw source diffs have little redundancy, so tokpress
  leaves them almost untouched. It never makes output larger.
* Backtrace note: in the panic case the only "lost" lines are the eight
  `at /rustc/.../library/...` locations of standard-library frames, which are
  replaced by `[tokpress: N std frame(s) omitted]`. The panic message, the
  assertion text and every application frame (`src/lib.rs:5:81`,
  `src/lib.rs:5:21`) are kept.
* The Python traceback keeps the exception type and message and every
  application frame; two `json` standard-library frames are replaced by a counted marker.

## 2. Proxy mode, three provider shapes

`tokpress serve --record --stats` was pointed at a local mock upstream. One
request per API shape carried the 195 KB cargo log above as a tool result. The
mock confirmed that the request arrived with the credential header present and
the compressed body.

| Route | Tool output tokens | Request bytes |
| --- | ---: | ---: |
| OpenAI `/v1/chat/completions` (`role: tool`) | 49,335 → 5,095 (−89.7%) | 197,340 → 20,380 |
| Anthropic `/v1/messages` (`tool_result`) | 49,310 → 5,073 (−89.7%) | 197,239 → 20,290 |
| Gemini `/v1beta/models/gemini-2.5-pro:generateContent` (`functionResponse`) | 49,302 → 5,066 (−89.7%) | 197,206 → 20,261 |

`GET /health` answered `{"status":"ok","service":"tokpress"}` with HTTP 200. The
`provider usage` numbers in that run came from the mock server and are not a
measurement of any real model.

## 3. Fixture benchmark (reproducible)

`cargo run --release --example bench` runs the default `trim` pipeline over the
61 fixtures in `crates/tokpress/tests/fixtures` and prints this table. The
corpus includes inputs that layer 1 deliberately cannot shrink (`eslint`, `mypy`,
invalid JSON, a repeated-read file), so the total is not inflated.


| Fixture | Detected kind | Tokens | Saved | Bytes | Saved |
| --- | --- | ---: | ---: | ---: | ---: |
| `cargo_test_output.txt` | cargo | 455 → 349 | 23.3% | 1820 → 1395 | 23.4% |
| `cargo_test_embedded_diff.txt` | cargo | 464 → 408 | 12.1% | 1856 → 1629 | 12.2% |
| `pytest_output.txt` | test | 494 → 393 | 20.4% | 1974 → 1569 | 20.5% |
| `go_test_output.txt` | test | 117 → 80 | 31.6% | 468 → 317 | 32.3% |
| `jest_output.txt` | test | 277 → 158 | 43.0% | 1090 → 629 | 42.3% |
| `grep_output.txt` | search | 339 → 283 | 16.5% | 1353 → 1131 | 16.4% |
| `npm_install_output.txt` | install | 692 → 223 | 67.8% | 2739 → 890 | 67.5% |
| `pip_install_output.txt` | install | 657 → 323 | 50.8% | 2538 → 1291 | 49.1% |
| `docker_build_output.txt` | container | 354 → 275 | 22.3% | 1413 → 1100 | 22.2% |
| `docker_build_success.txt` | container | 456 → 253 | 44.5% | 1824 → 1009 | 44.7% |
| `docker_pull_output.txt` | container | 248 → 54 | 78.2% | 991 → 214 | 78.4% |
| `gradle_build_output.txt` | build | 410 → 201 | 51.0% | 1637 → 801 | 51.1% |
| `gradle_build_failure.txt` | build | 328 → 278 | 15.2% | 1310 → 1110 | 15.3% |
| `maven_build_output.txt` | build | 646 → 384 | 40.6% | 2584 → 1535 | 40.6% |
| `maven_build_failure.txt` | build | 1178 → 501 | 57.5% | 4710 → 2004 | 57.5% |
| `sbt_build_output.txt` | build | 419 → 254 | 39.4% | 1676 → 1013 | 39.6% |
| `cmake_build_output.txt` | native | 311 → 113 | 63.7% | 1243 → 451 | 63.7% |
| `cmake_build_failure.txt` | native | 300 → 233 | 22.3% | 1199 → 929 | 22.5% |
| `ninja_build_output.txt` | native | 305 → 54 | 82.3% | 1220 → 215 | 82.4% |
| `msvc_build_failure.txt` | native | 350 → 262 | 25.1% | 1398 → 1045 | 25.3% |
| `webpack_build_success.txt` | frontend | 315 → 140 | 55.6% | 1257 → 560 | 55.4% |
| `vite_build_success.txt` | frontend | 99 → 81 | 18.2% | 389 → 316 | 18.8% |
| `vite_build_failure.txt` | frontend | 258 → 239 | 7.4% | 1030 → 955 | 7.3% |
| `nextjs_build_failure.txt` | frontend | 179 → 120 | 33.0% | 710 → 475 | 33.1% |
| `rollup_build_failure.txt` | frontend | 129 → 128 | 0.8% | 514 → 509 | 1.0% |
| `astro_build_failure.txt` | frontend | 139 → 110 | 20.9% | 552 → 435 | 21.2% |
| `nuxt_build_success.txt` | frontend | 70 → 33 | 52.9% | 271 → 129 | 52.4% |
| `parcel_build_failure.txt` | frontend | 156 → 136 | 12.8% | 622 → 544 | 12.5% |
| `bundle_install_output.txt` | ruby | 229 → 45 | 80.3% | 914 → 178 | 80.5% |
| `bundle_install_failure.txt` | ruby | 102 → 68 | 33.3% | 406 → 270 | 33.5% |
| `rspec_output.txt` | ruby | 245 → 220 | 10.2% | 978 → 878 | 10.2% |
| `rubocop_output.txt` | ruby | 97 → 91 | 6.2% | 387 → 362 | 6.5% |
| `rake_failure.txt` | ruby | 105 → 86 | 18.1% | 420 → 343 | 18.3% |
| `swift_build_success.txt` | swift | 326 → 67 | 79.4% | 1303 → 268 | 79.4% |
| `swift_build_failure.txt` | swift | 159 → 92 | 42.1% | 634 → 368 | 42.0% |
| `xcodebuild_failure.txt` | swift | 298 → 194 | 34.9% | 1189 → 773 | 35.0% |
| `swift_test_failure.txt` | swift | 232 → 116 | 50.0% | 928 → 462 | 50.2% |
| `terraform_init_output.txt` | terraform | 269 → 184 | 31.6% | 1073 → 736 | 31.4% |
| `terraform_plan_output.txt` | terraform | 287 → 214 | 25.4% | 1146 → 854 | 25.5% |
| `terraform_plan_failure.txt` | terraform | 222 → 206 | 7.2% | 876 → 814 | 7.1% |
| `terraform_apply_output.txt` | terraform | 142 → 37 | 73.9% | 565 → 146 | 74.2% |
| `kubectl_rollout_output.txt` | kubernetes | 250 → 35 | 86.0% | 998 → 138 | 86.2% |
| `kubectl_apply_failure.txt` | kubernetes | 193 → 165 | 14.5% | 772 → 660 | 14.5% |
| `kubectl_describe_failure.txt` | kubernetes | 530 → 410 | 22.6% | 2120 → 1640 | 22.6% |
| `kubectl_portforward_output.txt` | kubernetes | 105 → 35 | 66.7% | 420 → 140 | 66.7% |
| `tsc_output.txt` | diagnostics | 136 → 93 | 31.6% | 541 → 372 | 31.2% |
| `ruff_output.txt` | diagnostics | 162 → 119 | 26.5% | 646 → 474 | 26.6% |
| `eslint_output.txt` | diagnostics | 96 → 96 | 0.0% | 381 → 381 | 0.0% |
| `mypy_output.txt` | diagnostics | 80 → 80 | 0.0% | 317 → 317 | 0.0% |
| `git_diff.txt` | diff | 365 → 309 | 15.3% | 1457 → 1234 | 15.3% |
| `rust_backtrace.txt` | stacktrace | 200 → 100 | 50.0% | 799 → 400 | 49.9% |
| `python_traceback.txt` | stacktrace | 173 → 78 | 54.9% | 691 → 311 | 55.0% |
| `go_panic_output.txt` | stacktrace | 297 → 184 | 38.0% | 1185 → 734 | 38.1% |
| `java_exception.txt` | stacktrace | 235 → 157 | 33.2% | 940 → 627 | 33.3% |
| `nodejs_stacktrace.txt` | stacktrace | 156 → 74 | 52.6% | 622 → 293 | 52.9% |
| `dotnet_exception.txt` | stacktrace | 222 → 175 | 21.2% | 888 → 697 | 21.5% |
| `repeated_log.txt` | log | 127 → 91 | 28.3% | 508 → 362 | 28.7% |
| `ansi_log.txt` | log | 63 → 41 | 34.9% | 250 → 163 | 34.8% |
| `pretty.json` | json | 59 → 44 | 25.4% | 233 → 175 | 24.9% |
| `invalid.json` | log | 15 → 15 | 0.0% | 60 → 60 | 0.0% |
| `repeated_file_read.txt` | log | 479 → 479 | 0.0% | 1913 → 1913 | 0.0% |
| **Total** | | **16801 → 10466** | **37.7%** | **66948 → 41743** | **37.6%** |

Layer-2 pruning and repeated-read deduplication are measured in the M4 notes in
[ROADMAP.md](../ROADMAP.md), and for Gemini on a project-written body:

* Layer 1 on a Gemini `functionResponse` carrying the cargo failure fixture:
  495 → 386 estimated tokens (−22.0%), 1,978 → 1,542 bytes.
* Layer 2 on a Gemini body with two repeated reads and one stale cargo failure:
  1,169 → 794 estimated tokens (−32.1%), 4,676 → 3,175 bytes.

Layer 3 (cache-friendly prefixes) is about cache stability, so no token savings
are claimed for it.

## Reproduce

```sh
git clone https://github.com/foisalislambd/tokpress && cd tokpress
cargo build --release
cargo run --release --example bench          # table 3
some-command 2>&1 | ./target/release/tokpress trim --stats > /dev/null   # your own logs
```
