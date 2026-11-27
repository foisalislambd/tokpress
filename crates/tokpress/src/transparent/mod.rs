//! Optional transparent mode (milestone M10).
//!
//! Transparent mode lets unmodified AI applications use `https://` base URLs
//! while still passing through tokpress. It is **off by default** and only
//! enabled when the user explicitly runs `tokpress transparent enable` or
//! `tokpress setup --transparent`.
//!
//! What `enable` does, and why each step is reversible:
//!
//! 1. Generates a local CA and a leaf certificate for the allow-listed hosts.
//!    Private keys live in a `0700` directory with `0600` files.
//! 2. Adds a clearly marked `127.0.0.1 <host>` block to the hosts file after
//!    saving the exact original bytes.
//! 3. Copies only the public CA certificate into the system trust directory
//!    and refreshes the trust store when possible.
//!
//! `disable` restores the original hosts file bytes, removes or restores the
//! trust-store certificate, deletes the generated keys and state, and never
//! touches service state. Certificate-pinned apps are skipped by policy: they
//! keep talking directly to their own servers and are documented in the
//! README.

pub mod ca;
mod fsutil;
pub mod hosts;
pub mod listener;
pub mod policy;
mod state;
mod trust;

use std::fs;
use std::path::{Path, PathBuf};

use crate::proxy::Logger;

pub(crate) use fsutil::create_private_dir;
pub use listener::{ListenerConfig, TransparentListener};
pub use policy::{HostPolicy, DEFAULT_HOSTS, DEFAULT_PINNED};

use fsutil::FileBackup;
use state::State;

/// Default TLS port used when hosts are redirected to localhost.
pub const DEFAULT_PORT: u16 = 443;
/// Default local tokpress proxy address.
pub const DEFAULT_PROXY_ADDR: &str = "127.0.0.1:8787";

/// Options for `tokpress transparent enable`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnableOptions {
    /// Hosts to intercept. Defaults to [`DEFAULT_HOSTS`].
    pub hosts: Vec<String>,
    /// Hosts to leave alone even if listed. Defaults to [`DEFAULT_PINNED`].
    pub pinned: Vec<String>,
    /// TLS port the hosts file redirects to.
    pub port: u16,
    /// Local plain-HTTP tokpress proxy that the TLS listener forwards to.
    pub proxy_addr: String,
    /// Override the private state directory (tests, containers).
    pub state_dir: Option<PathBuf>,
    /// Override the hosts file (tests, containers).
    pub hosts_file: Option<PathBuf>,
    /// Override the trust-store directory (tests, containers).
    pub trust_dir: Option<PathBuf>,
    /// Never run system trust commands. The CA certificate is still written.
    pub no_commands: bool,
}

impl Default for EnableOptions {
    fn default() -> Self {
        Self {
            hosts: DEFAULT_HOSTS.iter().map(|host| host.to_string()).collect(),
            pinned: DEFAULT_PINNED.iter().map(|host| host.to_string()).collect(),
            port: DEFAULT_PORT,
            proxy_addr: DEFAULT_PROXY_ADDR.to_string(),
            state_dir: None,
            hosts_file: None,
            trust_dir: None,
            no_commands: false,
        }
    }
}

/// What `transparent enable` changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnableOutcome {
    /// A previous transparent setup was replaced.
    pub was_enabled: bool,
    /// Intercepted hosts.
    pub hosts: Vec<String>,
    /// Pinned hosts that are deliberately skipped.
    pub pinned: Vec<String>,
    /// TLS port written into the hosts file.
    pub port: u16,
    /// Local proxy the listener forwards to.
    pub proxy_addr: String,
    /// Path of the public CA certificate.
    pub ca_cert: String,
    /// Modified hosts file.
    pub hosts_file: String,
    /// Installed trust-store certificate.
    pub trust_file: String,
    /// Non-fatal problems the user should know about.
    pub warnings: Vec<String>,
}

/// Options for `tokpress transparent disable`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DisableOptions {
    /// Override the private state directory.
    pub state_dir: Option<PathBuf>,
    /// Never run system trust commands.
    pub no_commands: bool,
}

/// What `transparent disable` restored.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DisableOutcome {
    /// Transparent mode was enabled before this call.
    pub was_enabled: bool,
    /// The original hosts file bytes were restored.
    pub restored_hosts: bool,
    /// The trust-store certificate was removed or restored.
    pub restored_trust: bool,
    /// Non-fatal problems the user should know about.
    pub warnings: Vec<String>,
}

/// Options for `tokpress transparent status`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusOptions {
    /// Override the private state directory.
    pub state_dir: Option<PathBuf>,
}

/// A secret-free description of the current transparent setup.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransparentStatus {
    pub enabled: bool,
    pub port: u16,
    pub proxy_addr: String,
    pub hosts: Vec<String>,
    pub pinned: Vec<String>,
    pub hosts_file: String,
    pub trust_file: String,
    pub ca_cert: String,
    pub state_dir: String,
}

/// Options for `tokpress transparent run`.
#[derive(Clone, Default)]
pub struct RunOptions {
    /// Override the private state directory.
    pub state_dir: Option<PathBuf>,
    /// Override the TLS listen address (default `127.0.0.1:<port>`).
    pub listen: Option<String>,
    /// Override the local proxy address.
    pub proxy: Option<String>,
    /// Optional safe log sink.
    pub logger: Option<Logger>,
}

/// Enable transparent mode for `options.hosts`.
pub fn enable(options: &EnableOptions) -> Result<EnableOutcome, String> {
    let state_dir = resolve_state_dir(options.state_dir.as_deref())?;
    let hosts_file = resolve_hosts_file(options.hosts_file.as_deref());
    let trust_dir = resolve_trust_dir(options.trust_dir.as_deref(), &state_dir);
    let no_commands = options.no_commands || commands_disabled();
    let policy = HostPolicy::new(&options.hosts, &options.pinned)?;
    let state_path = state::state_file(&state_dir);

    let already_enabled = State::load(&state_path)?.is_some_and(|state| state.enabled);
    if already_enabled {
        // Replace a previous setup from a known-good rollback point instead of
        // stacking a second hosts block or a stale certificate.
        let _ = disable_inner(&state_dir, no_commands)?;
    }

    let material = ca::generate_material(policy.hosts())?;
    let hosts_backup_path = state_dir.join(state::HOSTS_BACKUP);
    let trust_backup_path = state_dir.join(state::TRUST_BACKUP);
    create_private_dir(&state_dir)?;
    let hosts_backup = fsutil::backup_file(&hosts_file, &hosts_backup_path)?;

    let mut state = State {
        enabled: false,
        port: options.port,
        proxy_addr: options.proxy_addr.clone(),
        hosts: policy.hosts().to_vec(),
        pinned: policy.pinned().to_vec(),
        hosts_file: hosts_file.display().to_string(),
        hosts_existed: hosts_backup.existed,
        hosts_mode: hosts_backup.mode,
        trust_file: trust_dir.join(trust::TRUST_FILE_NAME).display().to_string(),
        trust_existed: false,
        trust_mode: None,
        ca_cert: state_dir.join(ca::CA_CERT_FILE).display().to_string(),
    };
    // Write a pending state before touching the hosts file, so an interrupted
    // enable still leaves `disable` enough information to restore the original.
    state.save(&state_path)?;

    let mut hosts_written = false;
    let mut installed_trust: Option<trust::InstalledTrust> = None;
    let result = (|| -> Result<EnableOutcome, String> {
        ca::write_material(&state_dir, &material)?;
        let original = if hosts_backup.existed {
            let bytes = fs::read(&hosts_file)
                .map_err(|error| format!("cannot read {}: {error}", hosts_file.display()))?;
            String::from_utf8(bytes)
                .map_err(|_| format!("{} is not valid UTF-8", hosts_file.display()))?
        } else {
            String::new()
        };
        let merged = hosts::merge(&original, policy.hosts())?;
        let mode = hosts_backup.mode.unwrap_or(0o644);
        fsutil::write_file_mode(&hosts_file, merged.as_bytes(), mode)?;
        hosts_written = true;

        let installed = trust::install(
            &trust_dir,
            &material.ca_cert_pem,
            &trust_backup_path,
            no_commands,
        )?;
        state.trust_existed = installed.backup.existed;
        state.trust_mode = installed.backup.mode;
        state.enabled = true;
        state.save(&state_path)?;
        let warnings = installed.warnings.clone();
        installed_trust = Some(installed);
        Ok(EnableOutcome {
            was_enabled: already_enabled,
            hosts: policy.hosts().to_vec(),
            pinned: policy.pinned().to_vec(),
            port: options.port,
            proxy_addr: options.proxy_addr.clone(),
            ca_cert: state.ca_cert.clone(),
            hosts_file: hosts_file.display().to_string(),
            trust_file: state.trust_file.clone(),
            warnings,
        })
    })();

    match result {
        Ok(outcome) => Ok(outcome),
        Err(error) => {
            // Best-effort rollback. The original error is still returned.
            if let Some(installed) = &installed_trust {
                let _ = trust::restore(&installed.file, &installed.backup, true);
            }
            if hosts_written {
                let _ = fsutil::restore_file(&hosts_file, &hosts_backup);
            }
            ca::remove_material(&state_dir);
            let _ = fs::remove_file(&state_path);
            let _ = fs::remove_file(&hosts_backup_path);
            Err(error)
        }
    }
}

/// Disable transparent mode and restore everything `enable` changed.
pub fn disable(options: &DisableOptions) -> Result<DisableOutcome, String> {
    let state_dir = resolve_state_dir(options.state_dir.as_deref())?;
    let no_commands = options.no_commands || commands_disabled();
    disable_inner(&state_dir, no_commands)
}

fn disable_inner(state_dir: &Path, no_commands: bool) -> Result<DisableOutcome, String> {
    let state_path = state::state_file(state_dir);
    let Some(state) = State::load(&state_path)? else {
        return Ok(DisableOutcome::default());
    };
    if !state.enabled && state.hosts_file.is_empty() {
        return Ok(DisableOutcome::default());
    }

    let mut warnings = Vec::new();
    let mut restored_trust = false;
    if !state.trust_file.is_empty() {
        let backup = FileBackup {
            path: state_dir.join(state::TRUST_BACKUP),
            existed: state.trust_existed,
            mode: state.trust_mode,
        };
        match trust::restore(Path::new(&state.trust_file), &backup, no_commands) {
            Ok(more) => {
                warnings.extend(more);
                restored_trust = true;
            }
            Err(error) => warnings.push(format!("could not restore trust store: {error}")),
        }
    }

    let hosts_backup = FileBackup {
        path: state_dir.join(state::HOSTS_BACKUP),
        existed: state.hosts_existed,
        mode: state.hosts_mode,
    };
    let hosts_result = if state.hosts_file.is_empty() {
        Ok(())
    } else {
        fsutil::restore_file(Path::new(&state.hosts_file), &hosts_backup)
    };

    ca::remove_material(state_dir);
    let _ = fs::remove_file(&state_path);
    let _ = fs::remove_file(state_dir.join(state::HOSTS_BACKUP));
    let _ = fs::remove_file(state_dir.join(state::TRUST_BACKUP));
    // Backups live in a `backup/` subdirectory, so remove that before the
    // state directory itself; otherwise a leftover empty directory makes
    // rollback look incomplete.
    let _ = fs::remove_dir(state_dir.join("backup"));
    let _ = fs::remove_dir(state_dir);

    hosts_result?;
    Ok(DisableOutcome {
        was_enabled: state.enabled,
        restored_hosts: true,
        restored_trust,
        warnings,
    })
}

/// Read the current transparent-mode state without changing anything.
pub fn status(options: &StatusOptions) -> Result<TransparentStatus, String> {
    let state_dir = resolve_state_dir(options.state_dir.as_deref())?;
    let state_path = state::state_file(&state_dir);
    let state = State::load(&state_path)?;
    let Some(state) = state else {
        return Ok(TransparentStatus {
            state_dir: state_dir.display().to_string(),
            ..TransparentStatus::default()
        });
    };
    Ok(TransparentStatus {
        enabled: state.enabled,
        port: state.port,
        proxy_addr: state.proxy_addr,
        hosts: state.hosts,
        pinned: state.pinned,
        hosts_file: state.hosts_file,
        trust_file: state.trust_file,
        ca_cert: state.ca_cert,
        state_dir: state_dir.display().to_string(),
    })
}

/// Run the TLS listener in the foreground. Transparent mode must be enabled.
pub fn run(options: &RunOptions) -> Result<(), String> {
    let state_dir = resolve_state_dir(options.state_dir.as_deref())?;
    let status = status(&StatusOptions {
        state_dir: Some(state_dir.clone()),
    })?;
    if !status.enabled {
        return Err(
            "transparent mode is not enabled; run `tokpress transparent enable` first".to_string(),
        );
    }
    let material = ca::read_material(&state_dir)?;
    let policy = HostPolicy::new(&status.hosts, &status.pinned)?;
    let listen = options
        .listen
        .clone()
        .unwrap_or_else(|| format!("127.0.0.1:{}", status.port));
    let proxy_addr = options
        .proxy
        .clone()
        .unwrap_or_else(|| status.proxy_addr.clone());
    let listener = TransparentListener::bind(ListenerConfig {
        listen,
        proxy_addr,
        policy,
        material,
        logger: options.logger.clone(),
    })?;
    eprintln!(
        "tokpress transparent: listening on https://{} for {} host(s), forwarding to http://{}",
        listener.local_addr(),
        status.hosts.len(),
        status.proxy_addr
    );
    listener.run().map_err(|error| error.to_string())
}

fn resolve_state_dir(override_dir: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(dir) = override_dir {
        return Ok(dir.to_path_buf());
    }
    if let Some(dir) = env_path("TOKPRESS_TRANSPARENT_DIR") {
        return Ok(dir);
    }
    if let Some(dir) = env_path("TOKPRESS_STATE_DIR") {
        return Ok(dir.join("transparent"));
    }
    if let Some(dir) = env_path("XDG_STATE_HOME") {
        return Ok(dir.join("tokpress").join("transparent"));
    }
    if let Some(home) = env_path("HOME") {
        return Ok(home
            .join(".local")
            .join("state")
            .join("tokpress")
            .join("transparent"));
    }
    Err("cannot find a state directory; set HOME or TOKPRESS_TRANSPARENT_DIR".to_string())
}

fn resolve_hosts_file(override_file: Option<&Path>) -> PathBuf {
    if let Some(file) = override_file {
        return file.to_path_buf();
    }
    if let Some(file) = env_path("TOKPRESS_TRANSPARENT_HOSTS") {
        return file;
    }
    default_hosts_file()
}

fn resolve_trust_dir(override_dir: Option<&Path>, state_dir: &Path) -> PathBuf {
    if let Some(dir) = override_dir {
        return dir.to_path_buf();
    }
    if let Some(dir) = env_path("TOKPRESS_TRANSPARENT_TRUST_DIR") {
        return dir;
    }
    trust::default_trust_dir().unwrap_or_else(|| state_dir.join("trust"))
}

fn default_hosts_file() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(root) = env_path("SystemRoot") {
            return root
                .join("System32")
                .join("drivers")
                .join("etc")
                .join("hosts");
        }
        return PathBuf::from(r"C:\Windows\System32\drivers\etc\hosts");
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("/etc/hosts")
    }
}

fn commands_disabled() -> bool {
    env_flag("TOKPRESS_TRANSPARENT_NO_COMMANDS") || env_flag("TOKPRESS_SETUP_NO_COMMANDS")
}

fn env_flag(name: &str) -> bool {
    matches!(
        std::env::var(name).ok().as_deref(),
        Some("1") | Some("true") | Some("yes") | Some("on")
    )
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "tokpress-transparent-{}-{label}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    fn options(root: &Path) -> EnableOptions {
        EnableOptions {
            hosts: vec![
                "api.openai.com".to_string(),
                "api.anthropic.com".to_string(),
            ],
            pinned: vec!["api2.cursor.sh".to_string()],
            port: 8443,
            proxy_addr: "127.0.0.1:8787".to_string(),
            state_dir: Some(root.join("state")),
            hosts_file: Some(root.join("hosts")),
            trust_dir: Some(root.join("trust")),
            no_commands: true,
        }
    }

    fn write_hosts(root: &Path) -> String {
        let original = "127.0.0.1 localhost\n# user comment\n192.0.2.1 keep.example\n";
        fs::write(root.join("hosts"), original).unwrap();
        original.to_string()
    }

    #[test]
    fn enable_and_disable_restore_the_hosts_file_and_trust_store() {
        let root = temp_dir("rollback");
        fs::create_dir_all(&root).unwrap();
        let original = write_hosts(&root);
        let options = options(&root);

        let enabled = enable(&options).unwrap();
        assert!(!enabled.was_enabled);
        assert_eq!(enabled.hosts, ["api.anthropic.com", "api.openai.com"]);
        let hosts = fs::read_to_string(root.join("hosts")).unwrap();
        assert!(hosts.starts_with(&original));
        assert!(hosts.contains("127.0.0.1 api.openai.com"));
        assert!(hosts.contains("127.0.0.1 api.anthropic.com"));
        assert!(!hosts.contains("api2.cursor.sh"));
        assert!(root.join("trust").join(trust::TRUST_FILE_NAME).is_file());
        assert!(root.join("state").join(ca::CA_CERT_FILE).is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for key in [ca::CA_KEY_FILE, ca::LEAF_KEY_FILE] {
                let mode = fs::metadata(root.join("state").join(key))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777;
                assert_eq!(mode, 0o600, "{key} must be private");
            }
        }

        let disabled = disable(&DisableOptions {
            state_dir: Some(root.join("state")),
            no_commands: true,
        })
        .unwrap();
        assert!(disabled.was_enabled);
        assert!(disabled.restored_hosts);
        assert_eq!(fs::read_to_string(root.join("hosts")).unwrap(), original);
        assert!(!root.join("trust").join(trust::TRUST_FILE_NAME).exists());
        assert!(!root.join("state").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn disable_without_a_previous_enable_is_a_no_op() {
        let root = temp_dir("noop");
        fs::create_dir_all(&root).unwrap();
        let outcome = disable(&DisableOptions {
            state_dir: Some(root.join("state")),
            no_commands: true,
        })
        .unwrap();
        assert!(!outcome.was_enabled);
        assert!(!root.join("hosts").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn enable_is_idempotent_and_replaces_its_own_block() {
        let root = temp_dir("idempotent");
        fs::create_dir_all(&root).unwrap();
        let original = write_hosts(&root);
        let options = options(&root);
        enable(&options).unwrap();
        let second = enable(&options).unwrap();
        assert!(second.was_enabled);
        let hosts = fs::read_to_string(root.join("hosts")).unwrap();
        assert_eq!(hosts.matches(hosts::HOSTS_BEGIN).count(), 1);
        assert!(hosts.starts_with(&original));
        let _ = disable(&DisableOptions {
            state_dir: Some(root.join("state")),
            no_commands: true,
        })
        .unwrap();
        assert_eq!(fs::read_to_string(root.join("hosts")).unwrap(), original);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_hosts_file_is_created_and_then_removed() {
        let root = temp_dir("missing-hosts");
        fs::create_dir_all(&root).unwrap();
        let options = options(&root);
        enable(&options).unwrap();
        assert!(root.join("hosts").is_file());
        disable(&DisableOptions {
            state_dir: Some(root.join("state")),
            no_commands: true,
        })
        .unwrap();
        assert!(!root.join("hosts").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn conflicting_allow_and_pin_lists_are_rejected_before_changes() {
        let root = temp_dir("conflict");
        fs::create_dir_all(&root).unwrap();
        let mut options = options(&root);
        options.pinned.push("api.openai.com".to_string());
        let error = enable(&options).unwrap_err();
        assert!(error.contains("both"));
        assert!(!root.join("hosts").exists());
        let _ = fs::remove_dir_all(&root);
    }
}
