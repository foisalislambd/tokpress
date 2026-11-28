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

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::compress::{Kind, Options};
use crate::proxy::{CacheConfig, ProxyConfig, PruneConfig, Route};
use crate::tokens;

/// Parsed configuration file contents.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// Defaults for `tokpress trim`.
    pub trim: TrimConfig,
    /// Defaults for `tokpress serve`.
    pub serve: ServeConfig,
    /// Token-estimator settings shared by `trim`, `count`, `serve` and `stats`.
    pub estimate: EstimateConfig,
    /// Cumulative-stats store settings.
    pub stats: StatsConfig,
}

/// Token-estimator settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EstimateConfig {
    /// ASCII characters per estimated token (default: 4, range 1–16).
    pub chars_per_token: usize,
    /// Per-provider/model divisor overrides, keyed by `provider/model`,
    /// `provider/*` or `*/model` (all lower-case).
    pub profiles: BTreeMap<String, usize>,
    /// Optional local executable used by `tokpress count` for model-exact
    /// counts. It receives the text on stdin and prints one integer.
    pub tokenizer_command: Option<String>,
}

impl Default for EstimateConfig {
    fn default() -> Self {
        Self {
            chars_per_token: tokens::DEFAULT_CHARS_PER_TOKEN,
            profiles: BTreeMap::new(),
            tokenizer_command: None,
        }
    }
}

impl EstimateConfig {
    /// Divisor for one request, using the most specific profile.
    pub fn divisor_for(&self, provider: Option<&str>, model: Option<&str>) -> usize {
        tokens::resolve_profile_divisor(&self.profiles, self.chars_per_token, provider, model)
    }
}

/// Defaults for the `trim` command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrimConfig {
    pub kind: Kind,
    pub strip_ansi: bool,
    pub drop_passing_tests: bool,
    pub elide_diff_context: bool,
    pub drop_std_frames: bool,
    pub drop_native_progress: bool,
    pub drop_terraform_progress: bool,
    pub drop_kubernetes_progress: bool,
    pub drop_frontend_progress: bool,
    pub drop_ruby_progress: bool,
    pub drop_swift_progress: bool,
    pub drop_diagnostic_context: bool,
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
            drop_native_progress: self.drop_native_progress,
            drop_terraform_progress: self.drop_terraform_progress,
            drop_kubernetes_progress: self.drop_kubernetes_progress,
            drop_frontend_progress: self.drop_frontend_progress,
            drop_ruby_progress: self.drop_ruby_progress,
            drop_swift_progress: self.drop_swift_progress,
            drop_diagnostic_context: self.drop_diagnostic_context,
            collapse_repeats: self.collapse_repeats,
            chars_per_token: tokens::DEFAULT_CHARS_PER_TOKEN,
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
            drop_native_progress: options.drop_native_progress,
            drop_terraform_progress: options.drop_terraform_progress,
            drop_kubernetes_progress: options.drop_kubernetes_progress,
            drop_frontend_progress: options.drop_frontend_progress,
            drop_ruby_progress: options.drop_ruby_progress,
            drop_swift_progress: options.drop_swift_progress,
            drop_diagnostic_context: options.drop_diagnostic_context,
            collapse_repeats: options.collapse_repeats,
        }
    }
}

impl Config {
    /// Compressor options including the shared estimator divisor.
    pub fn trim_options(&self) -> Options {
        Options {
            chars_per_token: self.estimate.chars_per_token,
            ..self.trim.options()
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
                "trim"
                    | "serve"
                    | "serve.prune"
                    | "serve.cache"
                    | "serve.routes"
                    | "estimate"
                    | "estimate.profiles"
                    | "stats"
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
                    "line {line}: invalid trim.kind `{value}` (expected auto, cargo, test, search, install, container, build, native, terraform, kubernetes, frontend, ruby, swift, diagnostics, diff, json, stacktrace or log)"
                )
            })?;
        }
        ("trim", "strip_ansi") => config.trim.strip_ansi = bool_value(raw, line)?,
        ("trim", "drop_passing_tests") => config.trim.drop_passing_tests = bool_value(raw, line)?,
        ("trim", "elide_diff_context") => config.trim.elide_diff_context = bool_value(raw, line)?,
        ("trim", "drop_std_frames") => config.trim.drop_std_frames = bool_value(raw, line)?,
        ("trim", "drop_native_progress") => {
            config.trim.drop_native_progress = bool_value(raw, line)?
        }
        ("trim", "drop_terraform_progress") => {
            config.trim.drop_terraform_progress = bool_value(raw, line)?
        }
        ("trim", "drop_kubernetes_progress") => {
            config.trim.drop_kubernetes_progress = bool_value(raw, line)?
        }
        ("trim", "drop_frontend_progress") => {
            config.trim.drop_frontend_progress = bool_value(raw, line)?
        }
        ("trim", "drop_ruby_progress") => config.trim.drop_ruby_progress = bool_value(raw, line)?,
        ("trim", "drop_swift_progress") => config.trim.drop_swift_progress = bool_value(raw, line)?,
        ("trim", "drop_diagnostic_context") => {
            config.trim.drop_diagnostic_context = bool_value(raw, line)?
        }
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

        ("estimate", "chars_per_token") => {
            let value = usize_value(raw, line)?;
            config.estimate.chars_per_token = tokens::validate_chars_per_token(value)
                .map_err(|error| format!("line {line}: estimate.chars_per_token {error}"))?;
        }

        ("estimate", "tokenizer_command") => {
            let value = string_value(raw, line)?;
            let value = value.trim();
            if value.is_empty() {
                return Err(format!(
                    "line {line}: estimate.tokenizer_command must not be empty"
                ));
            }
            config.estimate.tokenizer_command = Some(value.to_string());
        }

        ("estimate.profiles", key) => {
            let (provider, model) =
                tokens::parse_profile_key(key).map_err(|error| format!("line {line}: {error}"))?;
            let value = usize_value(raw, line)?;
            let value = tokens::validate_chars_per_token(value).map_err(|error| {
                format!("line {line}: estimate.profiles.{provider}/{model} {error}")
            })?;
            config
                .estimate
                .profiles
                .insert(format!("{provider}/{model}"), value);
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

/// Return `text` with `[estimate] chars_per_token` set to `value`.
///
/// This is a small, byte-preserving edit used by `tokpress calibrate --apply`:
/// comments, other tables and line endings are kept. A missing section or key
/// is added; an existing key is replaced in place.
pub fn apply_chars_per_token(text: &str, value: usize) -> String {
    let value = tokens::sanitize_chars_per_token(value);
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    let mut section = String::new();
    let mut header_index = None;
    let mut replaced = false;

    for (index, line) in lines.iter_mut().enumerate() {
        let content = line.trim_end_matches(['\r', '\n']).to_string();
        let header_text = content.split('#').next().unwrap_or(&content).trim();
        if let Some(rest) = header_text.strip_prefix('[') {
            if let Some(name) = rest.strip_suffix(']') {
                section = name.trim().to_string();
                if section == "estimate" && header_index.is_none() {
                    header_index = Some(index);
                }
            }
            continue;
        }
        if section != "estimate" {
            continue;
        }
        let Some(equals) = content.find('=') else {
            continue;
        };
        let key = &content[..equals];
        if key.trim() != "chars_per_token" {
            continue;
        }
        let leading = &key[..key.len() - key.trim_start().len()];
        let after = &content[equals + 1..];
        let comment = after.find('#').map(|position| {
            // Keep the exact spacing between the value and an inline comment.
            let spacing_start = after[..position].trim_end().len();
            after[spacing_start..].trim_end()
        });
        let ending = &line[content.len()..];
        let mut replacement = format!("{leading}chars_per_token = {value}");
        if let Some(comment) = comment {
            if !comment.starts_with([' ', '\t']) {
                replacement.push(' ');
            }
            replacement.push_str(comment);
        }
        replacement.push_str(ending);
        *line = replacement;
        replaced = true;
    }

    if replaced {
        return lines.concat();
    }

    if let Some(index) = header_index {
        if !lines[index].ends_with('\n') {
            lines[index].push_str(newline);
        }
        lines.insert(index + 1, format!("chars_per_token = {value}{newline}"));
        return lines.concat();
    }

    let mut output = lines.concat();
    if !output.is_empty() && !output.ends_with('\n') {
        output.push_str(newline);
    }
    if !output.is_empty() {
        output.push_str(newline);
    }
    output.push_str(&format!(
        "[estimate]{newline}chars_per_token = {value}{newline}"
    ));
    output
}

/// Return `text` with the given `[estimate.profiles]` entries set.
///
/// This is the byte-preserving edit used by `tokpress calibrate --by-profile
/// --apply`: comments, other tables, key order and CRLF line endings are kept.
/// Existing keys are replaced in place and missing keys are added to the
/// section (or a new section is appended). An empty map leaves the text
/// untouched.
pub fn apply_profile_divisors(text: &str, profiles: &BTreeMap<String, usize>) -> String {
    if profiles.is_empty() {
        return text.to_string();
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    let mut section = String::new();
    let mut header_index = None;
    let mut last_key_index = None;
    let mut replaced = BTreeMap::new();

    for (index, line) in lines.iter_mut().enumerate() {
        let content = line.trim_end_matches(['\r', '\n']).to_string();
        let header_text = content.split('#').next().unwrap_or(&content).trim();
        if let Some(rest) = header_text.strip_prefix('[') {
            if let Some(name) = rest.strip_suffix(']') {
                section = name.trim().to_string();
                if section == "estimate.profiles" && header_index.is_none() {
                    header_index = Some(index);
                    last_key_index = Some(index);
                }
            }
            continue;
        }
        if section != "estimate.profiles" {
            continue;
        }
        let Some(equals) = content.find('=') else {
            continue;
        };
        let key = &content[..equals];
        let Ok((provider, model)) = tokens::parse_profile_key(key.trim()) else {
            continue;
        };
        let canonical = format!("{provider}/{model}");
        let Some(value) = profiles.get(&canonical) else {
            continue;
        };
        let value = tokens::sanitize_chars_per_token(*value);
        let leading = &key[..key.len() - key.trim_start().len()];
        let after = &content[equals + 1..];
        let comment = after.find('#').map(|position| {
            let spacing_start = after[..position].trim_end().len();
            after[spacing_start..].trim_end()
        });
        let ending = &line[content.len()..];
        let mut replacement = format!("{leading}{} = {value}", key.trim());
        if let Some(comment) = comment {
            if !comment.starts_with([' ', '\t']) {
                replacement.push(' ');
            }
            replacement.push_str(comment);
        }
        replacement.push_str(ending);
        *line = replacement;
        replaced.insert(canonical, value);
        last_key_index = Some(index);
    }

    let missing: Vec<(String, usize)> = profiles
        .iter()
        .filter(|(key, _)| !replaced.contains_key(*key))
        .map(|(key, value)| (key.clone(), tokens::sanitize_chars_per_token(*value)))
        .collect();
    if missing.is_empty() {
        return lines.concat();
    }

    if let (Some(_), Some(index)) = (header_index, last_key_index) {
        if !lines[index].ends_with('\n') {
            lines[index].push_str(newline);
        }
        let additions: Vec<String> = missing
            .iter()
            .map(|(key, value)| format!("{key} = {value}{newline}"))
            .collect();
        for (offset, addition) in additions.into_iter().enumerate() {
            lines.insert(index + 1 + offset, addition);
        }
        return lines.concat();
    }

    let mut output = lines.concat();
    if !output.is_empty() && !output.ends_with('\n') {
        output.push_str(newline);
    }
    if !output.is_empty() {
        output.push_str(newline);
    }
    output.push_str(&format!("[estimate.profiles]{newline}"));
    for (key, value) in missing {
        output.push_str(&format!("{key} = {value}{newline}"));
    }
    output
}

/// Write `[estimate.profiles]` entries into the config at `path`.
///
/// Returns `Ok(true)` when the file changed and `Ok(false)` when it already
/// held every requested value. The existing file is only replaced after the
/// new text parses, so a malformed edit can never clobber a user's config.
pub fn write_profile_divisors(
    path: &Path,
    profiles: &BTreeMap<String, usize>,
) -> Result<bool, String> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    let original = match fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(format!("cannot read config {}: {error}", path.display()));
        }
    };
    let text = apply_profile_divisors(original.as_deref().unwrap_or(""), profiles);
    let parsed = parse(&text).map_err(|error| {
        format!(
            "refusing to write invalid config {}: {error}",
            path.display()
        )
    })?;
    for (key, value) in profiles {
        if parsed.estimate.profiles.get(key) != Some(value) {
            return Err(format!(
                "refusing to write invalid config {}: profile `{key}` did not round-trip",
                path.display()
            ));
        }
    }
    if original.as_deref() == Some(text.as_str()) {
        return Ok(false);
    }

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        }
    }

    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config.toml");
    let temp = path.with_file_name(format!(
        ".{file_name}.tmp-{}-{}",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    if let Err(error) = fs::write(&temp, text.as_bytes()) {
        let _ = fs::remove_file(&temp);
        return Err(format!("cannot write {}: {error}", temp.display()));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(path)
            .map(|metadata| metadata.permissions().mode() & 0o777)
            .unwrap_or(0o600);
        if let Err(error) = fs::set_permissions(&temp, fs::Permissions::from_mode(mode)) {
            let _ = fs::remove_file(&temp);
            return Err(format!(
                "cannot set permissions on {}: {error}",
                temp.display()
            ));
        }
    }

    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(format!("cannot replace {}: {error}", path.display()));
    }
    Ok(true)
}

/// Write `[estimate] chars_per_token` into the config at `path`.
///
/// Returns `Ok(true)` when the file changed and `Ok(false)` when it already
/// held the requested value. The existing file is only replaced after the new
/// text parses, so a malformed edit can never clobber a user's config.
pub fn write_chars_per_token(path: &Path, value: usize) -> Result<bool, String> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    let original = match fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(format!("cannot read config {}: {error}", path.display()));
        }
    };
    let text = apply_chars_per_token(original.as_deref().unwrap_or(""), value);
    parse(&text).map_err(|error| {
        format!(
            "refusing to write invalid config {}: {error}",
            path.display()
        )
    })?;
    if original.as_deref() == Some(text.as_str()) {
        return Ok(false);
    }

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        }
    }

    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config.toml");
    let temp = path.with_file_name(format!(
        ".{file_name}.tmp-{}-{}",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    if let Err(error) = fs::write(&temp, text.as_bytes()) {
        let _ = fs::remove_file(&temp);
        return Err(format!("cannot write {}: {error}", temp.display()));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(path)
            .map(|metadata| metadata.permissions().mode() & 0o777)
            .unwrap_or(0o600);
        if let Err(error) = fs::set_permissions(&temp, fs::Permissions::from_mode(mode)) {
            let _ = fs::remove_file(&temp);
            return Err(format!(
                "cannot set permissions on {}: {error}",
                temp.display()
            ));
        }
    }

    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(format!("cannot replace {}: {error}", path.display()));
    }
    Ok(true)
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
drop_native_progress = false
drop_terraform_progress = false
drop_kubernetes_progress = false
drop_frontend_progress = false
drop_ruby_progress = false
drop_swift_progress = false
drop_diagnostic_context = false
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

[estimate]
chars_per_token = 3
tokenizer_command = "/usr/local/bin/count-tokens"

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
        assert!(!config.trim.drop_native_progress);
        assert!(!config.trim.drop_terraform_progress);
        assert!(!config.trim.drop_kubernetes_progress);
        assert!(!config.trim.drop_frontend_progress);
        assert!(!config.trim.drop_ruby_progress);
        assert!(!config.trim.drop_swift_progress);
        assert!(!config.trim.drop_diagnostic_context);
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

        assert_eq!(config.estimate.chars_per_token, 3);
        assert_eq!(
            config.estimate.tokenizer_command.as_deref(),
            Some("/usr/local/bin/count-tokens")
        );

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
    fn accepts_the_build_kind() {
        let config = parse("[trim]\nkind = \"build\"\n").unwrap();
        assert_eq!(config.trim.kind, Kind::Build);
        assert_eq!(config.trim.options().kind, Kind::Build);
    }

    #[test]
    fn accepts_the_native_kind_and_progress_switch() {
        let config = parse("[trim]\nkind = \"native\"\ndrop_native_progress = false\n").unwrap();
        assert_eq!(config.trim.kind, Kind::Native);
        assert_eq!(config.trim.options().kind, Kind::Native);
        assert!(!config.trim.options().drop_native_progress);
    }

    #[test]
    fn accepts_the_terraform_kind_and_progress_switch() {
        let config =
            parse("[trim]\nkind = \"terraform\"\ndrop_terraform_progress = false\n").unwrap();
        assert_eq!(config.trim.kind, Kind::Terraform);
        assert_eq!(config.trim.options().kind, Kind::Terraform);
        assert!(!config.trim.options().drop_terraform_progress);
    }

    #[test]
    fn accepts_the_kubernetes_kind_and_progress_switch() {
        let config =
            parse("[trim]\nkind = \"kubernetes\"\ndrop_kubernetes_progress = false\n").unwrap();
        assert_eq!(config.trim.kind, Kind::Kubernetes);
        assert_eq!(config.trim.options().kind, Kind::Kubernetes);
        assert!(!config.trim.options().drop_kubernetes_progress);
    }

    #[test]
    fn accepts_the_frontend_kind_and_progress_switch() {
        let config =
            parse("[trim]\nkind = \"frontend\"\ndrop_frontend_progress = false\n").unwrap();
        assert_eq!(config.trim.kind, Kind::Frontend);
        assert_eq!(config.trim.options().kind, Kind::Frontend);
        assert!(!config.trim.options().drop_frontend_progress);
    }

    #[test]
    fn accepts_the_ruby_kind_and_progress_switch() {
        let config = parse("[trim]\nkind = \"ruby\"\ndrop_ruby_progress = false\n").unwrap();
        assert_eq!(config.trim.kind, Kind::Ruby);
        assert_eq!(config.trim.options().kind, Kind::Ruby);
        assert!(!config.trim.options().drop_ruby_progress);
    }

    #[test]
    fn accepts_the_swift_kind_and_progress_switch() {
        let config = parse("[trim]\nkind = \"swift\"\ndrop_swift_progress = false\n").unwrap();
        assert_eq!(config.trim.kind, Kind::Swift);
        assert_eq!(config.trim.options().kind, Kind::Swift);
        assert!(!config.trim.options().drop_swift_progress);
    }

    #[test]
    fn accepts_the_diagnostics_kind() {
        let config = parse("[trim]\nkind = \"diagnostics\"\n").unwrap();
        assert_eq!(config.trim.kind, Kind::Diagnostics);
        assert_eq!(config.trim.options().kind, Kind::Diagnostics);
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
        assert_eq!(config.estimate, EstimateConfig::default());
        // The example documents recording as opt-in.
        assert_eq!(config.stats.record, Some(false));
        assert_eq!(config.stats.path, None);
    }

    #[test]
    fn estimate_chars_per_token_is_validated() {
        let config = parse("[estimate]\nchars_per_token = 8\n").unwrap();
        assert_eq!(config.estimate.chars_per_token, 8);
        assert_eq!(config.trim_options().chars_per_token, 8);

        for bad in ["0", "17", "-1", "x"] {
            assert!(parse(&format!("[estimate]\nchars_per_token = {bad}\n")).is_err());
        }
    }

    #[test]
    fn estimate_tokenizer_command_is_optional_and_must_not_be_empty() {
        assert_eq!(EstimateConfig::default().tokenizer_command, None);
        let config =
            parse("[estimate]\ntokenizer_command = \" /usr/local/bin/count-tokens \"\n").unwrap();
        assert_eq!(
            config.estimate.tokenizer_command.as_deref(),
            Some("/usr/local/bin/count-tokens")
        );
        assert!(parse("[estimate]\ntokenizer_command = \"\"\n")
            .unwrap_err()
            .contains("must not be empty"));
        assert!(parse("[estimate]\ntokenizer_command = \"   \"\n")
            .unwrap_err()
            .contains("must not be empty"));
    }

    #[test]
    fn apply_chars_per_token_appends_a_new_section() {
        assert_eq!(
            apply_chars_per_token("", 3),
            "[estimate]\nchars_per_token = 3\n"
        );
        assert_eq!(
            apply_chars_per_token("[trim]\nkind = \"auto\"\n", 3),
            "[trim]\nkind = \"auto\"\n\n[estimate]\nchars_per_token = 3\n"
        );
        assert_eq!(
            apply_chars_per_token("[trim]\nkind = \"auto\"", 3),
            "[trim]\nkind = \"auto\"\n\n[estimate]\nchars_per_token = 3\n"
        );
    }

    #[test]
    fn apply_chars_per_token_replaces_in_place_and_keeps_comments() {
        let original = "\
# my settings
[trim]
kind = \"log\"   # keep this

[estimate]
  chars_per_token = 4  # calibrated
# trailing comment
";
        let updated = apply_chars_per_token(original, 3);
        assert_eq!(
            updated,
            "\
# my settings
[trim]
kind = \"log\"   # keep this

[estimate]
  chars_per_token = 3  # calibrated
# trailing comment
"
        );
        // Idempotent.
        assert_eq!(apply_chars_per_token(&updated, 3), updated);
        assert_eq!(parse(&updated).unwrap().estimate.chars_per_token, 3);
    }

    #[test]
    fn apply_chars_per_token_inserts_after_an_existing_header() {
        let original = "[trim]\nkind = \"log\"\n\n[estimate]\n# tune me\n";
        let updated = apply_chars_per_token(original, 2);
        assert_eq!(
            updated,
            "[trim]\nkind = \"log\"\n\n[estimate]\nchars_per_token = 2\n# tune me\n"
        );
    }

    #[test]
    fn apply_chars_per_token_preserves_crlf_and_does_not_touch_other_sections() {
        let original = "[trim]\r\nkind = \"log\"\r\n\r\n[stats]\r\nrecord = false\r\n";
        let updated = apply_chars_per_token(original, 5);
        assert!(updated.contains("\r\n"));
        assert!(!updated.contains("\n\n") || updated.contains("\r\n\r\n"));
        assert!(updated.contains("[stats]\r\nrecord = false\r\n"));
        assert!(updated.contains("[estimate]\r\nchars_per_token = 5\r\n"));
        assert_eq!(parse(&updated).unwrap().estimate.chars_per_token, 5);
    }

    #[test]
    fn write_chars_per_token_is_atomic_and_refuses_to_break_a_config() {
        let dir = std::env::temp_dir().join(format!(
            "tokpress-config-write-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        fs::write(&path, "[trim]\nkind = \"log\"\n").unwrap();

        assert!(write_chars_per_token(&path, 3).unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("[trim]\nkind = \"log\""));
        assert!(text.contains("[estimate]\nchars_per_token = 3"));
        assert!(!write_chars_per_token(&path, 3).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);

        // A malformed existing file is reported and left byte-identical.
        let broken = dir.join("broken.toml");
        fs::write(&broken, "[trim\nkind = \"log\"\n").unwrap();
        let before = fs::read_to_string(&broken).unwrap();
        assert!(write_chars_per_token(&broken, 2).is_err());
        assert_eq!(fs::read_to_string(&broken).unwrap(), before);

        // Missing files and parent directories are created.
        let nested = dir.join("a").join("b").join("config.toml");
        assert!(write_chars_per_token(&nested, 4).unwrap());
        assert_eq!(
            parse(&fs::read_to_string(&nested).unwrap()).unwrap(),
            Config::default()
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn estimate_profiles_parse_validate_and_resolve() {
        let config = parse(
            r#"
[estimate]
chars_per_token = 4

[estimate.profiles]
openai/gpt-4o = 5
OpenAI/* = 6
*/claude-3.5-sonnet = 7
openrouter/anthropic/claude-3 = 8
"#,
        )
        .unwrap();
        assert_eq!(config.estimate.profiles.get("openai/gpt-4o"), Some(&5));
        assert_eq!(config.estimate.profiles.get("openai/*"), Some(&6));
        assert_eq!(
            config.estimate.profiles.get("*/claude-3.5-sonnet"),
            Some(&7)
        );
        assert_eq!(
            config
                .estimate
                .profiles
                .get("openrouter/anthropic/claude-3"),
            Some(&8)
        );
        assert_eq!(
            config.estimate.divisor_for(Some("openai"), Some("gpt-4o")),
            5
        );
        assert_eq!(
            config
                .estimate
                .divisor_for(Some("openai"), Some("gpt-4o-mini")),
            6
        );
        assert_eq!(
            config
                .estimate
                .divisor_for(Some("anthropic"), Some("claude-3.5-sonnet")),
            7
        );
        assert_eq!(
            config
                .estimate
                .divisor_for(Some("openrouter"), Some("anthropic/claude-3")),
            8
        );
        assert_eq!(config.estimate.divisor_for(Some("gemini"), None), 4);

        for bad_key in ["openai", "openai/", "/gpt-4o", "*/*", "bad key/x"] {
            assert!(
                parse(&format!("[estimate.profiles]\n{bad_key} = 4\n")).is_err(),
                "{bad_key}"
            );
        }
        for bad_value in ["0", "17", "-1", "x"] {
            assert!(
                parse(&format!(
                    "[estimate.profiles]\nopenai/gpt-4o = {bad_value}\n"
                ))
                .is_err(),
                "{bad_value}"
            );
        }
    }

    #[test]
    fn apply_profile_divisors_appends_a_section_and_is_idempotent() {
        let mut profiles = BTreeMap::new();
        profiles.insert("openai/gpt-4o".to_string(), 5);
        profiles.insert("anthropic/*".to_string(), 6);

        assert_eq!(apply_profile_divisors("", &BTreeMap::new()), "");
        let appended = apply_profile_divisors("", &profiles);
        assert_eq!(
            appended,
            "[estimate.profiles]\nanthropic/* = 6\nopenai/gpt-4o = 5\n"
        );
        assert_eq!(apply_profile_divisors(&appended, &profiles), appended);
        assert_eq!(
            parse(&appended).unwrap().estimate.profiles,
            profiles.clone()
        );

        let with_table = apply_profile_divisors(
            "[trim]\nkind = \"auto\"\n\n[estimate]\nchars_per_token = 4\n",
            &profiles,
        );
        assert!(with_table.contains("[estimate]\nchars_per_token = 4"));
        assert!(with_table.contains("[estimate.profiles]\nanthropic/* = 6"));
        assert_eq!(parse(&with_table).unwrap().estimate.chars_per_token, 4);
    }

    #[test]
    fn apply_profile_divisors_replaces_in_place_and_keeps_comments_and_crlf() {
        let mut profiles = BTreeMap::new();
        profiles.insert("openai/gpt-4o".to_string(), 3);
        profiles.insert("openai/gpt-4o-mini".to_string(), 5);

        let original = "\
# my settings\r
[estimate]\r
chars_per_token = 4\r
\r
[estimate.profiles]\r
  openai/gpt-4o = 4  # calibrated\r
# keep this comment\r
openai/* = 6\r
";
        let updated = apply_profile_divisors(original, &profiles);
        assert!(updated.contains("  openai/gpt-4o = 3  # calibrated\r\n"));
        assert!(updated.contains("openai/gpt-4o-mini = 5\r\n"));
        assert!(updated.contains("# keep this comment\r\n"));
        assert!(updated.contains("openai/* = 6\r\n"));
        assert_eq!(apply_profile_divisors(&updated, &profiles), updated);
        let parsed = parse(&updated).unwrap();
        assert_eq!(parsed.estimate.profiles.get("openai/gpt-4o"), Some(&3));
        assert_eq!(parsed.estimate.profiles.get("openai/gpt-4o-mini"), Some(&5));
        assert_eq!(parsed.estimate.profiles.get("openai/*"), Some(&6));
    }

    #[test]
    fn write_profile_divisors_is_atomic_and_refuses_to_break_a_config() {
        let dir = std::env::temp_dir().join(format!(
            "tokpress-profile-write-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        fs::write(&path, "# keep\n[trim]\nkind = \"log\"\n").unwrap();
        let mut profiles = BTreeMap::new();
        profiles.insert("openai/gpt-4o".to_string(), 3);

        assert!(write_profile_divisors(&path, &profiles).unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# keep\n[trim]\nkind = \"log\"\n"));
        assert!(text.contains("[estimate.profiles]\nopenai/gpt-4o = 3\n"));
        assert!(!write_profile_divisors(&path, &profiles).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);

        let broken = dir.join("broken.toml");
        fs::write(&broken, "[estimate\nchars_per_token = 4\n").unwrap();
        let before = fs::read_to_string(&broken).unwrap();
        assert!(write_profile_divisors(&broken, &profiles).is_err());
        assert_eq!(fs::read_to_string(&broken).unwrap(), before);

        let nested = dir.join("a").join("b").join("config.toml");
        assert!(write_profile_divisors(&nested, &profiles).unwrap());
        assert_eq!(
            parse(&fs::read_to_string(&nested).unwrap())
                .unwrap()
                .estimate
                .profiles,
            profiles
        );

        let _ = fs::remove_dir_all(&dir);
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
