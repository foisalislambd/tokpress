//! Small filesystem helpers shared by transparent-mode setup and rollback.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Create a directory owned by the current user only (mode `0700` on Unix).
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

/// Write bytes with an explicit Unix mode (ignored on non-Unix platforms).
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
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
            .map_err(|error| format!("cannot protect {}: {error}", path.display()))?;
    }
    Ok(())
}

/// Read a file, returning `None` when it does not exist.
pub(crate) fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

/// Unix mode of a file, if available.
#[cfg(unix)]
pub(crate) fn file_mode(path: &Path) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .ok()
        .map(|metadata| metadata.permissions().mode() & 0o777)
}

/// Unix mode of a file, if available.
#[cfg(not(unix))]
pub(crate) fn file_mode(path: &Path) -> Option<u32> {
    let _ = path;
    None
}

/// An exact copy of a file saved before transparent mode changed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileBackup {
    pub path: PathBuf,
    pub existed: bool,
    pub mode: Option<u32>,
}

/// Copy `source` to `backup` (mode `0600`) so it can be restored later.
///
/// A missing source is not an error: `disable` removes a file that did not
/// exist before. Any stale backup is discarded so it can never be restored.
pub(crate) fn backup_file(source: &Path, backup: &Path) -> Result<FileBackup, String> {
    match fs::read(source) {
        Ok(bytes) => {
            let mode = file_mode(source);
            write_file_mode(backup, &bytes, 0o600)?;
            Ok(FileBackup {
                path: backup.to_path_buf(),
                existed: true,
                mode,
            })
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let _ = fs::remove_file(backup);
            Ok(FileBackup {
                path: backup.to_path_buf(),
                existed: false,
                mode: None,
            })
        }
        Err(error) => Err(format!("cannot read {}: {error}", source.display())),
    }
}

/// Restore a file backed up by [`backup_file`]. Removes it if it was absent.
pub(crate) fn restore_file(source: &Path, backup: &FileBackup) -> Result<(), String> {
    if backup.existed {
        let Some(bytes) = read_optional(&backup.path)? else {
            return Err(format!(
                "cannot restore {}: backup {} is missing",
                source.display(),
                backup.path.display()
            ));
        };
        write_file_mode(source, &bytes, backup.mode.unwrap_or(0o644))?;
    } else if let Err(error) = fs::remove_file(source) {
        if error.kind() != std::io::ErrorKind::NotFound {
            return Err(format!("cannot remove {}: {error}", source.display()));
        }
    }
    let _ = fs::remove_file(&backup.path);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_and_restore_preserve_exact_bytes() {
        let root = std::env::temp_dir().join(format!(
            "tokpress-fsutil-backup-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("hosts");
        let backup_path = root.join("backup/hosts");
        fs::write(&source, b"original\n").unwrap();
        let backup = backup_file(&source, &backup_path).unwrap();
        assert!(backup.existed);
        fs::write(&source, b"changed\n").unwrap();
        restore_file(&source, &backup).unwrap();
        assert_eq!(fs::read(&source).unwrap(), b"original\n");
        assert!(!backup_path.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_files_are_removed_on_restore() {
        let root = std::env::temp_dir().join(format!(
            "tokpress-fsutil-missing-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("hosts");
        let backup_path = root.join("backup/hosts");
        let backup = backup_file(&source, &backup_path).unwrap();
        assert!(!backup.existed);
        fs::write(&source, b"created\n").unwrap();
        restore_file(&source, &backup).unwrap();
        assert!(!source.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn write_file_mode_sets_private_permissions() {
        let root = std::env::temp_dir().join(format!(
            "tokpress-fsutil-mode-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = root.join("secret");
        write_file_mode(&path, b"value", 0o600).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert_eq!(read_optional(&path).unwrap().unwrap(), b"value");
        assert_eq!(read_optional(&root.join("missing")).unwrap(), None);
        let _ = fs::remove_dir_all(&root);
    }
}
