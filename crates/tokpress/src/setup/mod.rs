//! Beginner-friendly, per-user setup (milestone M7).
//!
//! `tokpress setup` installs a user-level background service, writes
//! persistent base-URL environment variables, and updates the configuration
//! files of known AI tools. Every file that is changed is backed up first and
//! restored byte-for-byte by `tokpress uninstall` / `tokpress setup --undo`.
//!
//! The module is deliberately platform-aware but still testable without root:
//! all locations can be pointed at a temporary directory through `HOME`,
//! `XDG_*` and a few `TOKPRESS_*` overrides. Service-manager commands are
//! skipped when `TOKPRESS_SETUP_NO_COMMANDS=1`, which is what the test suite
//! uses on machines without a running systemd/launchd session.

mod doctor;
mod env;
mod service;
mod tools;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

pub use doctor::doctor;

/// Default local listen address used by setup and doctor.
pub const DEFAULT_LISTEN: &str = "127.0.0.1:8787";

/// Marker that starts the managed block in a shell profile.
pub(crate) const ENV_BEGIN: &str = "# >>> tokpress setup >>>";
/// Marker that ends the managed block in a shell profile.
pub(crate) const ENV_END: &str = "# <<< tokpress setup <<<";

/// Options for `tokpress setup` / `tokpress install`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupOptions {
    /// Local address the service should listen on.
    pub listen: String,
    /// Write persistent base-URL environment variables.
    pub env: bool,
    /// Update the configuration files of known tools.
    pub tools: bool,
    /// Run the service-manager commands (enable/start). Unit writing still
    /// happens when this is false.
    pub start_service: bool,
    /// Never invoke systemctl/launchctl (also controlled by
    /// `TOKPRESS_SETUP_NO_COMMANDS`). Useful in tests and containers.
    pub no_commands: bool,
}

impl Default for SetupOptions {
    fn default() -> Self {
        Self {
            listen: DEFAULT_LISTEN.to_string(),
            env: true,
            tools: true,
            start_service: true,
            no_commands: false,
        }
    }
}

/// Options for `tokpress uninstall`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UninstallOptions {
    /// Run the service-manager stop/disable commands.
    pub stop_service: bool,
    /// Never invoke systemctl/launchctl.
    pub no_commands: bool,
}

/// Result of a setup or uninstall run.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SetupOutcome {
    /// Files written (or restored/removed for uninstall).
    pub changed: Vec<String>,
    /// Non-fatal problems the user should know about.
    pub warnings: Vec<String>,
    /// Whether anything was installed before this run.
    pub was_installed: bool,
}

/// Files and directories used by per-user setup.
#[derive(Clone, Debug)]
pub(crate) struct SetupPaths {
    pub state_dir: PathBuf,
    pub env_file: PathBuf,
    pub profiles: Vec<PathBuf>,
    pub unit_dir: PathBuf,
    #[allow(dead_code)]
    pub launch_agents_dir: PathBuf,
    #[allow(dead_code)]
    pub startup_dir: Option<PathBuf>,
    pub opencode: PathBuf,
    pub opencode_jsonc: PathBuf,
    pub claude: PathBuf,
    pub cline: PathBuf,
    pub continue_config: PathBuf,
    pub aider: PathBuf,
}

impl SetupPaths {
    pub(crate) fn discover() -> Result<Self, String> {
        let home = env_path("HOME")
            .ok_or_else(|| "HOME is not set, cannot install per-user setup".to_string())?;
        let xdg_config = env_path("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
        let xdg_state =
            env_path("XDG_STATE_HOME").unwrap_or_else(|| home.join(".local").join("state"));

        let config_dir =
            env_path("TOKPRESS_CONFIG_DIR").unwrap_or_else(|| xdg_config.join("tokpress"));
        let state_dir =
            env_path("TOKPRESS_STATE_DIR").unwrap_or_else(|| xdg_state.join("tokpress"));
        let env_file = env_path("TOKPRESS_ENV_FILE").unwrap_or_else(|| config_dir.join("env.sh"));

        let profile = env_path("TOKPRESS_PROFILE").unwrap_or_else(|| home.join(".profile"));
        let mut profiles = vec![profile];
        for extra in [".bashrc", ".zshrc", ".zprofile"] {
            let path = home.join(extra);
            if path.is_file() {
                profiles.push(path);
            }
        }

        let unit_dir = env_path("TOKPRESS_SYSTEMD_DIR")
            .unwrap_or_else(|| xdg_config.join("systemd").join("user"));
        let launch_agents_dir = env_path("TOKPRESS_LAUNCHD_DIR")
            .unwrap_or_else(|| home.join("Library").join("LaunchAgents"));
        let startup_dir = env_path("TOKPRESS_STARTUP_DIR").or_else(default_startup_dir);

        let opencode_dir = xdg_config.join("opencode");
        let opencode = opencode_dir.join("opencode.json");
        let opencode_jsonc = opencode_dir.join("opencode.jsonc");
        let claude = home.join(".claude").join("settings.json");
        let cline = xdg_config
            .join("Code")
            .join("User")
            .join("globalStorage")
            .join("saoudrizwan.claude-dev")
            .join("settings")
            .join("cline_settings.json");
        let continue_config = home.join(".continue").join("config.json");
        let aider = home.join(".aider.conf.yml");

        Ok(Self {
            state_dir,
            env_file,
            profiles,
            unit_dir,
            launch_agents_dir,
            startup_dir,
            opencode,
            opencode_jsonc,
            claude,
            cline,
            continue_config,
            aider,
        })
    }

    fn backups_dir(&self) -> PathBuf {
        self.state_dir.join("backups")
    }

    fn state_file(&self) -> PathBuf {
        self.state_dir.join("state.json")
    }
}

fn default_startup_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        return env_path("APPDATA").map(|base| {
            base.join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Startup")
        });
    }
    #[cfg(not(windows))]
    {
        None
    }
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ServiceRecord {
    pub kind: String,
    pub path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct State {
    service: Option<ServiceRecord>,
    files: Vec<FileBackup>,
    env_vars: Vec<String>,
    /// Directories created by setup that may be removed again when empty.
    dirs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileBackup {
    path: String,
    backup: Option<String>,
    mode: Option<u32>,
}

impl State {
    fn load(path: &Path) -> Result<Self, String> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default())
            }
            Err(error) => {
                return Err(format!(
                    "cannot read setup state {}: {error}",
                    path.display()
                ))
            }
        };
        let value: Value = serde_json::from_str(&text).map_err(|error| {
            format!("setup state {} is not valid JSON: {error}", path.display())
        })?;
        let mut state = Self::default();
        if let Some(service) = value.get("service").and_then(Value::as_object) {
            if let (Some(kind), Some(path)) = (
                service.get("kind").and_then(Value::as_str),
                service.get("path").and_then(Value::as_str),
            ) {
                state.service = Some(ServiceRecord {
                    kind: kind.to_string(),
                    path: path.to_string(),
                });
            }
        }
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
                state.files.push(FileBackup {
                    path: path.to_string(),
                    backup,
                    mode,
                });
            }
        }
        if let Some(vars) = value.get("env_vars").and_then(Value::as_array) {
            state.env_vars = vars
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
        }
        if let Some(dirs) = value.get("dirs").and_then(Value::as_array) {
            state.dirs = dirs
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
        }
        Ok(state)
    }

    fn to_json(&self) -> Value {
        let service = match &self.service {
            Some(service) => json!({ "kind": service.kind, "path": service.path }),
            None => Value::Null,
        };
        let files: Vec<Value> = self
            .files
            .iter()
            .map(|file| {
                json!({
                    "path": file.path,
                    "backup": file.backup,
                    "mode": file.mode,
                })
            })
            .collect();
        json!({
            "version": 1,
            "service": service,
            "files": files,
            "env_vars": self.env_vars,
            "dirs": self.dirs,
        })
    }
}

struct Installer {
    paths: SetupPaths,
    state: State,
    changed: Vec<String>,
    warnings: Vec<String>,
}

impl Installer {
    fn load(paths: SetupPaths) -> Result<Self, String> {
        let state = State::load(&paths.state_file())?;
        Ok(Self {
            paths,
            state,
            changed: Vec::new(),
            warnings: Vec::new(),
        })
    }

    /// Write `content` only if it differs, backing up the original first.
    fn write_file(&mut self, path: &Path, content: &[u8]) -> Result<bool, String> {
        let existing = match fs::read(path) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                return Err(format!("cannot read {}: {error}", path.display()));
            }
        };
        if existing.as_deref() == Some(content) {
            return Ok(false);
        }
        self.ensure_backup(path, existing.as_deref())?;
        self.ensure_parents(path)?;
        let mode = existing
            .as_ref()
            .and_then(|_| file_mode(path))
            .unwrap_or(0o644);
        write_file_mode(path, content, mode)?;
        self.changed.push(path.display().to_string());
        Ok(true)
    }

    /// Create missing parent directories and remember them for uninstall.
    fn ensure_parents(&mut self, path: &Path) -> Result<(), String> {
        let Some(parent) = path.parent() else {
            return Ok(());
        };
        let missing = missing_dirs(parent);
        if missing.is_empty() {
            return Ok(());
        }
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        self.remember_dirs(missing);
        Ok(())
    }

    /// Create the private state directory and remember newly created ancestors.
    fn prepare_state_dir(&mut self) -> Result<(), String> {
        let missing = missing_dirs(&self.paths.state_dir);
        create_private_dir(&self.paths.state_dir)?;
        self.remember_dirs(missing);
        Ok(())
    }

    fn remember_dirs(&mut self, missing: Vec<PathBuf>) {
        for dir in missing.into_iter().rev() {
            let key = dir.display().to_string();
            if !self.state.dirs.contains(&key) {
                self.state.dirs.push(key);
            }
        }
    }

    fn ensure_backup(&mut self, path: &Path, existing: Option<&[u8]>) -> Result<(), String> {
        let key = path.display().to_string();
        if self.state.files.iter().any(|file| file.path == key) {
            return Ok(());
        }
        let index = self.state.files.len();
        let backup_path = self.paths.backups_dir().join(format!("{index}.bak"));
        let backup = match existing {
            Some(bytes) => {
                create_private_dir(&self.paths.backups_dir())?;
                write_file_mode(&backup_path, bytes, 0o600)?;
                Some(backup_path.display().to_string())
            }
            None => None,
        };
        self.state.files.push(FileBackup {
            path: key,
            backup,
            mode: existing.and_then(|_| file_mode(path)),
        });
        Ok(())
    }

    fn save(&self) -> Result<(), String> {
        create_private_dir(&self.paths.state_dir)?;
        let text = serde_json::to_string_pretty(&self.state.to_json())
            .map_err(|error| format!("cannot encode setup state: {error}"))?;
        let mut options = fs::OpenOptions::new();
        options.create(true).truncate(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(self.paths.state_file())
            .map_err(|error| format!("cannot write setup state: {error}"))?;
        file.write_all(text.as_bytes())
            .and_then(|()| file.write_all(b"\n"))
            .map_err(|error| format!("cannot write setup state: {error}"))
    }

    fn warn(&mut self, message: impl Into<String>) {
        self.warnings.push(message.into());
    }
}

/// Install the background service, environment variables and known tool
/// configurations. Running this twice is safe and does not duplicate anything.
pub fn setup(options: &SetupOptions) -> Result<SetupOutcome, String> {
    let paths = SetupPaths::discover()?;
    let mut installer = Installer::load(paths)?;
    installer.prepare_state_dir()?;
    let was_installed = installer.state.service.is_some() || !installer.state.files.is_empty();

    if options.env {
        env::configure(&mut installer, &options.listen)?;
    }
    if options.tools {
        tools::configure(&mut installer, &options.listen)?;
    }

    let service = service::install(&mut installer, &options.listen)?;
    installer.state.service = Some(service.clone());
    if options.env {
        installer.state.env_vars = env::base_vars(&options.listen)
            .into_iter()
            .map(|(name, _)| name.to_string())
            .collect();
    }
    installer.save()?;

    if options.start_service {
        let mut warnings = service::start(&service, options.no_commands)?;
        installer.warnings.append(&mut warnings);
    }

    Ok(SetupOutcome {
        changed: installer.changed,
        warnings: installer.warnings,
        was_installed,
    })
}

/// Install or enable only the persistent background service.
pub fn install_service(
    listen: &str,
    start_service: bool,
    no_commands: bool,
) -> Result<SetupOutcome, String> {
    setup(&SetupOptions {
        listen: listen.to_string(),
        env: false,
        tools: false,
        start_service,
        no_commands,
    })
}

/// Restore every file that setup changed and remove the installed service.
pub fn uninstall(options: &UninstallOptions) -> Result<SetupOutcome, String> {
    let paths = SetupPaths::discover()?;
    let state_path = paths.state_file();
    let state = State::load(&state_path)?;
    let was_installed = state.service.is_some() || !state.files.is_empty();
    if !was_installed {
        return Ok(SetupOutcome {
            changed: Vec::new(),
            warnings: Vec::new(),
            was_installed: false,
        });
    }

    let mut warnings = Vec::new();
    if let Some(service) = &state.service {
        if options.stop_service {
            match service::stop(service, options.no_commands) {
                Ok(mut messages) => warnings.append(&mut messages),
                Err(error) => warnings.push(error),
            }
        }
    }

    let mut changed = Vec::new();
    let mut errors = Vec::new();
    for file in state.files.iter().rev() {
        match restore_file(file) {
            Ok(()) => changed.push(file.path.clone()),
            Err(error) => errors.push(error),
        }
    }

    if let Some(service) = &state.service {
        if let Err(error) = service::reload_after_remove(service, options.no_commands) {
            warnings.push(error);
        }
    }

    if !errors.is_empty() {
        return Err(format!(
            "could not restore every file (state kept at {}): {}",
            state_path.display(),
            errors.join("; ")
        ));
    }

    let _ = fs::remove_file(&state_path);
    let _ = fs::remove_dir_all(paths.backups_dir());

    // Remove directories setup created, deepest first, only when empty.
    let mut dirs = state.dirs.clone();
    dirs.sort_by_key(|dir| std::cmp::Reverse(Path::new(dir).components().count()));
    for dir in dirs {
        let _ = fs::remove_dir(&dir);
    }
    let _ = fs::remove_dir(&paths.state_dir);
    Ok(SetupOutcome {
        changed,
        warnings,
        was_installed,
    })
}

fn restore_file(file: &FileBackup) -> Result<(), String> {
    let path = Path::new(&file.path);
    match &file.backup {
        Some(backup) => {
            let bytes = fs::read(backup)
                .map_err(|error| format!("cannot read backup for {}: {error}", file.path))?;
            write_file_mode(path, &bytes, file.mode.unwrap_or(0o644))
                .map_err(|error| format!("cannot restore {}: {error}", file.path))
        }
        None => match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("cannot remove {}: {error}", file.path)),
        },
    }
}

fn missing_dirs(path: &Path) -> Vec<PathBuf> {
    let mut missing = Vec::new();
    let mut current = path;
    while !current.exists() {
        missing.push(current.to_path_buf());
        match current.parent() {
            Some(next) if next != current => current = next,
            _ => break,
        }
    }
    missing
}

pub(crate) fn create_private_dir(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path)
        .map_err(|error| format!("cannot create {}: {error}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("cannot protect {}: {error}", path.display()))?;
    }
    Ok(())
}

pub(crate) fn write_file_mode(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let mut options = fs::OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }
    #[cfg(not(unix))]
    let _ = mode;
    let mut file = options
        .open(path)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    file.write_all(bytes)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
    }
    Ok(())
}

pub(crate) fn file_mode(path: &Path) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .ok()
            .map(|metadata| metadata.permissions().mode() & 0o777)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_paths_are_quoted_and_managed_blocks_are_replaced() {
        let block = env::managed_block(Path::new("/tmp/my env.sh"));
        assert!(block.contains(ENV_BEGIN));
        assert!(block.contains(ENV_END));
        assert!(block.contains("'/tmp/my env.sh'"));

        let original = format!("export KEEP=1\n{block}\nexport ALSO=2\n");
        let replaced = env::merge_profile(&original, Path::new("/tmp/my env.sh"));
        assert_eq!(replaced.matches(ENV_BEGIN).count(), 1);
        assert_eq!(replaced.matches(ENV_END).count(), 1);
        assert!(replaced.contains("export KEEP=1"));
        assert!(replaced.contains("export ALSO=2"));
    }

    #[test]
    fn state_round_trips_without_secrets() {
        let state = State {
            service: Some(ServiceRecord {
                kind: "systemd".to_string(),
                path: "/tmp/tokpress.service".to_string(),
            }),
            files: vec![FileBackup {
                path: "/tmp/config.json".to_string(),
                backup: Some("/tmp/0.bak".to_string()),
                mode: Some(0o600),
            }],
            env_vars: vec!["OPENAI_BASE_URL".to_string()],
            dirs: Vec::new(),
        };
        let json = state.to_json();
        let text = serde_json::to_string(&json).unwrap();
        assert!(!text.contains("sk-"));
        assert!(text.contains("OPENAI_BASE_URL"));
        assert_eq!(State::load_from_text_for_test(&text).unwrap(), state);
    }

    impl State {
        fn load_from_text_for_test(text: &str) -> Result<Self, String> {
            let dir = std::env::temp_dir().join(format!(
                "tokpress-state-unit-{}-{}",
                std::process::id(),
                text.len()
            ));
            let _ = fs::create_dir_all(&dir);
            let path = dir.join("state.json");
            fs::write(&path, text).map_err(|error| error.to_string())?;
            let state = Self::load(&path);
            let _ = fs::remove_dir_all(&dir);
            state
        }
    }
}
