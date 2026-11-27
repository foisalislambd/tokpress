//! Persistent state for transparent mode.
//!
//! The state file is what makes `transparent disable` able to restore every
//! modified file exactly, even in a later process. It contains paths and
//! booleans only: never certificate private keys, request bodies or headers.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::fsutil::write_file_mode;

/// File name of the state document inside the transparent state directory.
pub(crate) const STATE_FILE: &str = "state.json";
/// Byte-for-byte backup of the original hosts file.
pub(crate) const HOSTS_BACKUP: &str = "backup/hosts";
/// Byte-for-byte backup of a pre-existing trust-store certificate.
pub(crate) const TRUST_BACKUP: &str = "backup/trust";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct State {
    pub enabled: bool,
    pub port: u16,
    pub proxy_addr: String,
    pub hosts: Vec<String>,
    pub pinned: Vec<String>,
    pub hosts_file: String,
    pub hosts_existed: bool,
    pub hosts_mode: Option<u32>,
    pub trust_file: String,
    pub trust_existed: bool,
    pub trust_mode: Option<u32>,
    pub ca_cert: String,
}

impl State {
    /// Load the state document. `None` means transparent mode was never set up.
    pub(crate) fn load(path: &Path) -> Result<Option<Self>, String> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(format!(
                    "cannot read transparent state {}: {error}",
                    path.display()
                ))
            }
        };
        let value: Value = serde_json::from_str(&text).map_err(|error| {
            format!(
                "transparent state {} is not valid JSON: {error}",
                path.display()
            )
        })?;
        Ok(Some(Self::from_value(&value)))
    }

    fn from_value(value: &Value) -> Self {
        Self {
            enabled: value
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            port: value
                .get("port")
                .and_then(Value::as_u64)
                .and_then(|port| u16::try_from(port).ok())
                .unwrap_or(443),
            proxy_addr: string(value, "proxy_addr"),
            hosts: string_list(value, "hosts"),
            pinned: string_list(value, "pinned"),
            hosts_file: string(value, "hosts_file"),
            hosts_existed: value
                .get("hosts_existed")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            hosts_mode: mode(value, "hosts_mode"),
            trust_file: string(value, "trust_file"),
            trust_existed: value
                .get("trust_existed")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            trust_mode: mode(value, "trust_mode"),
            ca_cert: string(value, "ca_cert"),
        }
    }

    /// Write the state document with owner-only permissions.
    pub(crate) fn save(&self, path: &Path) -> Result<(), String> {
        let value = json!({
            "version": 1,
            "enabled": self.enabled,
            "port": self.port,
            "proxy_addr": self.proxy_addr,
            "hosts": self.hosts,
            "pinned": self.pinned,
            "hosts_file": self.hosts_file,
            "hosts_existed": self.hosts_existed,
            "hosts_mode": self.hosts_mode,
            "trust_file": self.trust_file,
            "trust_existed": self.trust_existed,
            "trust_mode": self.trust_mode,
            "ca_cert": self.ca_cert,
        });
        let mut text = serde_json::to_string_pretty(&value)
            .map_err(|error| format!("cannot encode transparent state: {error}"))?;
        text.push('\n');
        write_file_mode(path, text.as_bytes(), 0o600)
    }
}

/// The state file path inside `state_dir`.
pub(crate) fn state_file(state_dir: &Path) -> PathBuf {
    state_dir.join(STATE_FILE)
}

fn string(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn string_list(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn mode(value: &Value, key: &str) -> Option<u32> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|mode| u32::try_from(mode).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "tokpress-state-{}-{label}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn state_round_trips_without_secrets() {
        let dir = temp_dir("roundtrip");
        let path = state_file(&dir);
        let state = State {
            enabled: true,
            port: 8443,
            proxy_addr: "127.0.0.1:8787".to_string(),
            hosts: vec!["api.openai.com".to_string()],
            pinned: vec!["api2.cursor.sh".to_string()],
            hosts_file: "/tmp/hosts".to_string(),
            hosts_existed: true,
            hosts_mode: Some(0o644),
            trust_file: "/tmp/trust/tokpress.crt".to_string(),
            trust_existed: false,
            trust_mode: None,
            ca_cert: "/tmp/state/ca-cert.pem".to_string(),
        };
        state.save(&path).unwrap();
        let loaded = State::load(&path).unwrap().expect("state exists");
        assert_eq!(loaded, state);
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("PRIVATE KEY"));
        assert!(!text.contains("Authorization"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_state_is_not_an_error() {
        let dir = temp_dir("missing");
        assert!(State::load(&state_file(&dir)).unwrap().is_none());
    }

    #[test]
    fn corrupt_state_is_reported_with_its_path() {
        let dir = temp_dir("corrupt");
        fs::create_dir_all(&dir).unwrap();
        let path = state_file(&dir);
        fs::write(&path, "{not json").unwrap();
        let error = State::load(&path).unwrap_err();
        assert!(error.contains("state.json"));
        let _ = fs::remove_dir_all(&dir);
    }
}
