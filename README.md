# tokpress

All-in-one, lightweight AI token compression tool written in Rust, from scratch.

One small binary that runs as a **local proxy** between your AI apps (opencode, Cursor, scripts)
and LLM APIs (OpenAI-compatible and Anthropic-compatible, streaming included). You only change
the base URL. It also works as a **CLI filter** (`cargo test 2>&1 | tokpress trim`).

Layers:
1. Tool output trimming (build/test logs, git diffs, stack traces, JSON, repeated lines, ANSI noise), keeping errors intact.
2. Conversation pruning (old large tool results become short stubs; repeated file reads are deduplicated).
3. Cache-friendly ordering (stable prompt prefixes stay byte-identical so provider prompt caching hits).
4. Measurement (tokens before/after per request, `tokpress stats`).

## CLI (available now)

```sh
# Compress whatever a tool printed. Auto-detects cargo output, diffs, JSON,
# Rust/Python stack traces, and generic logs.
cargo test 2>&1 | tokpress trim
git diff | tokpress trim --kind diff
curl -s localhost:8080/api | tokpress trim --kind json

# Count estimated tokens.
cat prompt.txt | tokpress count
cat prompt.txt | tokpress count --json

# See what was saved (stderr only, stdout stays pipeable).
cargo test 2>&1 | tokpress trim --stats > test.txt

# Keep selected lossy categories instead of using their defaults.
cargo test 2>&1 | tokpress trim --no-drop-passing-tests
git diff | tokpress trim --no-elide-diff-context
tokpress trim --kind stacktrace --no-drop-std-frames < backtrace.txt
tokpress trim --kind log --no-collapse-repeats < repeated.log
```

By default, `trim` strips ANSI escapes, drops passing test lines, elides long unchanged diff
context, drops standard-library stack frames, and collapses consecutive repeated lines. Each
lossy category has an independent opt-out flag shown above; error and diagnostic retention
checks remain active in every configuration.

`trim` never makes output larger in estimated tokens or bytes: if compression cannot help (or
the input is malformed, unknown, or not UTF-8), the original text is passed through unchanged.
Errors, failing test names, panic messages, exception types and `file:line` locations are
preserved by design; removed runs are replaced with `[tokpress: N ... omitted]` markers.
`trim` and `count` reject stdin larger than 16 MiB (16,777,216 bytes) to bound memory use.

## Local HTTP proxy: OpenAI + Anthropic (available now)

```sh
# Listen locally and forward to OpenAI (the default upstream).
tokpress serve --stats

# Or select an Anthropic or other compatible upstream and local address.
tokpress serve --upstream https://api.anthropic.com --stats
tokpress serve --listen 127.0.0.1:8787 --upstream https://api.example.com
```

For OpenAI-style clients, set the base URL to `http://127.0.0.1:8787/v1`. For Anthropic SDKs,
set it to the root `http://127.0.0.1:8787` because the SDK appends `/v1/messages` itself. Use the
corresponding root upstream (`https://api.anthropic.com`, not `https://api.anthropic.com/v1`);
request paths are appended verbatim. The proxy supports `/v1/chat/completions`, `/v1/responses`,
`/v1/models`, and Anthropic `/v1/messages`; other paths are forwarded unchanged. Both ordinary
responses and streaming SSE responses are passed through, with streamed chunks flushed as they
arrive. Anthropic event streams (including `message_start`, content-block deltas, and
`message_stop`) are forwarded without rewriting. API keys, other end-to-end headers, and query
strings are forwarded to the upstream and are never logged.

On supported OpenAI requests, only tool/function result text is compressed. On Anthropic messages
requests, only string `tool_result` content and text blocks inside `tool_result` content arrays
are compressed. System prompts, ordinary messages, tool definitions, tool-use inputs, images,
documents, `cache_control` markers, and other fields are left semantically untouched. Invalid JSON,
unsupported request shapes, and requests that would not shrink are forwarded byte for byte. Use
`--no-compress` to disable rewriting completely. Request bodies are capped at 16 MiB by default
(`--max-body-bytes <n>`); `TOKPRESS_LISTEN`, `TOKPRESS_UPSTREAM`, and `TOKPRESS_MAX_BODY_BYTES`
provide environment-variable defaults. `GET /health` is a local health check and does not contact
the upstream.

### Conversation pruning (opt-in)

Two lossy conversation-level steps are available and **off by default**, because they rewrite
older turns and can therefore reduce a provider prompt-cache hit:

```sh
# Replace old, large tool results with short stubs that keep every diagnostic.
tokpress serve --prune --stats

# Also replace repeated byte-identical file reads with a pointer to the first read.
tokpress serve --prune --dedup-reads --stats
```

`--keep-recent <n>` (default 2) always keeps the most recent tool results verbatim,
`--prune-min-bytes <n>` (default 2048) is the minimum result size considered for pruning, and
`--max-kept-lines <n>` (default 32) leaves a result completely intact if it contains more
diagnostic lines than that. `--dedup-min-bytes <n>` (default 256) is the minimum read size for
deduplication. Only explicit file-read tools (arguments with `file_path`/`path`/`filename` and a
read-like name, never `write`/`edit`/`shell`/search tools) are deduplicated, and only when the
content is byte-identical. Message roles, tool call IDs, `is_error`, images, documents and
`cache_control` markers are preserved. Diagnostics are never dropped: a stub keeps every error,
warning, panic line, failing-test line, `file:line` location and stack frame it can, and if there
is too much diagnostic content the result is left untouched. The same environment variables
(`TOKPRESS_PRUNE`, `TOKPRESS_DEDUP_READS`, `TOKPRESS_KEEP_RECENT`,
`TOKPRESS_PRUNE_MIN_BYTES`, `TOKPRESS_DEDUP_MIN_BYTES`, `TOKPRESS_MAX_KEPT_LINES`) are supported.

### Cache-friendly prompt prefixes (layer 3)

tokpress never reorders messages, tool definitions or other request fields, and serialisation is
deterministic, so an untouched prefix serialises to the same bytes on every turn. By default the
last Anthropic `cache_control` marker defines the cache boundary: every message up to and including
that marker is left completely unchanged, and content after it may still be compressed. Use
`--no-respect-cache-control` (or env `TOKPRESS_RESPECT_CACHE_CONTROL=0`) to allow rewriting inside
the marked prefix. `--protect-prefix-messages <n>` (default 0; env
`TOKPRESS_PROTECT_PREFIX_MESSAGES`) additionally keeps the first n messages/items verbatim for
clients that delimit cache prefixes differently.

Because pruning and dedup rewrite older turns, combining them with a cache boundary can reduce
provider cache hits. A marker on a tool result therefore protects that result from pruning unless
marker protection is explicitly disabled; markers themselves are always preserved on rewritten
blocks. Tests assert byte-identical serialised message prefixes across turns for OpenAI chat,
OpenAI Responses and Anthropic messages requests. Layer 3 is about cache stability, not additional
token savings, so no new savings are claimed for it.

Token estimates use a documented heuristic (ASCII ≈ 4 characters/token, non-ASCII one token
per code point); an exact tokenizer may be added later.

Status: M1 (CLI filter), M2 (OpenAI-compatible proxy), M3 (Anthropic-compatible proxy), M4
(conversation pruning + repeated-read dedup) and M5 (cache-friendly ordering) complete. See
[ROADMAP.md](ROADMAP.md) for the next stats/config/docs/benchmark work.

License: Apache-2.0.
