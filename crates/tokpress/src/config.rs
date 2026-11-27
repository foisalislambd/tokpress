//! Optional TOML configuration file.
//!
//! `tokpress` works with zero configuration. When a config file is present it
//! only supplies *defaults*: command-line flags win over environment variables,
//! which win over the file, which wins over the built-in defaults.
//!
//! The parser is deliberately small and dependency-free. It supports the subset
//! of TOML that this tool needs: table headers, `key = value` pairs, basic and
//! literal strings, non-negative integers, booleans, comments and blank lines.
//! Unknown tables and keys are rejected so typos fail loudly instead of being
//! silently ignored.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::compress::{Kind, Options};
use crate::proxy::{CacheConfig, ProxyConfig, PruneConfig, Route};

/// Parsed configuration file contents.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// Defaults for `tokpress trim`.
    pub trim: TrimConfig,
    /// Defaults for `tokpress serve`.
    pub serve: ServeConfig,
    /// Cumulative-stats store settings.
    pub stats: StatsConfig,
}

/// Defaults for the `trim` command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrimConfig {
    pub kind: Kind,
    pub strip_ansi: bool,
    pub drop_passing_tests: bool,
    pub elide_diff_context: bool,
    pub drop_std_frames: bool,
    pub collapse_repeats: bool,
}

impl TrimConfig {
    /// Build compressor options from these defaults.
    pub fn options(&self) -> Options {
        Options {
            kind: self.kind,
            strip_ansi: self.strip_ansi,
            drop_passing_tests: self.drop_passing_tests,
            elide_diff_context: self.elide_diff_context,
            drop_std_frames: self.drop_std_frames,
            collapse_repeats: self.collapse_repeats,
        }
    }
}

impl Default for TrimConfig {
    fn default() -> Self {
        let options = Options::default();
        Self {
            kind: options.kind,
            strip_ansi: options.strip_ansi,
            drop_passing_tests: options.drop_passing_tests,
            elide_diff_context: options.elide_diff_context,
            drop_std_frames: options.drop_std_frames,
            collapse_repeats: options.collapse_repeats,
        }
    }
}

/// Defaults for the `serve` command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServeConfig {
    pub listen: String,
    pub upstream: String,
    pub compress: bool,
    pub max_body_bytes: usize,
    pub stats: bool,
    pub prune: PruneConfig,
    pub cache: CacheConfig,
    /// Extra or overriding provider routes for the single local listener.
    pub routes: Vec<Route>,
}

impl Default for ServeConfig {
    fn default() -> Self {
        let proxy = ProxyConfig::default();
        Self {
            listen: proxy.listen,
            upstream: proxy.upstream,
            compress: proxy.compress,
            max_body_bytes: proxy.max_body_bytes,
            stats: proxy.stats,
            prune: proxy.prune,
            cache: proxy.cache,
            routes: proxy.routes,
        }
    }
}

/// Defaults for the local cumulative-stats store.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatsConfig {
    /// Record measurements. `None` means "follow `--stats`".
    pub record: Option<bool>,
    /// Explicit store path (supports a leading `~/`).
    pub path: Option<PathBuf>,
}

/// Parse configuration file `text`.
///
/// Errors carry a line number, for example `line 4: unknown key ...`.
pub fn parse(text: &str) -> Result<Config, String> {
    let mut config = Config::default();
    let mut section = String::new();

    for (index, raw) in text.lines().enumerate() {
        let line_number = index + 1;
        let line = strip_comment(raw);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        if let Some(rest) = line.strip_prefix('[') {
            let Some(name) = rest.strip_suffix(']') else {
                return Err(format!("line {line_number}: unterminated table header"));
            };
            let name = name.trim();
            if !matches!(
                name,
                "trim" | "serve" | "serve.prune" | "serve.cache" | "serve.routes" | "stats"
            ) {
                return Err(format!("line {line_number}: unknown table `[{name}]`"));
            }
            section = name.to_string();
            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            return Err(format!(
                "line {line_number}: expected `key = value` or a `[table]` header"
            ));
        };
        let key = key.trim();
        let value = value.trim();
        if key.is_empty() {
            return Err(format!("line {line_number}: missing key before `=`"));
        }
        if section.is_empty() {
            return Err(format!(
                "line {line_number}: key `{key}` must be inside a [table]"
            ));
        }
        apply(&mut config, &section, key, value, line_number)?;
    }

    Ok(config)
}

/// Read and parse a configuration file.
pub fn load(path: &Path) -> Result<Config, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read config {}: {error}", path.display()))?;
    parse(&text).map_err(|error| format!("{}: {error}", path.display()))
}

/// The default config path, if a home/config directory is known.
pub fn default_path() -> Option<PathBuf> {
    if let Some(xdg) = env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(xdg).join("tokpress").join("config.toml"));
    }
    env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(|home| {
            PathBuf::from(home)
                .join(".config")
                .join("tokpress")
                .join("config.toml")
        })
}

/// Expand a leading `~/` using `$HOME`. Other paths are returned unchanged.
pub fn expand_tilde(raw: &str) -> PathBuf {
    if raw == "~" {
        if let Some(home) = env::var_os("HOME").filter(|value| !value.is_empty()) {
            return PathBuf::from(home);
        }
    } else if let Some(rest) = raw.strip_prefix("~/") {
        if let Some(home) = env::var_os("HOME").filter(|value| !value.is_empty()) {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(raw)
}

fn apply(
    config: &mut Config,
    section: &str,
    key: &str,
    raw: &str,
    line: usize,
) -> Result<(), String> {
    match (section, key) {
        ("trim", "kind") => {
            let value = string_value(raw, line)?;
            config.trim.kind = Kind::parse(&value).ok_or_else(|| {
                format!(
                    "line {line}: invalid trim.kind `{value}` (expected auto, cargo, test, search, install, container, diff, json, stacktrace or log)"
                )
            })?;
        }
        ("trim", "strip_ansi") => config.trim.strip_ansi = bool_value(raw, line)?,
        ("trim", "drop_passing_tests") => config.trim.drop_passing_tests = bool_value(raw, line)?,
        ("trim", "elide_diff_context") => config.trim.elide_diff_context = bool_value(raw, line)?,
        ("trim", "drop_std_frames") => config.trim.drop_std_frames = bool_value(raw, line)?,
        ("trim", "collapse_repeats") => config.trim.collapse_repeats = bool_value(raw, line)?,

        ("serve", "listen") => config.serve.listen = string_value(raw, line)?,
        ("serve", "upstream") => config.serve.upstream = string_value(raw, line)?,
        ("serve", "compress") => config.serve.compress = bool_value(raw, line)?,
        ("serve", "max_body_bytes") => {
            config.serve.max_body_bytes = positive_usize(raw, line, "serve.max_body_bytes")?;
        }
        ("serve", "stats") => config.serve.stats = bool_value(raw, line)?,

        ("serve.prune", "enabled") => config.serve.prune.enabled = bool_value(raw, line)?,
        ("serve.prune", "dedup_reads") => config.serve.prune.dedup_reads = bool_value(raw, line)?,
        ("serve.prune", "keep_recent") => {
            config.serve.prune.keep_recent_results = usize_value(raw, line)?;
        }
        ("serve.prune", "min_prune_bytes") => {
            config.serve.prune.min_prune_bytes =
                positive_usize(raw, line, "serve.prune.min_prune_bytes")?;
        }
        ("serve.prune", "min_dedup_bytes") => {
            config.serve.prune.min_dedup_bytes =
                positive_usize(raw, line, "serve.prune.min_dedup_bytes")?;
        }
        ("serve.prune", "max_kept_lines") => {
            config.serve.prune.max_kept_lines =
                positive_usize(raw, line, "serve.prune.max_kept_lines")?;
        }

        ("serve.cache", "protect_prefix_messages") => {
            config.serve.cache.protect_prefix_messages = usize_value(raw, line)?;
        }
        ("serve.cache", "respect_cache_control") => {
            config.serve.cache.respect_cache_control = bool_value(raw, line)?;
        }

        ("serve.routes", name) => {
            if name.is_empty()
                || name.contains('/')
                || name.starts_with('.')
                || name.contains(char::is_whitespace)
            {
                return Err(format!(
                    "line {line}: route name `{name}` must be non-empty and contain no `/` or whitespace"
                ));
            }
            let value = string_value(raw, line)?;
            if value.trim().is_empty() {
                return Err(format!(
                    "line {line}: serve.routes.{name} must not be empty"
                ));
            }
            let route = Route::new(name, value);
            if let Some(existing) = config
                .serve
                .routes
                .iter_mut()
                .find(|existing| existing.name == name)
            {
                *existing = route;
            } else {
                config.serve.routes.push(route);
            }
        }

        ("stats", "record") => config.stats.record = Some(bool_value(raw, line)?),
        ("stats", "path") => {
            let value = string_value(raw, line)?;
            if value.trim().is_empty() {
                return Err(format!("line {line}: stats.path must not be empty"));
            }
            config.stats.path = Some(expand_tilde(&value));
        }

        _ => return Err(format!("line {line}: unknown key `{key}` in [{section}]")),
    }
    Ok(())
}

/// Remove a `#` comment while respecting quoted strings.
fn strip_comment(line: &str) -> String {
    let mut output = String::with_capacity(line.len());
    let mut quote = None;
    let mut escaped = false;
    for ch in line.chars() {
        if escaped {
            output.push(ch);
            escaped = false;
            continue;
        }
        match quote {
            Some('"') => {
                if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    quote = None;
                }
                output.push(ch);
            }
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                }
                output.push(ch);
            }
            _ => {
                if ch == '#' {
                    break;
                }
                if ch == '"' || ch == '\'' {
                    quote = Some(ch);
                }
                output.push(ch);
            }
        }
    }
    output
}

fn string_value(raw: &str, line: usize) -> Result<String, String> {
    if let Some(inner) = raw.strip_prefix('"') {
        let Some(inner) = inner.strip_suffix('"') else {
            return Err(format!("line {line}: unterminated string"));
        };
        let mut output = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            match ch {
                '\\' => match chars.next() {
                    Some('n') => output.push('\n'),
                    Some('t') => output.push('\t'),
                    Some('r') => output.push('\r'),
                    Some('"') => output.push('"'),
                    Some('\\') => output.push('\\'),
                    Some(other) => {
                        return Err(format!(
                            "line {line}: unsupported escape `\\{other}` in string"
                        ));
                    }
                    None => return Err(format!("line {line}: trailing `\\` in string")),
                },
                '"' => {
                    return Err(format!("line {line}: unescaped `\"` inside a string"));
                }
                other => output.push(other),
            }
        }
        return Ok(output);
    }

    if let Some(inner) = raw.strip_prefix('\'') {
        let Some(inner) = inner.strip_suffix('\'') else {
            return Err(format!("line {line}: unterminated literal string"));
        };
        if inner.contains('\'') {
            return Err(format!(
                "line {line}: unescaped `'` inside a literal string"
            ));
        }
        return Ok(inner.to_string());
    }

    Err(format!(
        "line {line}: expected a quoted string, integer or boolean, found `{raw}`"
    ))
}

fn bool_value(raw: &str, line: usize) -> Result<bool, String> {
    match raw {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(format!(
            "line {line}: expected `true` or `false`, found `{raw}`"
        )),
    }
}

fn usize_value(raw: &str, line: usize) -> Result<usize, String> {
    raw.parse::<usize>()
        .map_err(|_| format!("line {line}: expected a non-negative integer, found `{raw}`"))
}

fn positive_usize(raw: &str, line: usize, name: &str) -> Result<usize, String> {
    match usize_value(raw, line)? {
        0 => Err(format!("line {line}: {name} must be a positive integer")),
        value => Ok(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_text_is_all_defaults() {
        assert_eq!(parse("").unwrap(), Config::default());
        assert_eq!(
            parse("\n# only a comment\n   \n").unwrap(),
            Config::default()
        );
    }

    #[test]
    fn parses_every_supported_table() {
        let config = parse(
            r#"
# Trim defaults.
[trim]
kind = "diff"
strip_ansi = false
drop_passing_tests = false
elide_diff_context = false
drop_std_frames = false
collapse_repeats = false

[serve]
listen = "127.0.0.1:9999"
upstream = 'http://127.0.0.1:8080' # literal string
compress = false
max_body_bytes = 4096
stats = true

[serve.prune]
enabled = true
dedup_reads = true
keep_recent = 3
min_prune_bytes = 512
min_dedup_bytes = 128
max_kept_lines = 16

[serve.cache]
protect_prefix_messages = 4
respect_cache_control = false

[stats]
record = true
path = "~/tokpress-stats.jsonl"
"#,
        )
        .unwrap();

        assert_eq!(config.trim.kind, Kind::Diff);
        assert!(!config.trim.strip_ansi);
        assert!(!config.trim.drop_passing_tests);
        assert!(!config.trim.elide_diff_context);
        assert!(!config.trim.drop_std_frames);
        assert!(!config.trim.collapse_repeats);

        assert_eq!(config.serve.listen, "127.0.0.1:9999");
        assert_eq!(config.serve.upstream, "http://127.0.0.1:8080");
        assert!(!config.serve.compress);
        assert_eq!(config.serve.max_body_bytes, 4096);
        assert!(config.serve.stats);

        assert!(config.serve.prune.enabled);
        assert!(config.serve.prune.dedup_reads);
        assert_eq!(config.serve.prune.keep_recent_results, 3);
        assert_eq!(config.serve.prune.min_prune_bytes, 512);
        assert_eq!(config.serve.prune.min_dedup_bytes, 128);
        assert_eq!(config.serve.prune.max_kept_lines, 16);

        assert_eq!(config.serve.cache.protect_prefix_messages, 4);
        assert!(!config.serve.cache.respect_cache_control);

        assert_eq!(config.stats.record, Some(true));
        assert_eq!(
            config.stats.path,
            Some(expand_tilde("~/tokpress-stats.jsonl"))
        );
    }

    #[test]
    fn hash_inside_a_string_is_not_a_comment() {
        let config = parse("[serve]\nupstream = \"http://127.0.0.1:8080/#frag\"\n").unwrap();
        assert_eq!(config.serve.upstream, "http://127.0.0.1:8080/#frag");
    }

    #[test]
    fn string_escapes_are_decoded() {
        let config = parse("[serve]\nlisten = \"a\\tb\\n\\\"c\\\"\\\\\"\n").unwrap();
        assert_eq!(config.serve.listen, "a\tb\n\"c\"\\");
    }

    #[test]
    fn rejects_unknown_tables_keys_and_malformed_lines() {
        assert!(parse("[wat]\nx = true\n")
            .unwrap_err()
            .contains("unknown table"));
        assert!(parse("[trim]\nwat = true\n")
            .unwrap_err()
            .contains("unknown key"));
        assert!(parse("kind = \"log\"\n")
            .unwrap_err()
            .contains("must be inside"));
        assert!(parse("[trim]\nkind \"log\"\n")
            .unwrap_err()
            .contains("expected `key = value`"));
        assert!(parse("[trim]\nkind = \"wat\"\n")
            .unwrap_err()
            .contains("invalid trim.kind"));
        assert!(parse("[trim]\nkind = log\n")
            .unwrap_err()
            .contains("expected a quoted string"));
        assert!(parse("[serve]\nmax_body_bytes = 0\n")
            .unwrap_err()
            .contains("positive integer"));
        assert!(parse("[serve.prune]\nmax_kept_lines = -1\n")
            .unwrap_err()
            .contains("non-negative integer"));
        assert!(parse("[stats]\npath = \"\"\n")
            .unwrap_err()
            .contains("must not be empty"));
    }

    #[test]
    fn rejects_unterminated_values_and_headers() {
        assert!(parse("[trim\n").unwrap_err().contains("unterminated table"));
        assert!(parse("[trim]\nkind = \"log\n")
            .unwrap_err()
            .contains("unterminated string"));
        assert!(parse("[trim]\nkind = 'log\n")
            .unwrap_err()
            .contains("unterminated literal"));
        assert!(parse("[trim]\nkind = \"a\\q\"\n")
            .unwrap_err()
            .contains("unsupported escape"));
    }

    #[test]
    fn accepts_the_test_runner_kind() {
        let config = parse("[trim]\nkind = \"test\"\n").unwrap();
        assert_eq!(config.trim.kind, Kind::Test);
        assert_eq!(config.trim.options().kind, Kind::Test);
    }

    #[test]
    fn accepts_the_search_kind() {
        let config = parse("[trim]\nkind = \"search\"\n").unwrap();
        assert_eq!(config.trim.kind, Kind::Search);
        assert_eq!(config.trim.options().kind, Kind::Search);
    }

    #[test]
    fn accepts_the_install_kind() {
        let config = parse("[trim]\nkind = \"install\"\n").unwrap();
        assert_eq!(config.trim.kind, Kind::Install);
        assert_eq!(config.trim.options().kind, Kind::Install);
    }

    #[test]
    fn accepts_the_container_kind() {
        let config = parse("[trim]\nkind = \"container\"\n").unwrap();
        assert_eq!(config.trim.kind, Kind::Container);
        assert_eq!(config.trim.options().kind, Kind::Container);
    }

    #[test]
    fn trim_config_builds_options() {
        let config = parse("[trim]\nkind = \"json\"\nstrip_ansi = false\n").unwrap();
        let options = config.trim.options();
        assert_eq!(options.kind, Kind::Json);
        assert!(!options.strip_ansi);
        assert!(options.drop_passing_tests);
    }

    #[test]
    fn shipped_example_config_parses_and_matches_documented_defaults() {
        let text = include_str!("../../../config.example.toml");
        let config = parse(text).expect("config.example.toml must stay valid");
        assert_eq!(config.trim, TrimConfig::default());
        assert_eq!(config.serve, ServeConfig::default());
        // The example documents recording as opt-in.
        assert_eq!(config.stats.record, Some(false));
        assert_eq!(config.stats.path, None);
    }

    #[test]
    fn expand_tilde_leaves_ordinary_paths_alone() {
        assert_eq!(expand_tilde("/tmp/x"), PathBuf::from("/tmp/x"));
        assert_eq!(
            expand_tilde("relative.toml"),
            PathBuf::from("relative.toml")
        );
    }
}
