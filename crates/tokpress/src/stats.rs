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

    fn parse(value: &str) -> Option<Self> {
        match value {
            "trim" => Some(Self::Trim),
            "proxy" => Some(Self::Proxy),
            _ => None,
        }
    }
}

/// One measured request or filter run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatsEntry {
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
            source,
            kind: kind.into(),
            before_tokens,
            after_tokens,
            before_bytes,
            after_bytes,
            tool_outputs: 0,
            pruned_results: 0,
            deduped_reads: 0,
        }
    }

    fn to_json(&self, timestamp: u64) -> String {
        json!({
            "v": STORE_VERSION,
            "ts": timestamp,
            "source": self.source.as_str(),
            "kind": self.kind,
            "before_tokens": self.before_tokens,
            "after_tokens": self.after_tokens,
            "before_bytes": self.before_bytes,
            "after_bytes": self.after_bytes,
            "tool_outputs": self.tool_outputs,
            "pruned_results": self.pruned_results,
            "deduped_reads": self.deduped_reads,
        })
        .to_string()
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
        let line = entry.to_json(timestamp);

        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // Usage data is private by default on Unix.
            options.mode(0o600);
        }
        let mut file = options.open(&self.path)?;
        file.write_all(line.as_bytes())?;
        file.write_all(b"\n")?;
        file.flush()
    }

    /// Read and aggregate every valid entry. A missing file is an empty store.
    pub fn read(&self) -> io::Result<ReadOutcome> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error),
        };

        let mut summary = Summary::default();
        for line in text.lines() {
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<Value>(line)
                .ok()
                .and_then(|value| parse_entry(&value))
            {
                Some(entry) => summary.add(&entry),
                None => summary.skipped += 1,
            }
        }
        summary.sorted();
        Ok(ReadOutcome { summary })
    }
}

/// Result of reading the store.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReadOutcome {
    pub summary: Summary,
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
}

impl Totals {
    pub fn saved_tokens(&self) -> usize {
        self.before_tokens.saturating_sub(self.after_tokens)
    }

    pub fn saved_bytes(&self) -> usize {
        self.before_bytes.saturating_sub(self.after_bytes)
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
    }
}

/// Totals for one compressor kind or proxy route.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindTotals {
    pub kind: String,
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
    }

    /// Sort kind groups once after reading.
    pub fn sorted(&mut self) {
        self.by_kind.sort_by(|left, right| {
            right
                .totals
                .saved_tokens()
                .cmp(&left.totals.saved_tokens())
                .then_with(|| left.kind.cmp(&right.kind))
        });
    }

    /// Stable JSON report.
    pub fn to_json(&self, path: &Path) -> String {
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
            "trim": trim,
            "proxy": proxy,
            "by_kind": kinds,
            "skipped_lines": self.skipped,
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
        source,
        kind,
        before_tokens: number(value, "before_tokens")?,
        after_tokens: number(value, "after_tokens")?,
        before_bytes: number(value, "before_bytes")?,
        after_bytes: number(value, "after_bytes")?,
        tool_outputs: number(value, "tool_outputs").unwrap_or(0),
        pruned_results: number(value, "pruned_results").unwrap_or(0),
        deduped_reads: number(value, "deduped_reads").unwrap_or(0),
    })
}

fn number(value: &Value, key: &str) -> Option<usize> {
    let number = value.get(key)?.as_u64()?;
    usize::try_from(number).ok()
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
        let line = entry(Source::Proxy, "/v1/messages", 10, 5).to_json(1);
        assert!(!line.contains("body"));
        assert!(!line.contains("header"));
        assert!(!line.contains("key"));
        assert!(line.contains("\"v\":1"));
    }
}
