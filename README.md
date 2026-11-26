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

Status: early development. See [ROADMAP.md](ROADMAP.md).

License: Apache-2.0.
