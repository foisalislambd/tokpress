//! Local cumulative savings store (`tokpress stats`).
//!
//! Measurements are appended as one small JSON object per line (JSONL) so the
//! store stays dependency-free, append-only and resilient: a partially written
//! or corrupt line is skipped when reading instead of breaking the command.
//!
//! Nothing sensitive is stored. Entries contain only a source label, a
//! compressor kind or request route, sizes and edit counts. Request bodies,
//! headers, prompts and credentials are never written.

use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::config;
use crate::tokens;

/// Current on-disk schema version.
pub const STORE_VERSION: u64 = 1;

/// Where a measurement came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The `trim` CLI filter.
    Trim,
    /// The HTTP proxy.
    Proxy,
}

impl Source {
    /// Stable lower-case name used in the store and in reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Trim => "trim",
            Self::Proxy => "proxy",
        }
    }

    /// Parse the stable name used in the store and on the command line.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "trim" => Some(Self::Trim),
            "proxy" => Some(Self::Proxy),
            _ => None,
        }
    }
}

/// Token usage reported by the upstream provider for one request.
///
/// These are the provider's own counts, not tokpress estimates. They are only
/// present for proxy responses that actually carried a usage object (or, for
/// streaming, usage events). A provider may omit fields it does not support,
/// so each missing field is stored as zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TokenUsage {
    /// Provider-reported input/prompt tokens.
    pub input_tokens: usize,
    /// Provider-reported output/completion tokens.
    pub output_tokens: usize,
    /// Provider-reported input tokens served from its prompt cache.
    pub cached_input_tokens: usize,
}

impl TokenUsage {
    /// Build a usage record.
    pub fn new(input_tokens: usize, output_tokens: usize, cached_input_tokens: usize) -> Self {
        Self {
            input_tokens,
            output_tokens,
            cached_input_tokens,
        }
    }

    /// Merge a later usage event into this one. Providers report cumulative
    /// counts, so the largest value seen wins; this also tolerates streamed
    /// events that only carry a subset of fields.
    pub fn merge(self, later: Self) -> Self {
        Self {
            input_tokens: self.input_tokens.max(later.input_tokens),
            output_tokens: self.output_tokens.max(later.output_tokens),
            cached_input_tokens: self.cached_input_tokens.max(later.cached_input_tokens),
        }
    }
}

/// One measured request or filter run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatsEntry {
    /// Unix seconds when the measurement was recorded; zero until stamped.
    pub ts: u64,
    pub source: Source,
    /// Compressor kind (`trim`) or request route (`proxy`).
    pub kind: String,
    pub before_tokens: usize,
    pub after_tokens: usize,
    pub before_bytes: usize,
    pub after_bytes: usize,
    pub tool_outputs: usize,
    pub pruned_results: usize,
    pub deduped_reads: usize,
    /// ASCII characters per estimated token used for this measurement.
    /// Older entries without the field are read as the default (4).
    pub divisor: usize,
    /// Provider-reported usage, when the response exposed it.
    pub usage: Option<TokenUsage>,
    /// Short provider label for proxy requests (for example `openrouter`).
    /// Trim entries and old records have none.
    pub provider: Option<String>,
    /// Model label from the request's `model` field, lower-cased.
    pub model: Option<String>,
}

impl StatsEntry {
    /// Build an entry with zero edit counts.
    pub fn new(
        source: Source,
        kind: impl Into<String>,
        before_tokens: usize,
        after_tokens: usize,
        before_bytes: usize,
        after_bytes: usize,
    ) -> Self {
        Self {
            ts: 0,
            source,
            kind: kind.into(),
            before_tokens,
            after_tokens,
            before_bytes,
            after_bytes,
            tool_outputs: 0,
            pruned_results: 0,
            deduped_reads: 0,
            divisor: tokens::DEFAULT_CHARS_PER_TOKEN,
            usage: None,
            provider: None,
            model: None,
        }
    }

    /// Attach the provider and model labels used for profile grouping.
    pub fn with_profile(mut self, provider: Option<&str>, model: Option<&str>) -> Self {
        self.provider = provider.and_then(tokens::sanitize_profile_label);
        self.model = model.and_then(tokens::sanitize_profile_label);
        self
    }

    /// Grouping label (`provider/model` or `provider`) for this entry.
    pub fn profile_label(&self) -> Option<String> {
        tokens::profile_label(self.provider.as_deref(), self.model.as_deref())
    }

    /// Return a copy stamped with `ts` (Unix seconds) for storage.
    pub fn with_timestamp(mut self, ts: u64) -> Self {
        self.ts = ts;
        self
    }

    /// Attach provider-reported usage (proxy responses only).
    pub fn with_usage(mut self, usage: Option<TokenUsage>) -> Self {
        self.usage = usage;
        self
    }

    /// Record which estimator divisor produced the token counts.
    pub fn with_divisor(mut self, divisor: usize) -> Self {
        self.divisor = tokens::sanitize_chars_per_token(divisor);
        self
    }

    fn to_json(&self) -> String {
        let mut value = json!({
            "v": STORE_VERSION,
            "ts": self.ts,
            "source": self.source.as_str(),
            "kind": self.kind,
            "before_tokens": self.before_tokens,
            "after_tokens": self.after_tokens,
            "before_bytes": self.before_bytes,
            "after_bytes": self.after_bytes,
            "tool_outputs": self.tool_outputs,
            "pruned_results": self.pruned_results,
            "deduped_reads": self.deduped_reads,
            "divisor": self.divisor,
        });
        if let Some(usage) = self.usage {
            value["usage"] = json!({
                "input_tokens": usage.input_tokens,
                "output_tokens": usage.output_tokens,
                "cached_input_tokens": usage.cached_input_tokens,
            });
        }
        if let Some(provider) = &self.provider {
            value["provider"] = json!(provider);
        }
        if let Some(model) = &self.model {
            value["model"] = json!(model);
        }
        value.to_string()
    }

    /// Stable CSV header for exports. Contains only sizes, labels and counts.
    /// The three usage columns are empty when the provider reported no usage;
    /// the two profile columns are empty for trim entries and old records.
    pub const CSV_HEADER: &'static str = "timestamp,source,kind,before_tokens,after_tokens,before_bytes,after_bytes,tool_outputs,pruned_results,deduped_reads,usage_input_tokens,usage_output_tokens,usage_cached_input_tokens,provider,model";

    /// One CSV row for this entry.
    pub fn to_csv(&self) -> String {
        let (input, output, cached) = match self.usage {
            Some(usage) => (
                usage.input_tokens.to_string(),
                usage.output_tokens.to_string(),
                usage.cached_input_tokens.to_string(),
            ),
            None => (String::new(), String::new(), String::new()),
        };
        [
            self.ts.to_string(),
            self.source.as_str().to_string(),
            csv_field(&self.kind),
            self.before_tokens.to_string(),
            self.after_tokens.to_string(),
            self.before_bytes.to_string(),
            self.after_bytes.to_string(),
            self.tool_outputs.to_string(),
            self.pruned_results.to_string(),
            self.deduped_reads.to_string(),
            input,
            output,
            cached,
            self.provider.as_deref().map(csv_field).unwrap_or_default(),
            self.model.as_deref().map(csv_field).unwrap_or_default(),
        ]
        .join(",")
    }
}

fn csv_field(value: &str) -> String {
    if value
        .bytes()
        .any(|byte| matches!(byte, b',' | b'"' | b'\n' | b'\r'))
    {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// A query-time filter for `tokpress stats`. All set conditions must match.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatsFilter {
    /// Only entries from this source.
    pub source: Option<Source>,
    /// Only entries with exactly this compressor kind or request route.
    pub kind: Option<String>,
    /// Only entries recorded at or after this Unix timestamp (inclusive).
    pub since: Option<u64>,
}

impl StatsFilter {
    /// Whether any condition is set.
    pub fn is_active(&self) -> bool {
        self.source.is_some() || self.kind.is_some() || self.since.is_some()
    }

    /// Check one entry against every set condition.
    pub fn matches(&self, entry: &StatsEntry) -> bool {
        self.source.is_none_or(|source| source == entry.source)
            && self.kind.as_deref().is_none_or(|kind| kind == entry.kind)
            && self.since.is_none_or(|since| entry.ts >= since)
    }
}

/// An append-only JSONL store at a fixed path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatsStore {
    path: PathBuf,
}

impl StatsStore {
    /// Create a handle for `path`. The file is only touched on write.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The store path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Append one measurement.
    ///
    /// Callers treat failures as non-fatal: measurement must never break a
    /// request or a filter run.
    pub fn record(&self, entry: &StatsEntry) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        let line = entry.clone().with_timestamp(timestamp).to_json();

        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // Usage data is private by default on Unix.
            options.mode(0o600);
        }
        let mut file = options.open(&self.path)?;
        // Append the record and its newline in one write. With `O_APPEND` this
        // keeps a line from being split by another process or thread writing at
        // the same time, which would otherwise produce two corrupt JSONL lines.
        let mut record = line;
        record.push('\n');
        file.write_all(record.as_bytes())?;
        file.flush()
    }

    /// Read and aggregate every valid entry. A missing file is an empty store.
    pub fn read(&self) -> io::Result<ReadOutcome> {
        self.read_filtered(&StatsFilter::default())
    }

    /// Read entries matching `filter`, in file order, and aggregate them.
    ///
    /// Malformed lines are counted in `summary.skipped`; valid lines excluded
    /// by the filter are counted in `filtered`.
    pub fn read_filtered(&self, filter: &StatsFilter) -> io::Result<ReadOutcome> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error),
        };

        let mut summary = Summary::default();
        let mut entries = Vec::new();
        let mut filtered = 0;
        for line in text.lines() {
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<Value>(line)
                .ok()
                .and_then(|value| parse_entry(&value))
            {
                Some(entry) if filter.matches(&entry) => {
                    summary.add(&entry);
                    entries.push(entry);
                }
                Some(_) => filtered += 1,
                None => summary.skipped += 1,
            }
        }
        summary.sorted();
        Ok(ReadOutcome {
            summary,
            entries,
            filtered,
        })
    }
}

/// Result of reading the store.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReadOutcome {
    /// Aggregates for the entries that matched the filter.
    pub summary: Summary,
    /// Matching entries in file order, used by CSV exports.
    pub entries: Vec<StatsEntry>,
    /// Valid entries excluded by the filter.
    pub filtered: usize,
}

/// Totals for one group (all entries, one source, or one kind).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub requests: usize,
    pub before_tokens: usize,
    pub after_tokens: usize,
    pub before_bytes: usize,
    pub after_bytes: usize,
    pub tool_outputs: usize,
    pub pruned_results: usize,
    pub deduped_reads: usize,
    /// Requests whose response carried provider-reported usage.
    pub usage_requests: usize,
    pub usage_input_tokens: usize,
    pub usage_output_tokens: usize,
    pub usage_cached_input_tokens: usize,
    /// Sum of the tokpress estimate for those same requests, used to check
    /// how close the heuristic is to the provider's own input count.
    pub usage_estimated_tokens: usize,
    /// Sum of `divisor * estimate` for requests with usage. Dividing this by
    /// `usage_input_tokens` gives the divisor that would have matched the
    /// provider's input counts most closely.
    pub usage_divisor_estimate: u64,
}

impl Totals {
    pub fn saved_tokens(&self) -> usize {
        self.before_tokens.saturating_sub(self.after_tokens)
    }

    pub fn saved_bytes(&self) -> usize {
        self.before_bytes.saturating_sub(self.after_bytes)
    }

    /// Provider input tokens divided by the tokpress estimate, rounded to two
    /// decimals. Zero when no comparable request has been recorded.
    pub fn actual_to_estimate_ratio(&self) -> f64 {
        if self.usage_estimated_tokens == 0 || self.usage_input_tokens == 0 {
            0.0
        } else {
            ((self.usage_input_tokens as f64) * 100.0 / (self.usage_estimated_tokens as f64))
                .round()
                / 100.0
        }
    }

    /// Divisor that would have matched the provider's input counts most
    /// closely, based on the divisors recorded with each request.
    ///
    /// Returns `None` until at least one request carries provider usage.
    pub fn suggested_chars_per_token(&self) -> Option<usize> {
        if self.usage_estimated_tokens == 0 || self.usage_input_tokens == 0 {
            return None;
        }
        let suggestion =
            (self.usage_divisor_estimate as f64 / self.usage_input_tokens as f64).round() as usize;
        Some(tokens::sanitize_chars_per_token(suggestion))
    }

    fn add(&mut self, entry: &StatsEntry) {
        self.requests += 1;
        self.before_tokens = self.before_tokens.saturating_add(entry.before_tokens);
        self.after_tokens = self.after_tokens.saturating_add(entry.after_tokens);
        self.before_bytes = self.before_bytes.saturating_add(entry.before_bytes);
        self.after_bytes = self.after_bytes.saturating_add(entry.after_bytes);
        self.tool_outputs = self.tool_outputs.saturating_add(entry.tool_outputs);
        self.pruned_results = self.pruned_results.saturating_add(entry.pruned_results);
        self.deduped_reads = self.deduped_reads.saturating_add(entry.deduped_reads);
        if let Some(usage) = entry.usage {
            self.usage_requests += 1;
            self.usage_input_tokens = self.usage_input_tokens.saturating_add(usage.input_tokens);
            self.usage_output_tokens = self.usage_output_tokens.saturating_add(usage.output_tokens);
            self.usage_cached_input_tokens = self
                .usage_cached_input_tokens
                .saturating_add(usage.cached_input_tokens);
            self.usage_estimated_tokens = self
                .usage_estimated_tokens
                .saturating_add(entry.after_tokens);
            self.usage_divisor_estimate = self
                .usage_divisor_estimate
                .saturating_add((entry.divisor as u64).saturating_mul(entry.after_tokens as u64));
        }
    }
}

/// Totals for one compressor kind or proxy route.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindTotals {
    pub kind: String,
    pub totals: Totals,
}

/// Totals for one provider/model profile (proxy entries only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileTotals {
    /// `provider/model`, or `provider` when the request did not name a model.
    pub profile: String,
    pub provider: String,
    pub model: Option<String>,
    pub totals: Totals,
}

/// Aggregated store contents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub totals: Totals,
    pub trim: Totals,
    pub proxy: Totals,
    /// Sorted by saved tokens (descending), then kind name.
    pub by_kind: Vec<KindTotals>,
    /// Proxy entries grouped by provider/model, sorted by saved tokens.
    pub by_profile: Vec<ProfileTotals>,
    /// Lines that could not be parsed (corrupt or from another version).
    pub skipped: usize,
}

impl Summary {
    fn add(&mut self, entry: &StatsEntry) {
        self.totals.add(entry);
        match entry.source {
            Source::Trim => self.trim.add(entry),
            Source::Proxy => self.proxy.add(entry),
        }
        match self.by_kind.iter_mut().find(|item| item.kind == entry.kind) {
            Some(item) => item.totals.add(entry),
            None => self.by_kind.push(KindTotals {
                kind: entry.kind.clone(),
                totals: {
                    let mut totals = Totals::default();
                    totals.add(entry);
                    totals
                },
            }),
        }
        if let (Some(profile), Some(provider)) = (entry.profile_label(), entry.provider.clone()) {
            match self
                .by_profile
                .iter_mut()
                .find(|item| item.profile == profile)
            {
                Some(item) => item.totals.add(entry),
                None => self.by_profile.push(ProfileTotals {
                    profile,
                    provider,
                    model: entry.model.clone(),
                    totals: {
                        let mut totals = Totals::default();
                        totals.add(entry);
                        totals
                    },
                }),
            }
        }
    }

    /// Sort kind and profile groups once after reading.
    pub fn sorted(&mut self) {
        self.by_kind.sort_by(|left, right| {
            right
                .totals
                .saved_tokens()
                .cmp(&left.totals.saved_tokens())
                .then_with(|| left.kind.cmp(&right.kind))
        });
        self.by_profile.sort_by(|left, right| {
            right
                .totals
                .saved_tokens()
                .cmp(&left.totals.saved_tokens())
                .then_with(|| left.profile.cmp(&right.profile))
        });
    }

    /// Stable JSON report without filters.
    pub fn to_json(&self, path: &Path) -> String {
        self.to_json_filtered(path, &StatsFilter::default(), 0)
    }

    /// Stable JSON report including the active filter and its exclusion count.
    pub fn to_json_filtered(&self, path: &Path, filter: &StatsFilter, filtered: usize) -> String {
        let trim = totals_json(&self.trim);
        let proxy = totals_json(&self.proxy);
        let kinds: Vec<Value> = self
            .by_kind
            .iter()
            .map(|item| {
                let mut value = totals_json(&item.totals);
                value["kind"] = json!(item.kind.clone());
                value
            })
            .collect();
        let profiles: Vec<Value> = self
            .by_profile
            .iter()
            .map(|item| {
                let mut value = totals_json(&item.totals);
                value["profile"] = json!(item.profile.clone());
                value["provider"] = json!(item.provider.clone());
                value["model"] = json!(item.model.clone());
                value
            })
            .collect();
        json!({
            "path": path.display().to_string(),
            "requests": self.totals.requests,
            "before_tokens": self.totals.before_tokens,
            "after_tokens": self.totals.after_tokens,
            "saved_tokens": self.totals.saved_tokens(),
            "saved_percent": percent(self.totals.saved_tokens(), self.totals.before_tokens),
            "before_bytes": self.totals.before_bytes,
            "after_bytes": self.totals.after_bytes,
            "saved_bytes": self.totals.saved_bytes(),
            "bytes_saved_percent": percent(self.totals.saved_bytes(), self.totals.before_bytes),
            "tool_outputs": self.totals.tool_outputs,
            "pruned_results": self.totals.pruned_results,
            "deduped_reads": self.totals.deduped_reads,
            "usage": usage_json(&self.totals),
            "trim": trim,
            "proxy": proxy,
            "by_kind": kinds,
            "by_profile": profiles,
            "skipped_lines": self.skipped,
            "filtered_lines": filtered,
            "filters": json!({
                "source": filter.source.map(|source| source.as_str()),
                "kind": filter.kind,
                "since": filter.since,
            }),
        })
        .to_string()
    }
}

fn totals_json(totals: &Totals) -> Value {
    json!({
        "requests": totals.requests,
        "before_tokens": totals.before_tokens,
        "after_tokens": totals.after_tokens,
        "saved_tokens": totals.saved_tokens(),
        "saved_percent": percent(totals.saved_tokens(), totals.before_tokens),
        "before_bytes": totals.before_bytes,
        "after_bytes": totals.after_bytes,
        "saved_bytes": totals.saved_bytes(),
        "bytes_saved_percent": percent(totals.saved_bytes(), totals.before_bytes),
        "tool_outputs": totals.tool_outputs,
        "pruned_results": totals.pruned_results,
        "deduped_reads": totals.deduped_reads,
        "usage": usage_json(totals),
    })
}

/// Provider usage and estimator-calibration fields for one totals group.
fn usage_json(totals: &Totals) -> Value {
    json!({
        "requests": totals.usage_requests,
        "input_tokens": totals.usage_input_tokens,
        "output_tokens": totals.usage_output_tokens,
        "cached_input_tokens": totals.usage_cached_input_tokens,
        "estimated_input_tokens": totals.usage_estimated_tokens,
        "actual_to_estimate_ratio": totals.actual_to_estimate_ratio(),
        "suggested_chars_per_token": totals.suggested_chars_per_token(),
    })
}

/// Percentage saved, rounded to one decimal place. Zero before-size is 0%.
pub fn percent(saved: usize, before: usize) -> f64 {
    if before == 0 {
        0.0
    } else {
        ((saved as f64) * 1000.0 / (before as f64)).round() / 10.0
    }
}

fn parse_entry(value: &Value) -> Option<StatsEntry> {
    if value.get("v")?.as_u64()? != STORE_VERSION {
        return None;
    }
    let source = Source::parse(value.get("source")?.as_str()?)?;
    let kind = value.get("kind")?.as_str()?.to_string();
    Some(StatsEntry {
        ts: value.get("ts").and_then(Value::as_u64).unwrap_or(0),
        source,
        kind,
        before_tokens: number(value, "before_tokens")?,
        after_tokens: number(value, "after_tokens")?,
        before_bytes: number(value, "before_bytes")?,
        after_bytes: number(value, "after_bytes")?,
        tool_outputs: number(value, "tool_outputs").unwrap_or(0),
        pruned_results: number(value, "pruned_results").unwrap_or(0),
        deduped_reads: number(value, "deduped_reads").unwrap_or(0),
        divisor: tokens::sanitize_chars_per_token(
            number(value, "divisor").unwrap_or(tokens::DEFAULT_CHARS_PER_TOKEN),
        ),
        usage: parse_usage(value.get("usage")),
        provider: value
            .get("provider")
            .and_then(Value::as_str)
            .and_then(tokens::sanitize_profile_label),
        model: value
            .get("model")
            .and_then(Value::as_str)
            .and_then(tokens::sanitize_profile_label),
    })
}

fn parse_usage(value: Option<&Value>) -> Option<TokenUsage> {
    let value = value?;
    let input = number(value, "input_tokens");
    let output = number(value, "output_tokens");
    let cached = number(value, "cached_input_tokens");
    if input.is_none() && output.is_none() && cached.is_none() {
        return None;
    }
    Some(TokenUsage::new(
        input.unwrap_or(0),
        output.unwrap_or(0),
        cached.unwrap_or(0),
    ))
}

fn number(value: &Value, key: &str) -> Option<usize> {
    let number = value.get(key)?.as_u64()?;
    usize::try_from(number).ok()
}

/// Parse a relative time window: a non-negative count with an optional unit.
///
/// Units are seconds (`s`), minutes (`m`), hours (`h`), days (`d`) and weeks
/// (`w`); a bare number means seconds. Overflow fails instead of wrapping.
pub fn parse_duration(value: &str) -> Result<u64, String> {
    let value = value.trim();
    let invalid = || {
        format!("invalid duration `{value}` (expected a non-negative number with an optional s/m/h/d/w suffix)")
    };
    let (digits, multiplier) = match value.as_bytes().last().copied() {
        Some(b's') => (&value[..value.len() - 1], 1),
        Some(b'm') => (&value[..value.len() - 1], 60),
        Some(b'h') => (&value[..value.len() - 1], 3600),
        Some(b'd') => (&value[..value.len() - 1], 86_400),
        Some(b'w') => (&value[..value.len() - 1], 604_800),
        _ => (value, 1),
    };
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid());
    }
    let count = digits.parse::<u64>().map_err(|_| invalid())?;
    count
        .checked_mul(multiplier)
        .ok_or_else(|| format!("invalid duration `{value}` (too large)"))
}

/// Earliest accepted Unix timestamp for a window ending at `now`.
pub fn cutoff(now: u64, duration_seconds: u64) -> u64 {
    now.saturating_sub(duration_seconds)
}

/// Resolve the store path.
///
/// Precedence: `TOKPRESS_STATS_PATH` > configured path > `TOKPRESS_DATA_DIR` >
/// `$XDG_DATA_HOME` > `$HOME/.local/share`.
pub fn resolve_path(configured: Option<&Path>) -> Option<PathBuf> {
    if let Some(value) = env::var_os("TOKPRESS_STATS_PATH").filter(|value| !value.is_empty()) {
        let value = value.to_string_lossy();
        return Some(config::expand_tilde(value.as_ref()));
    }
    if let Some(path) = configured {
        return Some(path.to_path_buf());
    }
    default_path(
        env::var_os("TOKPRESS_DATA_DIR").as_deref(),
        env::var_os("XDG_DATA_HOME").as_deref(),
        env::var_os("HOME").as_deref(),
    )
}

/// Compute the default store path from already-read directory variables.
pub fn default_path(
    data_dir: Option<&std::ffi::OsStr>,
    xdg_data_home: Option<&std::ffi::OsStr>,
    home: Option<&std::ffi::OsStr>,
) -> Option<PathBuf> {
    if let Some(dir) = data_dir.filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(dir).join("stats.jsonl"));
    }
    if let Some(dir) = xdg_data_home.filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(dir).join("tokpress").join("stats.jsonl"));
    }
    home.filter(|value| !value.is_empty()).map(|home| {
        PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("tokpress")
            .join("stats.jsonl")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir() -> PathBuf {
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = env::temp_dir().join(format!("tokpress-stats-unit-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn entry(source: Source, kind: &str, before: usize, after: usize) -> StatsEntry {
        StatsEntry::new(source, kind, before, after, before * 4, after * 4)
    }

    #[test]
    fn source_round_trips() {
        for source in [Source::Trim, Source::Proxy] {
            assert_eq!(Source::parse(source.as_str()), Some(source));
        }
        assert_eq!(Source::parse("other"), None);
    }

    #[test]
    fn records_and_aggregates_entries() {
        let dir = temp_dir();
        let store = StatsStore::new(dir.join("nested").join("stats.jsonl"));
        store
            .record(&entry(Source::Trim, "cargo", 100, 40))
            .unwrap();
        store
            .record(&entry(Source::Proxy, "/v1/chat/completions", 200, 100))
            .unwrap();

        let mut outcome = store.read().unwrap();
        outcome.summary.sorted();
        let summary = outcome.summary;
        assert_eq!(summary.totals.requests, 2);
        assert_eq!(summary.totals.before_tokens, 300);
        assert_eq!(summary.totals.after_tokens, 140);
        assert_eq!(summary.totals.saved_tokens(), 160);
        assert_eq!(summary.totals.saved_bytes(), 640);
        assert_eq!(summary.trim.requests, 1);
        assert_eq!(summary.proxy.requests, 1);
        assert_eq!(summary.by_kind.len(), 2);
        assert_eq!(summary.by_kind[0].kind, "/v1/chat/completions");
        assert_eq!(summary.by_kind[1].kind, "cargo");
        assert_eq!(summary.skipped, 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn provider_usage_round_trips_and_aggregates() {
        let dir = temp_dir();
        let store = StatsStore::new(dir.join("stats.jsonl"));
        let usage = TokenUsage::new(120, 30, 64);
        store
            .record(&entry(Source::Proxy, "/v1/chat/completions", 200, 100).with_usage(Some(usage)))
            .unwrap();
        store
            .record(
                &entry(Source::Proxy, "/v1/chat/completions", 80, 40)
                    .with_usage(Some(TokenUsage::new(50, 10, 0))),
            )
            .unwrap();
        store
            .record(&entry(Source::Proxy, "/v1/chat/completions", 10, 10))
            .unwrap();

        let outcome = store.read().unwrap();
        let summary = outcome.summary;
        assert_eq!(summary.totals.requests, 3);
        assert_eq!(summary.totals.usage_requests, 2);
        assert_eq!(summary.totals.usage_input_tokens, 170);
        assert_eq!(summary.totals.usage_output_tokens, 40);
        assert_eq!(summary.totals.usage_cached_input_tokens, 64);
        assert_eq!(summary.totals.usage_estimated_tokens, 140);
        assert_eq!(summary.totals.actual_to_estimate_ratio(), 1.21);

        let value: Value =
            serde_json::from_str(&summary.to_json(Path::new("/tmp/stats.jsonl"))).unwrap();
        assert_eq!(value["usage"]["requests"], 2);
        assert_eq!(value["usage"]["input_tokens"], 170);
        assert_eq!(value["usage"]["estimated_input_tokens"], 140);
        assert_eq!(value["usage"]["actual_to_estimate_ratio"], 1.21);
        assert_eq!(value["proxy"]["usage"]["output_tokens"], 40);

        let mut with_usage =
            entry(Source::Proxy, "/v1/messages", 10, 5).with_usage(Some(TokenUsage::new(9, 4, 3)));
        with_usage.ts = 77;
        assert!(with_usage.to_csv().ends_with("10,5,40,20,0,0,0,9,4,3,,"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn provider_model_profiles_round_trip_and_group_usage() {
        let dir = temp_dir();
        let store = StatsStore::new(dir.join("stats.jsonl"));

        for _ in 0..2 {
            store
                .record(
                    &entry(Source::Proxy, "/v1/chat/completions", 200, 100)
                        .with_divisor(4)
                        .with_usage(Some(TokenUsage::new(150, 10, 0)))
                        .with_profile(Some("OpenAI"), Some("GPT-4o")),
                )
                .unwrap();
        }
        store
            .record(
                &entry(Source::Proxy, "/v1/messages", 300, 100)
                    .with_divisor(4)
                    .with_usage(Some(TokenUsage::new(50, 5, 0)))
                    .with_profile(Some("anthropic"), Some("claude-3.5-sonnet")),
            )
            .unwrap();
        // A trim entry has no profile and must not create a group.
        store
            .record(&entry(Source::Trim, "cargo", 100, 40))
            .unwrap();
        // An old line without provider/model still reads.
        store
            .record(&entry(Source::Proxy, "/v1/chat/completions", 10, 10))
            .unwrap();

        let mut outcome = store.read().unwrap();
        outcome.summary.sorted();
        let summary = outcome.summary;
        assert_eq!(summary.by_profile.len(), 2);
        let openai = summary
            .by_profile
            .iter()
            .find(|item| item.profile == "openai/gpt-4o")
            .expect("openai profile");
        assert_eq!(openai.provider, "openai");
        assert_eq!(openai.model.as_deref(), Some("gpt-4o"));
        assert_eq!(openai.totals.requests, 2);
        assert_eq!(openai.totals.usage_input_tokens, 300);
        assert_eq!(openai.totals.suggested_chars_per_token(), Some(3));

        let anthropic = summary
            .by_profile
            .iter()
            .find(|item| item.profile == "anthropic/claude-3.5-sonnet")
            .expect("anthropic profile");
        assert_eq!(anthropic.totals.suggested_chars_per_token(), Some(8));
        assert!(summary
            .by_profile
            .iter()
            .all(|item| item.profile != "cargo"));

        let value: Value =
            serde_json::from_str(&summary.to_json(Path::new("/tmp/stats.jsonl"))).unwrap();
        assert_eq!(value["by_profile"].as_array().unwrap().len(), 2);
        let profiles = value["by_profile"].as_array().unwrap();
        let openai_json = profiles
            .iter()
            .find(|item| item["profile"] == "openai/gpt-4o")
            .expect("openai JSON");
        assert_eq!(openai_json["provider"], "openai");
        assert_eq!(openai_json["model"], "gpt-4o");
        assert_eq!(openai_json["usage"]["input_tokens"], 300);
        assert_eq!(openai_json["usage"]["suggested_chars_per_token"], 3);

        let csv = entry(Source::Proxy, "/v1/chat/completions", 10, 5)
            .with_profile(Some("OpenAI"), Some("GPT-4o"))
            .to_csv();
        assert!(csv.ends_with(",openai,gpt-4o"), "{csv}");
        assert!(!csv.contains("sk-"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn divisor_round_trips_and_calibration_suggests_a_weighted_value() {
        let dir = temp_dir();
        let store = StatsStore::new(dir.join("stats.jsonl"));

        // Two requests recorded with divisor 4 and one with divisor 8. Provider
        // input counts imply a divisor of about (4*100 + 4*100 + 8*50) / 250.
        store
            .record(
                &entry(Source::Proxy, "/v1/chat/completions", 200, 100)
                    .with_divisor(4)
                    .with_usage(Some(TokenUsage::new(100, 10, 0))),
            )
            .unwrap();
        store
            .record(
                &entry(Source::Proxy, "/v1/chat/completions", 200, 100)
                    .with_divisor(4)
                    .with_usage(Some(TokenUsage::new(100, 10, 0))),
            )
            .unwrap();
        store
            .record(
                &entry(Source::Proxy, "/v1/chat/completions", 100, 50)
                    .with_divisor(8)
                    .with_usage(Some(TokenUsage::new(50, 5, 0))),
            )
            .unwrap();

        let outcome = store.read().unwrap();
        let totals = outcome.summary.totals;
        assert_eq!(totals.usage_requests, 3);
        assert_eq!(totals.usage_estimated_tokens, 250);
        assert_eq!(totals.usage_divisor_estimate, 4 * 100 + 4 * 100 + 8 * 50);
        assert_eq!(totals.suggested_chars_per_token(), Some(5));

        let value: Value =
            serde_json::from_str(&outcome.summary.to_json(Path::new("/tmp/stats.jsonl"))).unwrap();
        assert_eq!(value["usage"]["suggested_chars_per_token"], 5);

        // The recorded divisor survives a JSON round trip, and old lines
        // without the field read as the default instead of being rejected.
        assert_eq!(outcome.entries[2].divisor, 8);
        fs::write(
            dir.join("legacy.jsonl"),
            "{\"v\":1,\"ts\":5,\"source\":\"proxy\",\"kind\":\"/v1/messages\",\
             \"before_tokens\":20,\"after_tokens\":10,\"before_bytes\":80,\
             \"after_bytes\":40,\"tool_outputs\":0,\"pruned_results\":0,\
             \"deduped_reads\":0,\"usage\":{\"input_tokens\":7,\
             \"output_tokens\":1,\"cached_input_tokens\":0}}\n",
        )
        .unwrap();
        let legacy = StatsStore::new(dir.join("legacy.jsonl")).read().unwrap();
        assert_eq!(legacy.entries[0].divisor, 4);
        assert_eq!(legacy.summary.totals.suggested_chars_per_token(), Some(6));

        // Without provider usage there is nothing to calibrate.
        assert_eq!(Totals::default().suggested_chars_per_token(), None);
        let mut no_usage = Summary::default();
        no_usage.add(&entry(Source::Proxy, "/v1/chat/completions", 10, 5));
        assert_eq!(no_usage.totals.suggested_chars_per_token(), None);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn entries_without_usage_still_parse_and_are_not_counted() {
        let dir = temp_dir();
        let path = dir.join("stats.jsonl");
        // A line written before usage accounting existed must remain readable.
        fs::write(
            &path,
            "{\"v\":1,\"ts\":5,\"source\":\"proxy\",\"kind\":\"/v1/messages\",\
             \"before_tokens\":20,\"after_tokens\":10,\"before_bytes\":80,\
             \"after_bytes\":40,\"tool_outputs\":0,\"pruned_results\":0,\
             \"deduped_reads\":0}\n",
        )
        .unwrap();
        let outcome = StatsStore::new(&path).read().unwrap();
        assert_eq!(outcome.summary.totals.requests, 1);
        assert_eq!(outcome.summary.totals.usage_requests, 0);
        assert_eq!(outcome.summary.totals.usage_input_tokens, 0);
        assert_eq!(outcome.summary.totals.actual_to_estimate_ratio(), 0.0);
        assert_eq!(outcome.entries[0].usage, None);
        assert_eq!(outcome.summary.skipped, 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_lines_are_skipped_not_fatal() {
        let dir = temp_dir();
        let path = dir.join("stats.jsonl");
        let store = StatsStore::new(&path);
        store.record(&entry(Source::Trim, "log", 10, 5)).unwrap();
        fs::write(
            &path,
            format!(
                "{}\nnot json\n{{\"v\":99}}\n\n",
                fs::read_to_string(&path).unwrap().trim_end()
            ),
        )
        .unwrap();

        let outcome = store.read().unwrap();
        assert_eq!(outcome.summary.totals.requests, 1);
        assert_eq!(outcome.summary.skipped, 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_store_reads_as_empty() {
        let dir = temp_dir();
        let outcome = StatsStore::new(dir.join("absent.jsonl")).read().unwrap();
        assert_eq!(outcome.summary, Summary::default());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn edit_counts_are_aggregated_and_reported() {
        let mut entry = entry(Source::Proxy, "/v1/messages", 100, 40);
        entry.tool_outputs = 2;
        entry.pruned_results = 1;
        entry.deduped_reads = 3;

        let mut summary = Summary::default();
        summary.add(&entry);
        assert_eq!(summary.totals.tool_outputs, 2);
        assert_eq!(summary.totals.pruned_results, 1);
        assert_eq!(summary.totals.deduped_reads, 3);

        let value: Value =
            serde_json::from_str(&summary.to_json(Path::new("/tmp/stats.jsonl"))).unwrap();
        assert_eq!(value["tool_outputs"], 2);
        assert_eq!(value["pruned_results"], 1);
        assert_eq!(value["deduped_reads"], 3);
    }

    #[test]
    fn json_report_has_stable_fields() {
        let mut summary = Summary::default();
        summary.add(&entry(Source::Trim, "cargo", 100, 40));
        let text = summary.to_json(Path::new("/tmp/stats.jsonl"));
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["requests"], 1);
        assert_eq!(value["saved_tokens"], 60);
        assert_eq!(value["saved_percent"], 60.0);
        assert_eq!(value["path"], "/tmp/stats.jsonl");
        assert_eq!(value["by_kind"][0]["kind"], "cargo");
        assert_eq!(value["by_kind"][0]["requests"], 1);
    }

    #[test]
    fn percentages_handle_zero_and_rounding() {
        assert_eq!(percent(0, 0), 0.0);
        assert_eq!(percent(1, 3), 33.3);
        assert_eq!(percent(2, 3), 66.7);
        assert_eq!(percent(3, 3), 100.0);
    }

    #[test]
    fn default_path_prefers_data_dir_then_xdg_then_home() {
        use std::ffi::OsStr;
        assert_eq!(
            default_path(
                Some(OsStr::new("/data")),
                Some(OsStr::new("/xdg")),
                Some(OsStr::new("/home/u"))
            ),
            Some(PathBuf::from("/data/stats.jsonl"))
        );
        assert_eq!(
            default_path(None, Some(OsStr::new("/xdg")), Some(OsStr::new("/home/u"))),
            Some(PathBuf::from("/xdg/tokpress/stats.jsonl"))
        );
        assert_eq!(
            default_path(None, None, Some(OsStr::new("/home/u"))),
            Some(PathBuf::from("/home/u/.local/share/tokpress/stats.jsonl"))
        );
        assert_eq!(default_path(None, None, None), None);
    }

    #[test]
    fn json_lines_never_contain_body_like_fields() {
        let line = entry(Source::Proxy, "/v1/messages", 10, 5)
            .with_timestamp(1)
            .to_json();
        assert!(!line.contains("body"));
        assert!(!line.contains("header"));
        assert!(!line.contains("key"));
        assert!(line.contains("\"v\":1"));
    }

    #[test]
    fn filters_by_source_and_kind_without_touching_malformed_counts() {
        let dir = temp_dir();
        let store = StatsStore::new(dir.join("stats.jsonl"));
        store
            .record(&entry(Source::Trim, "cargo", 100, 40))
            .unwrap();
        store.record(&entry(Source::Trim, "log", 30, 20)).unwrap();
        store
            .record(&entry(Source::Proxy, "/v1/chat/completions", 200, 100))
            .unwrap();

        let filter = StatsFilter {
            source: Some(Source::Trim),
            kind: Some("cargo".to_string()),
            ..StatsFilter::default()
        };
        assert!(filter.is_active());
        let outcome = store.read_filtered(&filter).unwrap();
        assert_eq!(outcome.entries.len(), 1);
        assert_eq!(outcome.entries[0].kind, "cargo");
        assert_eq!(outcome.summary.totals.requests, 1);
        assert_eq!(outcome.summary.totals.saved_tokens(), 60);
        assert_eq!(outcome.summary.by_kind.len(), 1);
        assert_eq!(outcome.filtered, 2);
        assert_eq!(outcome.summary.skipped, 0);

        let unfiltered = store.read().unwrap();
        assert!(!StatsFilter::default().is_active());
        assert_eq!(unfiltered.entries.len(), 3);
        assert_eq!(unfiltered.filtered, 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn since_filter_uses_recorded_timestamps() {
        let dir = temp_dir();
        let path = dir.join("stats.jsonl");
        let store = StatsStore::new(&path);
        // `record` stamps the current time; write fixed timestamps directly.
        fs::write(
            &path,
            format!(
                "{}\n{}\n",
                entry(Source::Trim, "cargo", 100, 40)
                    .with_timestamp(100)
                    .to_json(),
                entry(Source::Trim, "log", 100, 40)
                    .with_timestamp(200)
                    .to_json()
            ),
        )
        .unwrap();
        let filter = StatsFilter {
            since: Some(150),
            ..StatsFilter::default()
        };
        let outcome = store.read_filtered(&filter).unwrap();
        assert_eq!(outcome.entries.len(), 1);
        assert_eq!(outcome.entries[0].ts, 200);
        assert_eq!(outcome.entries[0].kind, "log");

        // A future cutoff excludes everything without becoming negative.
        let outcome = store
            .read_filtered(&StatsFilter {
                since: Some(u64::MAX),
                ..StatsFilter::default()
            })
            .unwrap();
        assert!(outcome.entries.is_empty());
        assert_eq!(outcome.filtered, 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn csv_export_has_stable_columns_and_escaped_kinds() {
        let mut entry = entry(Source::Proxy, "/v1/messages, \"batch\"", 100, 40);
        entry.tool_outputs = 2;
        let row = entry.to_csv();
        assert_eq!(
            row,
            "0,proxy,\"/v1/messages, \"\"batch\"\"\",100,40,400,160,2,0,0,,,,,"
        );
        assert!(row.starts_with("0,proxy,"));
        assert_eq!(StatsEntry::CSV_HEADER.matches(',').count(), 14);
        assert!(!row.contains("Authorization"));
        assert!(!row.contains("error[E0425]"));
    }

    #[test]
    fn filtered_json_reports_filters_and_exclusions() {
        let mut summary = Summary::default();
        summary.add(&entry(Source::Trim, "cargo", 100, 40));
        let filter = StatsFilter {
            source: Some(Source::Trim),
            ..StatsFilter::default()
        };
        let value: Value = serde_json::from_str(&summary.to_json_filtered(
            Path::new("/tmp/stats.jsonl"),
            &filter,
            3,
        ))
        .unwrap();
        assert_eq!(value["filters"]["source"], "trim");
        assert!(value["filters"]["kind"].is_null());
        assert!(value["filters"]["since"].is_null());
        assert_eq!(value["filtered_lines"], 3);
        assert_eq!(value["saved_tokens"], 60);

        let plain: Value =
            serde_json::from_str(&summary.to_json(Path::new("/tmp/stats.jsonl"))).unwrap();
        assert_eq!(plain["filtered_lines"], 0);
        assert!(plain["filters"]["source"].is_null());
    }

    #[test]
    fn durations_accept_units_and_reject_garbage_or_overflow() {
        assert_eq!(parse_duration("90"), Ok(90));
        assert_eq!(parse_duration("90s"), Ok(90));
        assert_eq!(parse_duration(" 2m "), Ok(120));
        assert_eq!(parse_duration("3h"), Ok(10_800));
        assert_eq!(parse_duration("2d"), Ok(172_800));
        assert_eq!(parse_duration("1w"), Ok(604_800));
        assert_eq!(parse_duration("0s"), Ok(0));
        for bad in [
            "",
            "s",
            "1x",
            "-1s",
            "1.5h",
            "18446744073709551616",
            "1000000000000000w",
        ] {
            assert!(parse_duration(bad).is_err(), "{bad} should be rejected");
        }
        assert_eq!(cutoff(1_000, 600), 400);
        assert_eq!(cutoff(10, 100), 0);
    }

    #[test]
    fn concurrent_records_keep_every_jsonl_line_intact() {
        let dir = temp_dir();
        let path = dir.join("stats.jsonl");
        let writers = 8;
        let per_writer = 25;
        let mut handles = Vec::new();
        for writer in 0..writers {
            let store = StatsStore::new(&path);
            handles.push(std::thread::spawn(move || {
                for index in 0..per_writer {
                    let kind = format!("worker-{writer}-{index}");
                    store
                        .record(&entry(Source::Proxy, &kind, writer + index + 1, index))
                        .expect("append");
                }
            }));
        }
        for handle in handles {
            handle.join().expect("writer thread");
        }

        let text = fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), writers * per_writer);
        for line in &lines {
            let value: Value = serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("corrupt JSONL line {line:?}: {error}"));
            assert_eq!(value["v"], STORE_VERSION);
        }
        let outcome = StatsStore::new(&path).read().unwrap();
        assert_eq!(outcome.summary.totals.requests, writers * per_writer);
        assert_eq!(outcome.summary.skipped, 0);
        let _ = fs::remove_dir_all(&dir);
    }
}
