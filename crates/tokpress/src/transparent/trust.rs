//! Trust-store installation for the transparent-mode CA.
//!
//! The public CA certificate is copied into the platform certificate directory
//! and the platform refresh command is run best-effort. Private keys never
//! leave the private state directory and are never passed to a command.
//!
//! Tests point [`install`] at a temporary directory and set `no_commands`, so
//! no root or real system trust store is required in CI.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::fsutil::{backup_file, create_private_dir, restore_file, write_file_mode, FileBackup};

/// File name used inside the trust directory.
pub const TRUST_FILE_NAME: &str = "tokpress-local-ca.crt";
/// Human-readable CA name used by the Windows certificate store.
#[cfg(windows)]
const CA_COMMON_NAME: &str = "tokpress local CA";

/// A CA certificate installed for the current user or machine.
#[derive(Clone, Debug)]
pub(crate) struct InstalledTrust {
    pub file: PathBuf,
    pub backup: FileBackup,
    pub warnings: Vec<String>,
}

/// Copy the public CA certificate into `trust_dir` and refresh the platform
/// trust store when possible.
pub(crate) fn install(
    trust_dir: &Path,
    ca_cert_pem: &str,
    backup_path: &Path,
    no_commands: bool,
) -> Result<InstalledTrust, String> {
    create_private_dir(backup_path.parent().unwrap_or(trust_dir))?;
    fs::create_dir_all(trust_dir)
        .map_err(|error| format!("cannot create {}: {error}", trust_dir.display()))?;
    let file = trust_dir.join(TRUST_FILE_NAME);
    let backup = backup_file(&file, backup_path)?;
    write_file_mode(&file, ca_cert_pem.as_bytes(), 0o644)?;

    let mut warnings = Vec::new();
    if no_commands {
        warnings.push("system trust refresh skipped (--no-commands)".to_string());
    } else if is_platform_trust_dir(trust_dir) {
        if let Err(error) = install_command(&file) {
            warnings.push(format!(
                "CA certificate copied to {} but the system trust install failed: {error}",
                file.display()
            ));
        }
    } else {
        warnings.push(format!(
            "CA certificate written to {}; add it to your system trust store manually",
            file.display()
        ));
    }
    Ok(InstalledTrust {
        file,
        backup,
        warnings,
    })
}

/// Remove a previously installed CA certificate and refresh the trust store.
pub(crate) fn restore(
    file: &Path,
    backup: &FileBackup,
    no_commands: bool,
) -> Result<Vec<String>, String> {
    let mut warnings = Vec::new();
    if !no_commands && is_platform_trust_dir(file.parent().unwrap_or(Path::new(""))) {
        if let Err(error) = remove_command(file) {
            warnings.push(format!("system trust refresh failed: {error}"));
        }
    }
    restore_file(file, backup)?;
    if !no_commands && is_platform_trust_dir(file.parent().unwrap_or(Path::new(""))) {
        if let Err(error) = refresh_command() {
            warnings.push(format!("system trust refresh failed: {error}"));
        }
    }
    Ok(warnings)
}

/// The platform-wide certificate directory, if this build has one.
pub(crate) fn default_trust_dir() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        Some(PathBuf::from("/usr/local/share/ca-certificates"))
    }
    #[cfg(target_os = "macos")]
    {
        return std::env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("tokpress")
                .join("trust")
        });
    }
    #[cfg(windows)]
    {
        return Some(PathBuf::from(r"C:\ProgramData\tokpress\trust"));
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        None
    }
}

fn is_platform_trust_dir(dir: &Path) -> bool {
    default_trust_dir().as_deref() == Some(dir)
}

#[cfg(target_os = "linux")]
fn install_command(file: &Path) -> Result<(), String> {
    let _ = file;
    refresh_command()
}

#[cfg(target_os = "macos")]
fn install_command(file: &Path) -> Result<(), String> {
    install_platform_certificate(file)
}

#[cfg(windows)]
fn install_command(file: &Path) -> Result<(), String> {
    install_platform_certificate(file)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn install_command(_file: &Path) -> Result<(), String> {
    Err("no supported trust-store command on this platform".to_string())
}

#[cfg(target_os = "linux")]
fn refresh_command() -> Result<(), String> {
    run("update-ca-certificates", &[])
}

#[cfg(target_os = "linux")]
fn remove_command(_file: &Path) -> Result<(), String> {
    // Removing the certificate followed by a refresh is the supported path.
    Ok(())
}

#[cfg(target_os = "macos")]
fn refresh_command() -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "macos")]
fn remove_command(file: &Path) -> Result<(), String> {
    run(
        "security",
        &["remove-trusted-cert", "-d", &file.to_string_lossy()],
    )
}

#[cfg(windows)]
fn refresh_command() -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
fn remove_command(_file: &Path) -> Result<(), String> {
    run("certutil", &["-delstore", "-user", "Root", CA_COMMON_NAME])
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn refresh_command() -> Result<(), String> {
    Err("no supported trust-store command on this platform".to_string())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn remove_command(_file: &Path) -> Result<(), String> {
    Ok(())
}

/// Install the CA into the macOS login keychain (best effort).
#[cfg(target_os = "macos")]
pub(crate) fn install_platform_certificate(file: &Path) -> Result<(), String> {
    let keychain = std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| home.join("Library/Keychains/login.keychain-db"))
        .ok_or_else(|| "HOME is not set".to_string())?;
    run(
        "security",
        &[
            "add-trusted-cert",
            "-d",
            "-r",
            "trustRoot",
            "-k",
            &keychain.to_string_lossy(),
            &file.to_string_lossy(),
        ],
    )
}

/// Install the CA into the Windows current-user root store (best effort).
#[cfg(windows)]
pub(crate) fn install_platform_certificate(file: &Path) -> Result<(), String> {
    run(
        "certutil",
        &["-addstore", "-user", "Root", &file.to_string_lossy()],
    )
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub(crate) fn install_platform_certificate(_file: &Path) -> Result<(), String> {
    Err("no supported trust-store command on this platform".to_string())
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|error| format!("could not run {program}: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!("{program} exited with {}", output.status))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "tokpress-trust-{}-{label}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn install_and_restore_a_fresh_certificate() {
        let root = temp_dir("fresh");
        let trust_dir = root.join("trust");
        let backup = root.join("backup/trust");
        let installed = install(
            &trust_dir,
            "-----BEGIN CERTIFICATE-----\nfake\n-----END CERTIFICATE-----\n",
            &backup,
            true,
        )
        .unwrap();
        assert!(installed.file.is_file());
        assert!(!installed.backup.existed);
        assert!(installed
            .warnings
            .iter()
            .any(|warning| warning.contains("--no-commands")));
        restore(&installed.file, &installed.backup, true).unwrap();
        assert!(!installed.file.exists());
        assert!(!backup.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn install_and_restore_a_preexisting_certificate_exactly() {
        let root = temp_dir("existing");
        let trust_dir = root.join("trust");
        fs::create_dir_all(&trust_dir).unwrap();
        let file = trust_dir.join(TRUST_FILE_NAME);
        fs::write(&file, b"original trust bytes\n").unwrap();
        let backup = root.join("backup/trust");
        let installed = install(&trust_dir, "new certificate\n", &backup, true).unwrap();
        assert!(installed.backup.existed);
        assert_eq!(fs::read(&file).unwrap(), b"new certificate\n");
        assert_eq!(fs::read(&backup).unwrap(), b"original trust bytes\n");
        restore(&installed.file, &installed.backup, true).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"original trust bytes\n");
        let _ = fs::remove_dir_all(&root);
    }
}
