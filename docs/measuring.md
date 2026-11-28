<p align="center">
  <a href="../README.md">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="../assets/logo-wordmark-dark.png">
      <img src="../assets/logo-wordmark.png" alt="tokpress" width="320">
    </picture>
  </a>
</p>

# Measuring savings, usage accounting and calibration

Reference for `tokpress stats` and `tokpress calibrate`. Back to the [README](../README.md).

## Measuring savings

Recording is opt-in, and measurement never breaks a request or a filter run:

```sh
# Record each filter run in the local store.
cargo test 2>&1 | tokpress trim --record > test.txt

# Record proxy requests too (combine with --stats for a stderr line per request).
tokpress serve --record --stats

# Report cumulative savings, as JSON, or just the store path.
tokpress stats
tokpress stats --json
tokpress stats --path

# Narrow a report to one source, kind or time window.
tokpress stats --source trim --kind cargo
tokpress stats --source proxy --since 7d

# Export matching entries as CSV (stdout or a private file).
tokpress stats --csv --source proxy
tokpress stats --export ~/savings.csv --since 30d
```

The store is an append-only JSONL file (one small object per run). It contains only a timestamp,
source (`trim`/`proxy`), compressor kind or request path, token/byte sizes, edit counts and (when the
provider reported it) the provider's own token usage. Request bodies, prompts, headers, API keys and
response text are never written. On Unix the file is created with mode `0600`. A missing file reads
as an empty store, and malformed or older-version lines are skipped and counted instead of failing
the command. The text and JSON reports also total compressed tool outputs, pruned results and deduped
reads when those layers ran. The path is resolved in this order:

1. `TOKPRESS_STATS_PATH`
2. `[stats] path` in the config file
3. `$TOKPRESS_DATA_DIR/stats.jsonl`
4. `$XDG_DATA_HOME/tokpress/stats.jsonl`
5. `$HOME/.local/share/tokpress/stats.jsonl`

`--record` / `--no-record` (env `TOKPRESS_RECORD_STATS`, config `[stats] record`) controls
recording independently of `--stats`, which only prints a line to stderr.

### Provider-reported usage

When the proxy is measuring (`--stats` or `--record`), it passively reads the provider's usage
object from generation responses and records the real input, output and cached-input token counts
next to tokpress's own estimates. The response bytes, status and headers are still forwarded
verbatim, and streamed SSE chunks are inspected without being buffered or delayed.

Supported shapes are OpenAI chat completions (`usage.prompt_tokens`, `usage.completion_tokens`,
`usage.prompt_tokens_details.cached_tokens`), OpenAI Responses (`usage.input_tokens`,
`usage.output_tokens`, `usage.input_tokens_details.cached_tokens`), Anthropic Messages
(`usage`/`message.usage` with `input_tokens`, `output_tokens` and `cache_read_input_tokens`,
including `message_start`/`message_delta` streaming events) and native Gemini
`usageMetadata.promptTokenCount` / `candidatesTokenCount` / `cachedContentTokenCount`
(non-streaming, SSE, and JSON-array streams). A provider that does not return usage,
or a client that streams OpenAI chat completions without `stream_options.include_usage`, simply
records no provider usage for that request. `tokpress stats` then prints:

```text
provider usage: 2 request(s), input 150 tokens, output 25, cached 40
calibration: estimate 100 vs actual input 150 tokens (1.50x actual/estimate)
```

The `usage` object in `--json` reports has the same totals per group (`requests`, `input_tokens`,
`output_tokens`, `cached_input_tokens`, `estimated_input_tokens`,
`actual_to_estimate_ratio` and `suggested_chars_per_token`), while `trim` entries always report
zero usage. Proxy entries also carry short, lower-cased `provider` and `model` labels derived from
the matched route and the request's `model` field or native Gemini URL path (never from prompts or
headers), and `--json` adds a `by_profile` array with the same totals per `provider/model`. This is a calibration signal,
not a replacement for the estimator: provider input counts include protocol overhead, tool
definitions and system text, so a ratio above 1.0 is normal.

### Calibrating the estimator

Each proxy entry records the divisor that produced its estimate. `tokpress calibrate` combines
those with provider input counts and suggests the divisor that would have matched them best:

```sh
tokpress calibrate
tokpress calibrate --json
tokpress calibrate --since 7d
tokpress calibrate --apply

# One suggestion per provider/model, optionally written to [estimate.profiles].
tokpress calibrate --by-profile
tokpress calibrate --by-profile --json
tokpress calibrate --by-profile --apply
```

The text report shows the provider totals, the current divisor and the suggestion. `--apply`
writes `[estimate] chars_per_token` into the config file as a minimal byte-preserving edit:
comments, other tables and line endings are kept, an existing key is replaced in place, and the
edit is validated before the file is replaced. Running it again with the same suggestion changes
nothing. A malformed config is never overwritten, and `--apply` can create a missing config file.
Without provider usage the command exits 1 with a clear message (JSON reports
`"suggested_chars_per_token": null`). The suggestion is a heuristic: it uses recorded estimates,
not an exact tokenizer.

`--by-profile` groups the same usage by `provider/model` and suggests a divisor for each. With
`--apply` it writes `[estimate.profiles]` entries instead of the global key, using the same
byte-preserving, idempotent edit and refusing to write an invalid config:

```toml
[estimate.profiles]
openai/gpt-4o = 4
anthropic/* = 3
```

Keys are lower-cased. `provider/model` is exact, `provider/*` applies to every model of a
provider, and `*/model` applies to that model at any provider. The proxy resolves them in that
order (exact, provider-wide, model-wide, global) for measurement, never-grow checks and
pruning/dedup decisions, and records the divisor it used with each entry. Profiles with no
provider-reported usage are not invented; the command reports only what the store measured.

`stats --source trim|proxy`, `--kind <kind>` and `--since <duration>` filter entries before
aggregation; a kind is an exact compressor kind (`cargo`, `test`, `search`, `install`, `container`,
`build`, `native`, `frontend`, `ruby`, `swift`, `diff`, `json`, `diagnostics`, `stacktrace`, `log`, `auto`) or request route (`/v1/chat/completions`, `/v1/responses`,
`/v1/messages`). A duration is a
non-negative number of seconds with an optional `s`/`m`/`h`/`d`/`w` suffix (`90s`, `2h`, `7d`),
meaning "recorded at or after now minus that window". Filters can be combined, apply to the text,
JSON and CSV reports, and are echoed in JSON under `filters` alongside `filtered_lines`. Malformed
lines remain counted separately under `skipped_lines`.

`--csv` prints one row per matching entry with columns
`timestamp,source,kind,before_tokens,after_tokens,before_bytes,after_bytes,tool_outputs,pruned_results,deduped_reads,usage_input_tokens,usage_output_tokens,usage_cached_input_tokens,provider,model`
(timestamp is Unix seconds; kinds containing commas or quotes are CSV-escaped; the three usage
columns are empty when the provider reported none, and the two profile columns are empty for
`trim` entries and older records). `--export <path>` writes the same CSV to a file
created with mode `0600` on Unix. Neither contains bodies, prompts, headers or credentials.
`--json`, `--csv` and `--export` are mutually exclusive; `--path` still wins and prints only the
store path.
