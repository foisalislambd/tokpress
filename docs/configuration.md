<p align="center">
  <a href="../README.md">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="../assets/logo-wordmark-dark.png">
      <img src="../assets/logo-wordmark.png" alt="tokpress" width="320">
    </picture>
  </a>
</p>

# Configuration reference

Back to the [README](../README.md).

Zero configuration works. An optional TOML file supplies defaults; command-line flags win over
environment variables, which win over the file, which wins over the built-in defaults. The default
path is `$TOKPRESS_CONFIG`, else `$XDG_CONFIG_HOME/tokpress/config.toml`, else
`$HOME/.config/tokpress/config.toml`. Use `--config <path>` for another file or `--no-config` to
ignore configuration files. Unknown tables or keys are errors, so typos fail loudly.

A complete, copyable example lives in [config.example.toml](../config.example.toml). A minimal one:

```toml
[serve]
listen = "127.0.0.1:8787"
upstream = "https://api.openai.com"
stats = true

[serve.prune]
enabled = true
dedup_reads = true

[serve.cache]
protect_prefix_messages = 2

[estimate]
chars_per_token = 4

[estimate.profiles]
openai/gpt-4o = 4
anthropic/* = 3

[stats]
record = true
# path = "~/.local/share/tokpress/stats.jsonl"
```

Environment variables mirror the flags:

| Area | Variables |
| --- | --- |
| Config | `TOKPRESS_CONFIG` |
| `trim` | `TOKPRESS_KIND`, `TOKPRESS_STRIP_ANSI`, `TOKPRESS_DROP_PASSING_TESTS`, `TOKPRESS_ELIDE_DIFF_CONTEXT`, `TOKPRESS_DROP_STD_FRAMES`, `TOKPRESS_DROP_NATIVE_PROGRESS`, `TOKPRESS_DROP_TERRAFORM_PROGRESS`, `TOKPRESS_DROP_KUBERNETES_PROGRESS`, `TOKPRESS_DROP_FRONTEND_PROGRESS`, `TOKPRESS_DROP_RUBY_PROGRESS`, `TOKPRESS_DROP_SWIFT_PROGRESS`, `TOKPRESS_DROP_DIAGNOSTIC_CONTEXT`, `TOKPRESS_COLLAPSE_REPEATS` |
| Estimate | `TOKPRESS_CHARS_PER_TOKEN` |
| `serve` | `TOKPRESS_LISTEN`, `TOKPRESS_UPSTREAM`, `TOKPRESS_COMPRESS`, `TOKPRESS_MAX_BODY_BYTES`, `TOKPRESS_STATS` |
| Pruning | `TOKPRESS_PRUNE`, `TOKPRESS_DEDUP_READS`, `TOKPRESS_KEEP_RECENT`, `TOKPRESS_PRUNE_MIN_BYTES`, `TOKPRESS_DEDUP_MIN_BYTES`, `TOKPRESS_MAX_KEPT_LINES` |
| Cache | `TOKPRESS_PROTECT_PREFIX_MESSAGES`, `TOKPRESS_RESPECT_CACHE_CONTROL` |
| Stats | `TOKPRESS_RECORD_STATS`, `TOKPRESS_STATS_PATH`, `TOKPRESS_DATA_DIR` |
| Setup (test/sandbox) | `TOKPRESS_SETUP_NO_COMMANDS`, `TOKPRESS_CONFIG_DIR`, `TOKPRESS_STATE_DIR`, `TOKPRESS_ENV_FILE`, `TOKPRESS_PROFILE`, `TOKPRESS_SYSTEMD_DIR`, `TOKPRESS_LAUNCHD_DIR`, `TOKPRESS_STARTUP_DIR` |

Boolean environment variables accept `1/0`, `true/false`, `yes/no` and `on/off`.
