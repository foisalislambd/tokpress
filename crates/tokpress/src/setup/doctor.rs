//! `tokpress doctor`: a secret-free status report for beginners.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::Duration;

use super::{env, service, SetupPaths, ENV_BEGIN};
use crate::VERSION;

pub fn doctor(listen: &str, no_commands: bool) -> Result<String, String> {
    let paths = SetupPaths::discover()?;
    let commands_skipped = no_commands
        || std::env::var_os("TOKPRESS_SETUP_NO_COMMANDS")
            .filter(|value| !value.is_empty())
            .is_some();
    let mut report = String::new();
    report.push_str(&format!("tokpress doctor {VERSION}\n"));
    report.push_str(&format!(
        "binary: {}\n",
        std::env::current_exe()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| "unknown".to_string())
    ));
    report.push_str(&format!(
        "platform: {}/{}\n",
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    report.push_str(&format!("listen: http://{listen}\n"));

    let status = service::status(&paths, no_commands);
    if status.installed {
        report.push_str(&format!(
            "service: {} installed ({})\n",
            status.kind,
            status.path.display()
        ));
    } else {
        report.push_str(&format!(
            "service: missing (expected {})\n",
            status.path.display()
        ));
    }
    let running = match status.running {
        Some(true) => "running",
        Some(false) => "not running",
        None if commands_skipped => "state unknown (service commands skipped)",
        None => "state unknown (service manager unavailable)",
    };
    report.push_str(&format!("service state: {running}\n"));

    report.push_str("environment:\n");
    for (name, expected) in env::base_vars(listen) {
        let state = match std::env::var(name) {
            Ok(value) if value == expected => "set",
            Ok(_) => "set (different value)",
            Err(_) => "unset in this shell",
        };
        report.push_str(&format!("  {name}: {state}\n"));
    }
    let profile_state =
        if paths.profiles.iter().any(|profile| {
            std::fs::read_to_string(profile).is_ok_and(|text| text.contains(ENV_BEGIN))
        }) {
            "configured"
        } else {
            "not configured"
        };
    report.push_str(&format!("shell profile: {profile_state}\n"));

    report.push_str("tool configs:\n");
    for (name, path) in tool_paths(&paths) {
        report.push_str(&format!(
            "  {name}: {}\n",
            tool_state(path, &format!("http://{listen}"))
        ));
    }

    report.push_str(&format!(
        "health: {}\n",
        match health(listen) {
            Ok(()) => "ok (local proxy answered /health)".to_string(),
            Err(error) => format!("unreachable ({error})"),
        }
    ));
    Ok(report)
}

fn tool_paths(paths: &SetupPaths) -> Vec<(&'static str, &Path)> {
    vec![
        ("opencode", paths.opencode.as_path()),
        ("Claude Code", paths.claude.as_path()),
        ("Cline", paths.cline.as_path()),
        ("Continue", paths.continue_config.as_path()),
        ("Aider", paths.aider.as_path()),
    ]
}

fn tool_state(path: &Path, base: &str) -> String {
    match std::fs::read_to_string(path) {
        Ok(text) if text.contains(base) => format!("configured ({})", path.display()),
        Ok(_) => format!("present, not configured ({})", path.display()),
        Err(_) => format!("missing ({})", path.display()),
    }
}

fn health(listen: &str) -> Result<(), String> {
    let address = resolve(listen)?;
    let mut stream =
        TcpStream::connect_timeout(&address, Duration::from_millis(600)).map_err(|error| {
            match error.kind() {
                std::io::ErrorKind::ConnectionRefused => "connection refused".to_string(),
                _ => "connection failed".to_string(),
            }
        })?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
    write!(
        stream,
        "GET /health HTTP/1.1\r\nHost: {listen}\r\nConnection: close\r\n\r\n"
    )
    .map_err(|_| "could not send health request".to_string())?;
    let mut response = [0u8; 4096];
    let read = stream
        .read(&mut response)
        .map_err(|_| "could not read health response".to_string())?;
    let text = String::from_utf8_lossy(&response[..read]);
    if text.starts_with("HTTP/1.1 200")
        && text.contains("\"status\":\"ok\"")
        && text.contains("tokpress")
    {
        Ok(())
    } else {
        Err("unexpected health response".to_string())
    }
}

fn resolve(listen: &str) -> Result<SocketAddr, String> {
    listen
        .to_socket_addrs()
        .map_err(|_| "listen address is not usable".to_string())?
        .next()
        .ok_or_else(|| "listen address did not resolve".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_rejects_unusable_addresses_without_leaking_anything() {
        assert!(health("not an address").is_err());
        assert!(health("127.0.0.1:0").is_err());
    }

    #[test]
    fn tool_state_never_echoes_file_contents() {
        let dir = std::env::temp_dir().join(format!(
            "tokpress-doctor-tool-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        std::fs::write(
            &path,
            "{\"apiKey\":\"sk-secret\",\"baseURL\":\"http://127.0.0.1:8787/v1\"}",
        )
        .unwrap();
        let state = tool_state(&path, "http://127.0.0.1:8787");
        assert!(state.starts_with("configured"));
        assert!(!state.contains("sk-secret"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
