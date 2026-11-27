//! User-level background service installation.
//!
//! Linux uses a systemd user unit, macOS a launchd agent, and Windows a
//! Startup-folder command. Only file writing is required for tests; the
//! service-manager calls are best-effort and can be skipped explicitly.

use std::path::PathBuf;
use std::process::Command;

use super::{Installer, ServiceRecord, SetupPaths};

pub(crate) struct ServiceStatus {
    pub kind: &'static str,
    pub path: PathBuf,
    pub installed: bool,
    pub running: Option<bool>,
}

pub(crate) fn install(
    installer: &mut Installer,
    listen: &str,
) -> Result<ServiceRecord, String> {
    #[cfg(target_os = "linux")]
    {
        let path = installer.paths.unit_dir.join("tokpress.service");
        let content = systemd_unit(&current_exe()?, listen);
        installer.write_file(&path, content.as_bytes())?;
        return Ok(ServiceRecord {
            kind: "systemd".to_string(),
            path: path.display().to_string(),
        });
    }
    #[cfg(target_os = "macos")]
    {
        let path = installer
            .paths
            .launch_agents_dir
            .join("com.tokpress.proxy.plist");
        let content = launchd_plist(&current_exe()?, listen, &installer.paths.state_dir);
        installer.write_file(&path, content.as_bytes())?;
        return Ok(ServiceRecord {
            kind: "launchd".to_string(),
            path: path.display().to_string(),
        });
    }
    #[cfg(windows)]
    {
        let dir = installer
            .paths
            .startup_dir
            .clone()
            .ok_or_else(|| "cannot find the Windows Startup folder (APPDATA is not set)".to_string())?;
        let path = dir.join("tokpress.cmd");
        let content = windows_startup(&current_exe()?, listen);
        installer.write_file(&path, content.as_bytes())?;
        return Ok(ServiceRecord {
            kind: "windows-startup".to_string(),
            path: path.display().to_string(),
        });
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = (installer, listen);
        Err("automatic service installation is not supported on this operating system".to_string())
    }
}

pub(crate) fn current_path(paths: &SetupPaths) -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        paths.unit_dir.join("tokpress.service")
    }
    #[cfg(target_os = "macos")]
    {
        paths.launch_agents_dir.join("com.tokpress.proxy.plist")
    }
    #[cfg(windows)]
    {
        paths
            .startup_dir
            .clone()
            .unwrap_or_else(|| paths.state_dir.clone())
            .join("tokpress.cmd")
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        paths.state_dir.join("tokpress.service")
    }
}

pub(crate) fn platform_kind() -> &'static str {
    #[cfg(target_os = "linux")]
    {
        "systemd"
    }
    #[cfg(target_os = "macos")]
    {
        "launchd"
    }
    #[cfg(windows)]
    {
        "windows-startup"
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        "unsupported"
    }
}

pub(crate) fn status(paths: &SetupPaths, no_commands: bool) -> ServiceStatus {
    let path = current_path(paths);
    let installed = path.is_file();
    let mut running = None;
    if installed && !commands_disabled(no_commands) {
        running = query_running();
    }
    ServiceStatus {
        kind: platform_kind(),
        path,
        installed,
        running,
    }
}

fn query_running() -> Option<bool> {
    #[cfg(target_os = "linux")]
    {
        let output = Command::new("systemctl")
            .args(["--user", "is-active", "tokpress.service"])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        let text = text.trim();
        if text == "active" {
            Some(true)
        } else if matches!(text, "inactive" | "failed" | "unknown") {
            Some(false)
        } else {
            None
        }
    }
    #[cfg(target_os = "macos")]
    {
        let output = Command::new("launchctl")
            .args(["print", &format!("gui/{}/com.tokpress.proxy", uid())])
            .output()
            .ok()?;
        Some(output.status.success())
    }
    #[cfg(windows)]
    {
        None
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        None
    }
}

pub(crate) fn start(
    service: &ServiceRecord,
    no_commands: bool,
) -> Result<Vec<String>, String> {
    let mut warnings = Vec::new();
    if commands_disabled(no_commands) {
        return Ok(warnings);
    }
    match service.kind.as_str() {
        "systemd" => {
            run_warning("systemctl", &["--user", "daemon-reload"], &mut warnings);
            run_warning(
                "systemctl",
                &["--user", "enable", "--now", "tokpress.service"],
                &mut warnings,
            );
        }
        "launchd" => {
            let uid = uid();
            let _ = Command::new("launchctl")
                .args(["bootout", &format!("gui/{uid}"), &service.path])
                .output();
            run_warning(
                "launchctl",
                &["bootstrap", &format!("gui/{uid}"), &service.path],
                &mut warnings,
            );
        }
        "windows-startup" => {
            // The file in the Startup folder is the whole installation; it is
            // started by Windows at the next login.
        }
        _ => warnings.push(format!(
            "no service manager for this platform ({}); the proxy can still be run with `tokpress serve`",
            service.kind
        )),
    }
    Ok(warnings)
}

pub(crate) fn stop(
    service: &ServiceRecord,
    no_commands: bool,
) -> Result<Vec<String>, String> {
    let mut warnings = Vec::new();
    if commands_disabled(no_commands) {
        return Ok(warnings);
    }
    match service.kind.as_str() {
        "systemd" => {
            run_warning(
                "systemctl",
                &["--user", "disable", "--now", "tokpress.service"],
                &mut warnings,
            );
        }
        "launchd" => {
            let _ = Command::new("launchctl")
                .args([
                    "bootout",
                    &format!("gui/{}/com.tokpress.proxy", uid()),
                ])
                .output();
        }
        _ => {}
    }
    Ok(warnings)
}

pub(crate) fn reload_after_remove(
    service: &ServiceRecord,
    no_commands: bool,
) -> Result<(), String> {
    if commands_disabled(no_commands) {
        return Ok(());
    }
    if service.kind == "systemd" {
        let _ = Command::new("systemctl")
            .args(["--user", "daemon-reload"])
            .output();
    }
    Ok(())
}

fn run_warning(command: &str, args: &[&str], warnings: &mut Vec<String>) {
    match Command::new(command).args(args).output() {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            let detail = String::from_utf8_lossy(&output.stderr);
            let detail = detail.trim();
            if detail.is_empty() {
                warnings.push(format!("{command} {} failed", args.join(" ")));
            } else {
                warnings.push(format!("{command} {}: {detail}", args.join(" ")));
            }
        }
        Err(error) => warnings.push(format!("could not run {command}: {error}")),
    }
}

fn commands_disabled(no_commands: bool) -> bool {
    no_commands || super::env_path("TOKPRESS_SETUP_NO_COMMANDS").is_some()
}

fn current_exe() -> Result<String, String> {
    std::env::current_exe()
        .map(|path| path.display().to_string())
        .map_err(|error| format!("cannot locate the tokpress binary: {error}"))
}

pub(crate) fn systemd_unit(binary: &str, listen: &str) -> String {
    format!(
        "[Unit]\nDescription=tokpress local AI proxy\nDocumentation=https://github.com/foisalislambd/tokpress\nAfter=network-online.target\nWants=network-online.target\n\n[Service]\nType=simple\nExecStart={} serve --listen {}\nRestart=on-failure\nRestartSec=2\nEnvironment=RUST_LOG=warn\n\n[Install]\nWantedBy=default.target\n",
        systemd_quote(binary),
        systemd_quote(listen),
    )
}

pub(crate) fn systemd_quote(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%");
    format!("\"{escaped}\"")
}

#[allow(dead_code)]
pub(crate) fn launchd_plist(binary: &str, listen: &str, state_dir: &std::path::Path) -> String {
    let log = state_dir.join("tokpress.log");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>com.tokpress.proxy</string>\n  <key>ProgramArguments</key>\n  <array>\n    <string>{}</string>\n    <string>serve</string>\n    <string>--listen</string>\n    <string>{}</string>\n  </array>\n  <key>RunAtLoad</key>\n  <true/>\n  <key>KeepAlive</key>\n  <dict>\n    <key>SuccessfulExit</key>\n    <false/>\n  </dict>\n  <key>StandardOutPath</key>\n  <string>{}</string>\n  <key>StandardErrorPath</key>\n  <string>{}</string>\n</dict>\n</plist>\n",
        xml_escape(binary),
        xml_escape(listen),
        xml_escape(&log.display().to_string()),
        xml_escape(&log.display().to_string()),
    )
}

#[allow(dead_code)]
fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[allow(dead_code)]
pub(crate) fn windows_startup(binary: &str, listen: &str) -> String {
    format!(
        "@echo off\r\nstart \"tokpress\" /min \"{}\" serve --listen {}\r\n",
        binary.replace('"', "\"\""),
        listen.replace('"', ""),
    )
}

fn uid() -> String {
    Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "0".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systemd_unit_quotes_paths_and_keeps_the_foreground_command() {
        let unit = systemd_unit("/opt/my tools/tokpress", "127.0.0.1:8787");
        assert!(unit.contains("ExecStart=\"/opt/my tools/tokpress\" serve --listen \"127.0.0.1:8787\""));
        assert!(unit.contains("WantedBy=default.target"));
        assert!(unit.contains("Restart=on-failure"));
        assert_eq!(systemd_quote("a%b"), "\"a%%b\"");
    }

    #[test]
    fn launchd_plist_is_valid_and_contains_no_keys() {
        let plist = launchd_plist(
            "/Applications/tokpress & co",
            "127.0.0.1:8787",
            std::path::Path::new("/tmp/state"),
        );
        assert!(plist.contains("<string>/Applications/tokpress &amp; co</string>"));
        assert!(plist.contains("<string>serve</string>"));
        assert!(plist.contains("com.tokpress.proxy"));
        assert!(!plist.contains("sk-"));
    }

    #[test]
    fn windows_startup_uses_the_foreground_serve_command() {
        let cmd = windows_startup("C:\\Program Files\\tokpress.exe", "127.0.0.1:8787");
        assert!(cmd.contains("serve --listen 127.0.0.1:8787"));
        assert!(!cmd.contains("Authorization"));
    }
}
