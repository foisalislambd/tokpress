<p align="center">
  <a href="../README.md">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="../assets/logo-wordmark-dark.png">
      <img src="../assets/logo-wordmark.png" alt="tokpress" width="320">
    </picture>
  </a>
</p>

# Proxy, pruning, cache prefixes and token estimates

Reference for `tokpress serve`. Back to the [README](../README.md).

## Local HTTP proxy: OpenAI + Anthropic + Gemini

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
`/v1/models`, Anthropic `/v1/messages`, and native Gemini `/v1beta/models/<model>:generateContent`
and `:streamGenerateContent`; other paths are forwarded unchanged. Both ordinary responses and
streaming SSE responses are passed through, with streamed chunks flushed as they arrive. Anthropic
event streams (including `message_start`, content-block deltas, and `message_stop`) and Gemini SSE
events are forwarded without rewriting. API keys, other end-to-end headers, and query strings are
forwarded to the upstream and are never logged.

On supported OpenAI requests, only tool/function result text is compressed. On Anthropic messages
requests, only string `tool_result` content and text blocks inside `tool_result` content arrays
are compressed. On native Gemini requests, only string values inside a
`contents[].parts[].functionResponse.response` object are compressed (for example the `result`
field returned by a shell tool). System prompts, ordinary messages, model text, function-call
arguments, tool definitions, images, documents, `cache_control` markers, and other fields are left
semantically untouched. Invalid JSON, unsupported request shapes, and requests that would not
shrink are forwarded byte for byte. On a representative Gemini `functionResponse` body carrying the
cargo failure fixture, the layer-1 rewrite measured **495 → 386 estimated tokens (−22.0%)** and
**1,978 → 1,542 bytes (−22.0%)** while keeping `error[E0425]`, `test result: FAILED` and
`src/lib.rs:5:9`. The layer-3 prefix guard protects leading Gemini `contents` exactly as it does
for OpenAI and Anthropic. Use `--no-compress` to disable rewriting completely. Request bodies are
capped at 16 MiB by default (`--max-body-bytes <n>`); `TOKPRESS_LISTEN`, `TOKPRESS_UPSTREAM`,
and `TOKPRESS_MAX_BODY_BYTES`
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
`cache_control` markers are preserved. Native Gemini `functionResponse.response` string values
take part too: old large strings are replaced by diagnostic-preserving stubs while keys and
scalars such as `exitCode` remain, and a repeated read is only linked to a file when its tool name
maps to one unambiguous read path in the conversation (an ambiguous name is never deduplicated).
Diagnostics are never dropped: a stub keeps every error,
warning, panic line, failing-test line, `file:line` location and stack frame it can, and if there
is too much diagnostic content the result is left untouched. The same environment variables
(`TOKPRESS_PRUNE`, `TOKPRESS_DEDUP_READS`, `TOKPRESS_KEEP_RECENT`,
`TOKPRESS_PRUNE_MIN_BYTES`, `TOKPRESS_DEDUP_MIN_BYTES`, `TOKPRESS_MAX_KEPT_LINES`) are supported.
On a project-written Gemini body combining two repeated reads and one stale cargo failure, layer 2
measured **1,169 → 794 estimated tokens (−32.1%)** and **4,676 → 3,175 bytes (−32.1%)** while
keeping `error[E0425]`, `test result: FAILED` and `src/lib.rs:5:9`.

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

Token estimates use a documented heuristic: one token per `chars_per_token` ASCII characters
(default 4, range 1–16) plus one token per non-ASCII code point. Set the divisor with
`--chars-per-token <n>`, env `TOKPRESS_CHARS_PER_TOKEN`, or `[estimate] chars_per_token`; it also
drives the never-grow safety checks. Different providers and models tokenize differently, so the
proxy can also use per-provider/model overrides from `[estimate.profiles]`
(`provider/model`, `provider/*` or `*/model`; exact beats provider-wide, then model-wide, then the
global divisor). `tokpress calibrate` suggests a global value and
`tokpress calibrate --by-profile` suggests one per profile from the provider's own usage counts
(see below).

For model-exact counts, `tokpress count` can call a local tokenizer executable instead of the
heuristic. tokpress writes the UTF-8 text to its stdin and reads one non-negative integer from
stdout:

```sh
# Any script or program that prints an exact count for stdin works.
tokpress count --tokenizer-command ~/bin/count-tokens < prompt.txt
TOKPRESS_TOKENIZER_COMMAND=~/bin/count-tokens tokpress count < prompt.txt

# Or make it the default for `count`:
# [estimate]
# tokenizer_command = "/home/me/bin/count-tokens"
```

The command is run directly (no shell, no arguments; use a wrapper script if your tokenizer needs
options), stderr is discarded, and output is capped at 64 KiB with a 30-second timeout. A missing,
failing or malformed command makes `count` exit 1 with a clear error instead of silently returning
a heuristic number. `--no-tokenizer-command` ignores a configured command for one run. Only
`count` uses the command: `trim` and the proxy keep the in-process heuristic so per-request
compression stays fast and cannot fail because of an external process. `count --json` reports
`"tokenizer":"command"` or `"tokenizer":"heuristic"`.

## Use with opencode, Cursor and scripts

Start the proxy once, then point clients at it. The proxy forwards each client's own key and
headers to the upstream; it never stores or logs them. If you already ran `tokpress setup`, the
background service and base URLs are configured for you — the manual steps below are the
foreground method, useful for a first experiment or a machine where you do not want a service.

```sh
tokpress serve --upstream https://api.openai.com --record --stats
# or, for Anthropic-compatible clients:
tokpress serve --upstream https://api.anthropic.com --record --stats
```

- **OpenAI-compatible clients (opencode, Cursor, scripts):** set the base URL to
  `http://127.0.0.1:8787/v1`. In Cursor this is Settings → Models → OpenAI API → *Override OpenAI
  Base URL*. For opencode, point the provider's base URL at the same address (or export
  `OPENAI_BASE_URL` where the client honours it). Keep using your normal API key.
- **Anthropic-compatible clients:** set the base URL to the root `http://127.0.0.1:8787`
  (for example `ANTHROPIC_BASE_URL=http://127.0.0.1:8787`), because the SDK appends
  `/v1/messages` itself.
- **Scripts:** `OPENAI_BASE_URL=http://127.0.0.1:8787/v1` with the OpenAI SDK, or a plain request:

  ```sh
  curl http://127.0.0.1:8787/v1/chat/completions \
    -H "Authorization: Bearer $OPENAI_API_KEY" \
    -H "Content-Type: application/json" \
    -d '{"model":"gpt-4o-mini","messages":[{"role":"user","content":"hello"}]}'
  ```

`GET http://127.0.0.1:8787/health` is a local health check and never contacts the upstream.
