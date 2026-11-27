//! Session-scoped `tokpress wrap` / `tokpress unwrap` (milestone M7b).
//!
//! `wrap` starts the session proxy when it is not already running, points
//! one tool at the local listener through environment variables and (where the
//! tool needs it) a temporary config, launches the tool, and undoes every
//! session-only change when the tool exits. It never installs the login
//! service and never changes persistent environment variables; that remains
//! `tokpress setup`'s job.
//!
//! A durable config edit is backed up under the private tokpress state
//! directory before it is written. If the wrapper process is killed, the
//! recorded state lets `tokpress unwrap <tool>` restore the previous bytes on
//! the next run.

use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::setup::{self, SetupPaths};

/// Tools that `tokpress wrap` knows how to launch.
pub const SUPPORTED_TOOLS: &[&str] = &[
    "opencode", "claude", "codex", "cline", "aider", "continue", "goose", "cursor",
];

const CURSOR_HINT: &str =
    "Cursor cannot be launched from a terminal; `tokpress wrap cursor` prints the base URLs to paste into its settings.";

/// A supported launcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Opencode,
    Claude,
    Codex,
    Cline,
    Aider,
    Continue,
    Goose,
    Cursor,
}

impl Tool {
    /// Parse a tool name (case-insensitive, `-`/`_` normalized).
    pub fn parse(name: &str) -> Option<Self> {
        let normalized = name.trim().to_ascii_lowercase().replace(['_', ' '], "-");
        match normalized.as_str() {
            "opencode" | "open-code" => Some(Self::Opencode),
            "claude" | "claude-code" => Some(Self::Claude),
            "codex" | "codex-cli" => Some(Self::Codex),
            "cline" => Some(Self::Cline),
            "aider" => Some(Self::Aider),
            "continue" | "cn" => Some(Self::Continue),
            "goose" => Some(Self::Goose),
            "cursor" => Some(Self::Cursor),
            _ => None,
        }
    }

    /// Canonical name used in messages and state files.
    pub fn name(self) -> &'static str {
        match self {
            Self::Opencode => "opencode",
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Cline => "cline",
            Self::Aider => "aider",
            Self::Continue => "continue",
            Self::Goose => "goose",
            Self::Cursor => "cursor",
        }
    }

    /// Executable names to try, in order.
    fn commands(self) -> &'static [&'static str] {
        match self {
            Self::Opencode => &["opencode"],
            Self::Claude => &["claude"],
            Self::Codex => &["codex"],
            Self::Cline => &["cline"],
            Self::Aider => &["aider"],
            Self::Continue => &["cn", "continue"],
            Self::Goose => &["goose"],
            // Cursor is not launched by tokpress.
            Self::Cursor => &[],
        }
    }

    fn install_hint(self) -> &'static str {
        match self {
            Self::Opencode => "install it from https://opencode.ai",
            Self::Claude => "install Claude Code from https://claude.com/claude-code",
            Self::Codex => "install the Codex CLI with `npm install -g @openai/codex`",
            Self::Cline => "install the Cline CLI, or use Cursor instructions instead",
            Self::Aider => "install Aider with `python -m pip install aider-install`",
            Self::Continue => "install the Continue CLI (`cn`) from https://continue.dev",
            Self::Goose => "install Goose from https://block.github.io/goose",
            Self::Cursor => "use the printed Cursor instructions",
        }
    }
}

/// Options for one `tokpress wrap` session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrapOptions {
    /// Local listener address, `host:port` (the same value as `serve --listen`).
    pub listen: String,
    /// Launch this executable instead of searching `PATH` for the tool.
    pub command: Option<String>,
    /// Arguments passed to the tool (after `--` on the command line).
    pub args: Vec<String>,
    /// Start the session proxy when nothing answers `/health`.
    pub start_proxy: bool,
}

impl Default for WrapOptions {
    fn default() -> Self {
        Self {
            listen: setup::DEFAULT_LISTEN.to_string(),
            command: None,
            args: Vec::new(),
            start_proxy: true,
        }
    }
}

/// Result of a wrap session.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct WrapOutcome {
    /// Exit code to return to the user (the tool's own code when it ran).
    pub exit_code: i32,
    /// Non-fatal restore/startup problems.
    pub warnings: Vec<String>,
}

/// Return the list of supported tools as one comma-separated line.
pub fn supported_tools_text() -> String {
    SUPPORTED_TOOLS.join(", ")
}

/// Base URLs exported to a wrapped tool's process tree.
///
/// OpenAI-style clients append `/v1` themselves, so they get the default
/// route. Anthropic clients append `/v1/messages`, therefore they need the
/// `anthropic` route prefix to reach the Anthropic upstream even when the
/// default upstream is OpenAI.
pub fn base_env_vars(listen: &str) -> Vec<(&'static str, String)> {
    let root = format!("http://{listen}");
    let openai = format!("{root}/v1");
    vec![
        ("OPENAI_BASE_URL", openai.clone()),
        ("OPENAI_API_BASE", openai),
        ("ANTHROPIC_BASE_URL", format!("{root}/anthropic")),
        ("ANTHROPIC_API_BASE", format!("{root}/anthropic")),
        ("OPENROUTER_BASE_URL", format!("{root}/openrouter/v1")),
        ("OPENROUTER_API_BASE", format!("{root}/openrouter/v1")),
        ("GEMINI_BASE_URL", format!("{root}/gemini/v1beta/openai")),
        ("GEMINI_API_BASE", format!("{root}/gemini/v1beta/openai")),
        (
            "GOOGLE_GEMINI_BASE_URL",
            format!("{root}/gemini/v1beta/openai"),
        ),
        ("GROQ_BASE_URL", format!("{root}/groq/v1")),
        ("DEEPSEEK_BASE_URL", format!("{root}/deepseek/v1")),
        ("TOGETHER_BASE_URL", format!("{root}/together/v1")),
    ]
}

/// Cursor can only be configured by hand. Return the copy-paste instructions.
pub fn cursor_instructions(listen: &str) -> String {
    let root = format!("http://{listen}");
    format!(
        "tokpress wrap: Cursor cannot be launched from a terminal.\n\
         In Cursor, open Settings -> Models and set the OpenAI API Base URL to:\n\
         \x20 {root}/v1\n\
         For Anthropic-compatible clients, set the base URL to:\n\
         \x20 {root}/anthropic\n\
         Start the proxy with `tokpress serve`, or run `tokpress setup` once for a\n\
         login service. Keys are forwarded untouched and never logged.\n"
    )
}

/// Run one wrapped session.
pub fn wrap<W: Write, E: Write>(
    tool: Tool,
    options: &WrapOptions,
    stdout: &mut W,
    stderr: &mut E,
) -> Result<WrapOutcome, String> {
    if tool == Tool::Cursor {
        let _ = write!(stdout, "{}", cursor_instructions(&options.listen));
        return Ok(WrapOutcome::default());
    }

    let paths = SetupPaths::discover()?;
    let mut outcome = WrapOutcome::default();

    // A previous session that was killed leaves its backup behind. Restore it
    // before a new session starts editing the same file.
    let restored = restore_session(&paths, tool.name())?;
    if !restored.is_empty() {
        let _ = writeln!(
            stderr,
            "tokpress wrap: restored {} file(s) from an interrupted {} session",
            restored.len(),
            tool.name()
        );
    }

    let mut proxy = if options.start_proxy && !health_ok(&options.listen) {
        let _ = writeln!(
            stdout,
            "tokpress wrap: starting a session proxy on http://{}",
            options.listen
        );
        Some(start_proxy(&options.listen)?)
    } else {
        if health_ok(&options.listen) {
            let _ = writeln!(
                stdout,
                "tokpress wrap: using the proxy already running on http://{}",
                options.listen
            );
        } else {
            let _ = writeln!(
                stderr,
                "tokpress wrap: warning: no proxy answers http://{}/health; the tool may not reach an upstream",
                options.listen
            );
        }
        None
    };

    let mut session = Session::new(&paths, tool.name());
    let prepared = prepare_config(tool, options, &paths, &mut session, stderr);
    if let Err(message) = prepared {
        cleanup(&mut session, &mut proxy, &mut outcome);
        return Err(message);
    }

    let executable = match resolve_executable(tool, options) {
        Ok(executable) => executable,
        Err(message) => {
            cleanup(&mut session, &mut proxy, &mut outcome);
            return Err(message);
        }
    };

    let _ = writeln!(
        stdout,
        "tokpress wrap: launching {} via http://{}",
        tool.name(),
        options.listen
    );
    let mut command = Command::new(&executable);
    command.args(&options.args);
    for (name, value) in base_env_vars(&options.listen) {
        command.env(name, value);
    }
    if let Some(dir) = session.continue_dir() {
        command.env("CONTINUE_GLOBAL_DIR", dir);
    }

    let status = command.status();
    cleanup(&mut session, &mut proxy, &mut outcome);
    for warning in &outcome.warnings {
        let _ = writeln!(stderr, "tokpress wrap: warning: {warning}");
    }

    let status = status.map_err(|error| format!("could not launch {}: {error}", tool.name()))?;
    outcome.exit_code = status.code().unwrap_or(1);
    Ok(outcome)
}

/// Restore a tool's previous config after an interrupted wrap.
pub fn unwrap<W: Write, E: Write>(
    tool: Tool,
    stdout: &mut W,
    stderr: &mut E,
) -> Result<(), String> {
    let paths = SetupPaths::discover()?;
    let restored = restore_session(&paths, tool.name())?;
    if restored.is_empty() {
        let _ = writeln!(
            stdout,
            "tokpress unwrap: no saved {} session to restore",
            tool.name()
        );
    } else {
        for path in restored {
            let _ = writeln!(stdout, "tokpress unwrap: restored {path}");
        }
        let _ = writeln!(
            stderr,
            "tokpress unwrap: {} session-only changes were undone",
            tool.name()
        );
    }
    Ok(())
}

fn prepare_config<E: Write>(
    tool: Tool,
    options: &WrapOptions,
    paths: &SetupPaths,
    session: &mut Session,
    stderr: &mut E,
) -> Result<(), String> {
    match tool {
        Tool::Continue => prepare_continue(paths, &options.listen, session, stderr),
        Tool::Cline => prepare_cline(paths, &options.listen, session, stderr),
        _ => Ok(()),
    }
}

fn prepare_cline<E: Write>(
    paths: &SetupPaths,
    listen: &str,
    session: &mut Session,
    stderr: &mut E,
) -> Result<(), String> {
    let path = paths.cline.clone();
    let base = format!("http://{listen}/v1");
    let existing = read_optional(&path)?;
    let Some(mut root) = parse_object(existing.as_deref(), &path, "Cline")? else {
        let _ = writeln!(
            stderr,
            "tokpress wrap: warning: Cline config {} is not a JSON object; leaving it unchanged",
            path.display()
        );
        return Ok(());
    };
    root.insert("openAiBaseUrl".to_string(), Value::String(base));
    let mut text = serde_json::to_string_pretty(&root)
        .map_err(|error| format!("cannot encode {}: {error}", path.display()))?;
    text.push('\n');

    session.back_up(&path)?;
    setup::write_file_mode(
        &path,
        text.as_bytes(),
        existing
            .as_ref()
            .and_then(|_| setup::file_mode(&path))
            .unwrap_or(0o644),
    )
}

fn prepare_continue<E: Write>(
    paths: &SetupPaths,
    listen: &str,
    session: &mut Session,
    stderr: &mut E,
) -> Result<(), String> {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let dir = paths
        .state_dir
        .join("wrap")
        .join(format!("continue-{}-{unique}", std::process::id()));
    session.add_temp_dir(&dir)?;

    let existing = read_optional(&paths.continue_config)?;
    let base = format!("http://{listen}/v1");
    let mut root = match parse_object(existing.as_deref(), &paths.continue_config, "Continue")? {
        Some(root) => root,
        None => {
            let _ = writeln!(
                stderr,
                "tokpress wrap: warning: Continue config {} is not valid JSON; using a session-only config",
                paths.continue_config.display()
            );
            Map::new()
        }
    };
    let models = root
        .entry("models".to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    if !models.is_array() {
        let _ = writeln!(
            stderr,
            "tokpress wrap: warning: Continue config has a non-array `models`; using a session-only config"
        );
        *models = Value::Array(Vec::new());
    }
    let models = models.as_array_mut().expect("models is an array");
    if let Some(model) = models
        .iter_mut()
        .find(|model| model.get("title").and_then(Value::as_str) == Some("tokpress"))
    {
        match model.as_object_mut() {
            Some(object) => {
                object.insert("apiBase".to_string(), Value::String(base));
            }
            None => {
                let _ = writeln!(
                    stderr,
                    "tokpress wrap: warning: Continue config has an unsupported tokpress model entry; replacing it for this session"
                );
                *model = continue_model(&base);
            }
        }
    } else {
        models.push(continue_model(&base));
    }

    setup::create_private_dir(&dir)?;
    write_config(&dir, &root)
}

fn continue_model(base: &str) -> Value {
    json!({
        "title": "tokpress",
        "provider": "openai",
        "model": "gpt-4o-mini",
        "apiBase": base,
    })
}

fn write_config(dir: &Path, root: &Map<String, Value>) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(root)
        .map_err(|error| format!("cannot encode Continue session config: {error}"))?;
    text.push('\n');
    setup::write_file_mode(&dir.join("config.json"), text.as_bytes(), 0o600)
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

fn parse_object(
    bytes: Option<&[u8]>,
    path: &Path,
    tool: &str,
) -> Result<Option<Map<String, Value>>, String> {
    let Some(bytes) = bytes else {
        return Ok(Some(Map::new()));
    };
    let text = std::str::from_utf8(bytes)
        .map_err(|_| format!("skipping {tool} config {}: not valid UTF-8", path.display()))?;
    if text.trim().is_empty() {
        return Ok(Some(Map::new()));
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(object)) => Ok(Some(object)),
        Ok(_) => Ok(None),
        Err(_) => Ok(None),
    }
}

fn resolve_executable(tool: Tool, options: &WrapOptions) -> Result<String, String> {
    if let Some(command) = &options.command {
        return Ok(command.clone());
    }
    for candidate in tool.commands() {
        if executable_on_path(candidate) {
            return Ok((*candidate).to_string());
        }
    }
    Err(format!(
        "`{}` is not installed or is not on PATH ({}); {CURSOR_HINT}",
        tool.name(),
        tool.install_hint()
    ))
}

fn executable_on_path(name: &str) -> bool {
    if name.contains(['/', '\\']) {
        return Path::new(name).is_file();
    }
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| {
        let direct = dir.join(name).is_file();
        #[cfg(windows)]
        {
            direct
                || ["exe", "cmd", "bat"]
                    .iter()
                    .any(|extension| dir.join(format!("{name}.{extension}")).is_file())
        }
        #[cfg(not(windows))]
        {
            direct
        }
    })
}

fn health_ok(listen: &str) -> bool {
    let Ok(address) = resolve_listen(listen) else {
        return false;
    };
    let Ok(mut stream) = TcpStream::connect_timeout(&address, Duration::from_millis(250)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
    if write!(
        stream,
        "GET /health HTTP/1.1\r\nHost: {listen}\r\nConnection: close\r\n\r\n"
    )
    .is_err()
    {
        return false;
    }
    let mut response = [0u8; 1024];
    let Ok(read) = stream.read(&mut response) else {
        return false;
    };
    let text = String::from_utf8_lossy(&response[..read]);
    text.starts_with("HTTP/1.1 200")
        && text.contains("\"status\":\"ok\"")
        && text.contains("tokpress")
}

fn resolve_listen(listen: &str) -> Result<SocketAddr, String> {
    listen
        .to_socket_addrs()
        .map_err(|_| format!("listen address `{listen}` is not usable"))?
        .next()
        .ok_or_else(|| format!("listen address `{listen}` did not resolve"))
}

fn start_proxy(listen: &str) -> Result<Child, String> {
    if listen.rsplit_once(':').is_some_and(|(_, port)| port == "0") {
        return Err(
            "wrap needs a fixed `--listen host:port` so the tool can be pointed at it".to_string(),
        );
    }
    let executable = std::env::current_exe()
        .map_err(|error| format!("cannot locate the tokpress binary: {error}"))?;
    let mut child = Command::new(executable)
        .args(["serve", "--listen", listen])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("could not start the local proxy: {error}"))?;

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if health_ok(listen) {
            return Ok(child);
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                return Err(format!(
                    "the local proxy exited while starting ({status}); run `tokpress serve --listen {listen}` to see why"
                ))
            }
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                return Err(format!("could not check the local proxy: {error}"));
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "the local proxy did not answer on http://{listen}/health within 5 seconds"
            ));
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn cleanup(session: &mut Session, proxy: &mut Option<Child>, outcome: &mut WrapOutcome) {
    if let Some(mut child) = proxy.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    if let Err(error) = session.finish() {
        outcome.warnings.push(format!(
            "could not undo every session change ({error}); run `tokpress unwrap <tool>` to retry"
        ));
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileEdit {
    path: String,
    backup: Option<String>,
    mode: Option<u32>,
    /// Directories that did not exist before the session and were created to
    /// hold this file. Removed again (only when empty) after the file is
    /// restored or deleted.
    created_dirs: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct SessionState {
    tool: String,
    files: Vec<FileEdit>,
    temp_dirs: Vec<String>,
}

impl SessionState {
    fn to_json(&self) -> Value {
        let files: Vec<Value> = self
            .files
            .iter()
            .map(|file| {
                json!({
                    "path": file.path,
                    "backup": file.backup,
                    "mode": file.mode,
                    "created_dirs": file.created_dirs,
                })
            })
            .collect();
        json!({
            "version": 1,
            "tool": self.tool,
            "files": files,
            "temp_dirs": self.temp_dirs,
        })
    }

    fn from_json(value: &Value) -> Result<Self, String> {
        let tool = value
            .get("tool")
            .and_then(Value::as_str)
            .ok_or_else(|| "wrap state has no tool name".to_string())?
            .to_string();
        let mut state = Self {
            tool,
            ..Self::default()
        };
        if let Some(files) = value.get("files").and_then(Value::as_array) {
            for file in files {
                let Some(path) = file.get("path").and_then(Value::as_str) else {
                    continue;
                };
                let backup = file
                    .get("backup")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let mode = file
                    .get("mode")
                    .and_then(Value::as_u64)
                    .and_then(|mode| u32::try_from(mode).ok());
                state.files.push(FileEdit {
                    path: path.to_string(),
                    backup,
                    mode,
                    created_dirs: file
                        .get("created_dirs")
                        .and_then(Value::as_array)
                        .map(|dirs| {
                            dirs.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default(),
                });
            }
        }
        if let Some(dirs) = value.get("temp_dirs").and_then(Value::as_array) {
            state.temp_dirs = dirs
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
        }
        Ok(state)
    }
}

struct Session {
    paths: SetupPaths,
    state: SessionState,
    state_path: PathBuf,
}

impl Session {
    fn new(paths: &SetupPaths, tool: &str) -> Self {
        Self {
            paths: paths.clone(),
            state: SessionState {
                tool: tool.to_string(),
                ..SessionState::default()
            },
            state_path: state_path(paths, tool),
        }
    }

    fn continue_dir(&self) -> Option<&str> {
        if self.state.tool != Tool::Continue.name() {
            return None;
        }
        self.state.temp_dirs.first().map(String::as_str)
    }

    fn back_up(&mut self, path: &Path) -> Result<(), String> {
        let key = path.display().to_string();
        if self.state.files.iter().any(|file| file.path == key) {
            return Ok(());
        }
        let existing = read_optional(path)?;
        let index = self.state.files.len();
        let backup_path = self
            .paths
            .state_dir
            .join("wrap")
            .join("backups")
            .join(self.state.tool.clone())
            .join(format!("{index}.bak"));
        let backup = match &existing {
            Some(bytes) => {
                setup::create_private_dir(
                    backup_path.parent().expect("wrap backup path has a parent"),
                )?;
                setup::write_file_mode(&backup_path, bytes, 0o600)?;
                Some(backup_path.display().to_string())
            }
            None => None,
        };
        self.state.files.push(FileEdit {
            created_dirs: if existing.is_none() {
                missing_ancestors(path)
            } else {
                Vec::new()
            },
            path: key,
            backup,
            mode: existing.as_ref().and_then(|_| setup::file_mode(path)),
        });
        self.save()
    }

    fn add_temp_dir(&mut self, dir: &Path) -> Result<(), String> {
        self.state.temp_dirs.push(dir.display().to_string());
        self.save()
    }

    fn save(&self) -> Result<(), String> {
        setup::create_private_dir(
            self.state_path
                .parent()
                .expect("wrap state path has a parent"),
        )?;
        let text = serde_json::to_string_pretty(&self.state.to_json())
            .map_err(|error| format!("cannot encode wrap state: {error}"))?;
        setup::write_file_mode(&self.state_path, text.as_bytes(), 0o600)
    }

    fn finish(&mut self) -> Result<(), String> {
        let state_path = self.state_path.clone();
        restore_state(&self.paths, &mut self.state, &state_path).map(|_| ())
    }
}

fn state_path(paths: &SetupPaths, tool: &str) -> PathBuf {
    paths.state_dir.join("wrap").join(format!("{tool}.json"))
}

fn restore_session(paths: &SetupPaths, tool: &str) -> Result<Vec<String>, String> {
    let path = state_path(paths, tool);
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read wrap state {}: {error}", path.display()))?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| format!("wrap state {} is not valid JSON: {error}", path.display()))?;
    let mut state = SessionState::from_json(&value)?;
    if state.tool != tool {
        return Err(format!(
            "wrap state {} belongs to `{}`, not `{tool}`",
            path.display(),
            state.tool
        ));
    }
    restore_state(paths, &mut state, &path)
}

fn restore_state(
    paths: &SetupPaths,
    state: &mut SessionState,
    state_path: &Path,
) -> Result<Vec<String>, String> {
    let mut changed = Vec::new();
    let mut errors = Vec::new();
    for file in state.files.iter().rev() {
        match restore_file(file) {
            Ok(()) => changed.push(file.path.clone()),
            Err(error) => errors.push(error),
        }
    }
    for dir in &state.temp_dirs {
        if let Err(error) = fs::remove_dir_all(dir) {
            if error.kind() != std::io::ErrorKind::NotFound {
                errors.push(format!("cannot remove {dir}: {error}"));
            }
        }
    }
    if errors.is_empty() {
        let wrap_dir = paths.state_dir.join("wrap");
        let _ = fs::remove_file(state_path);
        let _ = fs::remove_dir_all(wrap_dir.join("backups").join(&state.tool));
        // Only succeeds when nothing else is left, so a concurrent session
        // keeps its files.
        let _ = fs::remove_dir(wrap_dir.join("backups"));
        let _ = fs::remove_dir(&wrap_dir);
    } else {
        return Err(errors.join("; "));
    }
    Ok(changed)
}

fn missing_ancestors(path: &Path) -> Vec<String> {
    let mut missing = Vec::new();
    let mut current = path.parent();
    while let Some(dir) = current {
        if dir.as_os_str().is_empty() || dir.exists() {
            break;
        }
        missing.push(dir.display().to_string());
        current = dir.parent();
    }
    // Shallow first, so the recorded order reads naturally; removal walks it
    // backwards (deepest first).
    missing.reverse();
    missing
}

fn restore_file(file: &FileEdit) -> Result<(), String> {
    let path = Path::new(&file.path);
    match &file.backup {
        Some(backup) => {
            let bytes = fs::read(backup)
                .map_err(|error| format!("cannot read backup for {}: {error}", file.path))?;
            setup::write_file_mode(path, &bytes, file.mode.unwrap_or(0o644))
                .map_err(|error| format!("cannot restore {}: {error}", file.path))?;
        }
        None => {
            if let Err(error) = fs::remove_file(path) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    return Err(format!("cannot remove {}: {error}", file.path));
                }
            }
        }
    }
    for dir in file.created_dirs.iter().rev() {
        // Only empties disappear, so anything the user or another session put
        // there survives.
        let _ = fs::remove_dir(dir);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_names_are_parsed_and_unknown_names_are_rejected() {
        assert_eq!(Tool::parse("opencode"), Some(Tool::Opencode));
        assert_eq!(Tool::parse("Claude-Code"), Some(Tool::Claude));
        assert_eq!(Tool::parse("CN"), Some(Tool::Continue));
        assert_eq!(Tool::parse("cursor"), Some(Tool::Cursor));
        assert_eq!(Tool::parse("nope"), None);
        assert!(SUPPORTED_TOOLS.contains(&"goose"));
    }

    #[test]
    fn wrap_env_points_each_client_at_the_right_route() {
        let vars = base_env_vars("127.0.0.1:8787");
        let get = |name: &str| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.as_str())
                .unwrap()
        };
        assert_eq!(get("OPENAI_BASE_URL"), "http://127.0.0.1:8787/v1");
        assert_eq!(get("ANTHROPIC_BASE_URL"), "http://127.0.0.1:8787/anthropic");
        assert_eq!(
            get("OPENROUTER_BASE_URL"),
            "http://127.0.0.1:8787/openrouter/v1"
        );
        for (_, value) in &vars {
            assert!(value.starts_with("http://127.0.0.1:8787"));
            assert!(!value.contains("sk-"));
        }
    }

    #[test]
    fn cursor_instructions_are_copy_pasteable_and_secret_free() {
        let text = cursor_instructions("127.0.0.1:8787");
        assert!(text.contains("Settings -> Models"));
        assert!(text.contains("http://127.0.0.1:8787/v1"));
        assert!(text.contains("http://127.0.0.1:8787/anthropic"));
        assert!(!text.contains("sk-"));
    }

    #[test]
    fn session_state_round_trips_without_file_contents() {
        let state = SessionState {
            tool: "cline".to_string(),
            files: vec![FileEdit {
                path: "/tmp/config.json".to_string(),
                backup: Some("/tmp/0.bak".to_string()),
                mode: Some(0o600),
                created_dirs: vec!["/tmp/new/deep".to_string()],
            }],
            temp_dirs: vec!["/tmp/session".to_string()],
        };
        let value = state.to_json();
        let text = serde_json::to_string(&value).unwrap();
        assert!(!text.contains("sk-"));
        assert_eq!(SessionState::from_json(&value).unwrap(), state);
    }

    #[test]
    fn listen_addresses_are_validated_for_health_checks() {
        assert!(resolve_listen("127.0.0.1:8787").is_ok());
        assert!(resolve_listen("not an address").is_err());
        assert!(!health_ok("127.0.0.1:0"));
    }

    #[test]
    fn executable_lookup_rejects_missing_commands() {
        assert!(!executable_on_path(
            "tokpress-definitely-not-a-real-command-name"
        ));
        let current = std::env::current_exe().unwrap();
        assert!(executable_on_path(&current.display().to_string()));
    }
}
