//! End-to-end tests for `tokpress wrap` / `tokpress unwrap` (milestone M7b).
//!
//! Fake tool binaries are tiny shell scripts written by the test, and every
//! test uses a throwaway `HOME`/XDG tree plus loopback proxy, so nothing real
//! is configured or launched. Fake credentials only prove they are preserved
//! and never printed.

#![cfg(unix)]

use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use tokpress::proxy::{Proxy, ProxyConfig};

const FAKE_KEY: &str = "sk-fake-wrap-secret-not-real";

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(label: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("tokpress-wrap-{}-{label}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("home")).expect("create sandbox home");
        fs::create_dir_all(root.join("xdg-config")).expect("create sandbox config");
        fs::create_dir_all(root.join("xdg-state")).expect("create sandbox state");
        fs::create_dir_all(root.join("bin")).expect("create sandbox bin");
        Self { root }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create fixture parent");
        }
        fs::write(&path, text).expect("write fixture");
    }

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path(relative)).expect("read sandbox file")
    }

    fn exists(&self, relative: &str) -> bool {
        self.path(relative).exists()
    }

    fn script(&self, name: &str, body: &str) -> PathBuf {
        let path = self.path(&format!("bin/{name}"));
        fs::write(&path, body).expect("write fake tool");
        let mut permissions = fs::metadata(&path).expect("stat fake tool").permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&path, permissions).expect("chmod fake tool");
        path
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tokpress"));
        command
            .arg("--no-config")
            .env("HOME", self.path("home"))
            .env("XDG_CONFIG_HOME", self.path("xdg-config"))
            .env("XDG_STATE_HOME", self.path("xdg-state"))
            .env("TOKPRESS_STATE_DIR", self.path("state/tokpress"))
            .env("TOKPRESS_CONFIG_DIR", self.path("config/tokpress"))
            .env("TOKPRESS_SETUP_NO_COMMANDS", "1")
            .env("TOKPRESS_RECORD_STATS", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command()
            .args(args)
            .output()
            .expect("run tokpress wrap test command")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn combined(output: &Output) -> String {
    format!("{}{}", stdout(output), stderr(output))
}

fn assert_no_fake_secret(output: &Output, context: &str) {
    let text = combined(output);
    assert!(!text.contains(FAKE_KEY), "{context} printed the fake key");
    assert!(
        !text.contains("Authorization") && !text.contains("authorization"),
        "{context} printed an Authorization header"
    );
}

fn start_proxy() -> (Proxy, SocketAddr, thread::JoinHandle<()>) {
    let mut config = ProxyConfig::new("http://127.0.0.1:9");
    config.listen = "127.0.0.1:0".to_string();
    let proxy = Proxy::bind(config).expect("bind test proxy");
    let address = proxy.local_addr();
    let runner = proxy.clone();
    let handle = thread::spawn(move || runner.run().expect("run test proxy"));
    (proxy, address, handle)
}

fn proxy_answers(address: SocketAddr) -> bool {
    let Ok(mut stream) = TcpStream::connect_timeout(&address, Duration::from_millis(200)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
    if write!(
        stream,
        "GET /health HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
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
    text.starts_with("HTTP/1.1 200") && text.contains("\"status\":\"ok\"")
}

fn free_address() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("reserve a free port");
    let address = listener.local_addr().expect("free port address");
    drop(listener);
    address
}

const CLINE_CONFIG: &str =
    "xdg-config/Code/User/globalStorage/saoudrizwan.claude-dev/settings/cline_settings.json";

#[test]
fn wrap_opencode_uses_a_running_proxy_and_injects_session_env() {
    let sandbox = Sandbox::new("env");
    let script = sandbox.script(
        "fake-opencode",
        "#!/bin/sh\n\
         printf 'OPENAI_BASE_URL=%s\\n' \"$OPENAI_BASE_URL\"\n\
         printf 'OPENAI_API_BASE=%s\\n' \"$OPENAI_API_BASE\"\n\
         printf 'ANTHROPIC_BASE_URL=%s\\n' \"$ANTHROPIC_BASE_URL\"\n\
         printf 'ARGS=%s\\n' \"$*\"\n",
    );
    let (proxy, address, handle) = start_proxy();

    let output = sandbox.run(&[
        "wrap",
        "opencode",
        "--listen",
        &address.to_string(),
        "--command",
        &script.display().to_string(),
        "--",
        "hello",
        "two words",
    ]);
    assert!(output.status.success(), "{}", combined(&output));
    assert_no_fake_secret(&output, "wrap opencode");
    let text = stdout(&output);
    assert!(
        text.contains(&format!("OPENAI_BASE_URL=http://{address}/v1")),
        "{text}"
    );
    assert!(
        text.contains(&format!("OPENAI_API_BASE=http://{address}/v1")),
        "{text}"
    );
    assert!(
        text.contains(&format!("ANTHROPIC_BASE_URL=http://{address}/anthropic")),
        "{text}"
    );
    assert!(text.contains("ARGS=hello two words"), "{text}");
    assert!(text.contains("using the proxy already running"), "{text}");

    // Session-scoped only: no service, env file, tool config or wrap state.
    for relative in [
        "config/tokpress/env.sh",
        "systemd/user/tokpress.service",
        "xdg-config/opencode/opencode.json",
        "state/tokpress/wrap",
    ] {
        assert!(!sandbox.exists(relative), "{relative} should not exist");
    }
    // A pre-existing proxy is left running.
    assert!(
        proxy_answers(address),
        "wrap stopped a proxy it did not start"
    );
    proxy.shutdown();
    handle.join().expect("join test proxy");
}

#[test]
fn wrap_continue_uses_a_temporary_config_and_keeps_the_user_file() {
    let sandbox = Sandbox::new("continue");
    sandbox.write(
        "home/.continue/config.json",
        &format!(
            "{{\n  \"models\": [\n    {{\n      \"title\": \"my-model\",\n      \"provider\": \"openai\",\n      \"model\": \"gpt-4o-mini\",\n      \"apiKey\": \"{FAKE_KEY}\"\n    }}\n  ]\n}}\n"
        ),
    );
    let original = sandbox.read("home/.continue/config.json");
    let snapshot = sandbox.path("continue-snapshot.json");
    let script = sandbox.script(
        "fake-cn",
        &format!(
            "#!/bin/sh\n\
             printf 'DIR=%s\\n' \"$CONTINUE_GLOBAL_DIR\"\n\
             printf 'BASE=%s\\n' \"$OPENAI_BASE_URL\"\n\
             cp \"$CONTINUE_GLOBAL_DIR/config.json\" '{}'\n",
            snapshot.display()
        ),
    );
    let (proxy, address, handle) = start_proxy();

    let output = sandbox.run(&[
        "wrap",
        "continue",
        "--listen",
        &address.to_string(),
        "--command",
        &script.display().to_string(),
    ]);
    assert!(output.status.success(), "{}", combined(&output));
    assert_no_fake_secret(&output, "wrap continue");
    let text = stdout(&output);
    assert!(
        text.contains(&format!("BASE=http://{address}/v1")),
        "{text}"
    );

    // The tool saw a session config that kept the user's model and key, and
    // pointed it at the local listener. Reading the file is not printing it.
    let seen = fs::read_to_string(&snapshot).expect("read the session config snapshot");
    assert!(seen.contains("\"title\": \"my-model\""), "{seen}");
    assert!(seen.contains(FAKE_KEY), "{seen}");
    assert!(
        seen.contains(&format!("\"apiBase\": \"http://{address}/v1\"")),
        "{seen}"
    );

    let dir = text
        .lines()
        .find_map(|line| line.strip_prefix("DIR="))
        .expect("fake tool printed its session dir");
    assert!(
        !Path::new(dir).exists(),
        "temporary Continue config {dir} was not removed"
    );
    assert_eq!(
        sandbox.read("home/.continue/config.json"),
        original,
        "the user's Continue config must stay byte-identical"
    );
    assert!(!sandbox.exists("state/tokpress/wrap"));

    proxy.shutdown();
    handle.join().expect("join test proxy");
}

#[test]
fn wrap_cline_edit_is_restored_by_unwrap_after_a_killed_session() {
    let sandbox = Sandbox::new("cline-unwrap");
    let original = format!(
        "{{\n  \"openAiBaseUrl\": \"https://api.example.invalid/v1\",\n  \"apiKey\": \"{FAKE_KEY}\"\n}}\n"
    );
    sandbox.write(CLINE_CONFIG, &original);
    let pid_file = sandbox.path("tool.pid");
    let script = sandbox.script(
        "fake-cline",
        &format!("#!/bin/sh\necho $$ > '{}'\nsleep 30\n", pid_file.display()),
    );
    let (proxy, address, handle) = start_proxy();

    let mut child = sandbox
        .command()
        .args([
            "wrap",
            "cline",
            "--listen",
            &address.to_string(),
            "--command",
            &script.display().to_string(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn wrapped cline session");

    // Wait until wrap has patched the durable Cline config, then kill the
    // wrapper as if the process had crashed. The child tool is cleaned up
    // below so it cannot outlive the test.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let current = fs::read_to_string(sandbox.path(CLINE_CONFIG)).unwrap_or_default();
        if current.contains(&format!("http://{address}/v1")) {
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("wrap did not patch the Cline config in time: {current}");
        }
        thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    let patched = sandbox.read(CLINE_CONFIG);
    assert!(
        patched.contains(&format!("http://{address}/v1")),
        "{patched}"
    );
    assert!(patched.contains(FAKE_KEY), "{patched}");
    assert!(sandbox.exists("state/tokpress/wrap/cline.json"));

    let output = sandbox.run(&["unwrap", "cline"]);
    assert!(output.status.success(), "{}", combined(&output));
    assert_no_fake_secret(&output, "unwrap cline");
    assert!(stdout(&output).contains("restored"), "{}", stdout(&output));
    assert_eq!(
        sandbox.read(CLINE_CONFIG),
        original,
        "unwrap must restore the previous Cline config exactly"
    );
    assert!(!sandbox.exists("state/tokpress/wrap"));

    if let Ok(pid) = fs::read_to_string(&pid_file) {
        let _ = Command::new("kill").arg(pid.trim()).status();
    }
    proxy.shutdown();
    handle.join().expect("join test proxy");
}

#[test]
fn wrap_removes_directories_it_created_for_a_new_cline_config() {
    let sandbox = Sandbox::new("cline-created-dirs");
    let config = sandbox.path(CLINE_CONFIG);
    let snapshot = sandbox.path("cline-snapshot.json");
    assert!(!config.exists());
    let script = sandbox.script(
        "fake-cline",
        &format!(
            "#!/bin/sh\ncp '{}' '{}'\n",
            config.display(),
            snapshot.display()
        ),
    );
    let (proxy, address, handle) = start_proxy();

    let output = sandbox.run(&[
        "wrap",
        "cline",
        "--listen",
        &address.to_string(),
        "--command",
        &script.display().to_string(),
    ]);
    assert!(output.status.success(), "{}", combined(&output));
    assert_no_fake_secret(&output, "wrap cline new config");
    let seen = fs::read_to_string(&snapshot).expect("read the session Cline config snapshot");
    assert!(
        seen.contains(&format!("\"openAiBaseUrl\": \"http://{address}/v1\"")),
        "{seen}"
    );

    // Cline's config did not exist before, so the file and every directory
    // created to hold it must be gone again.
    assert!(!config.exists(), "session Cline config was not removed");
    assert!(
        !sandbox.exists("xdg-config/Code"),
        "directories created for the session Cline config were not removed"
    );
    assert!(!sandbox.exists("state/tokpress/wrap"));

    proxy.shutdown();
    handle.join().expect("join test proxy");
}

#[test]
fn wrap_cursor_prints_copy_paste_instructions() {
    let sandbox = Sandbox::new("cursor");
    let output = sandbox.run(&["wrap", "cursor", "--listen", "127.0.0.1:9911"]);
    assert!(output.status.success(), "{}", combined(&output));
    assert_no_fake_secret(&output, "wrap cursor");
    let text = stdout(&output);
    assert!(text.contains("Cursor"), "{text}");
    assert!(text.contains("Settings -> Models"), "{text}");
    assert!(text.contains("http://127.0.0.1:9911/v1"), "{text}");
    assert!(text.contains("http://127.0.0.1:9911/anthropic"), "{text}");
    assert!(text.contains("tokpress setup"), "{text}");
    assert!(!sandbox.exists("state/tokpress/wrap"));
    assert!(!sandbox.exists("systemd/user/tokpress.service"));
}

#[test]
fn wrap_unknown_tool_errors_with_the_supported_list_and_cursor_hint() {
    let sandbox = Sandbox::new("unknown");
    let output = sandbox.run(&["wrap", "not-a-tool"]);
    assert!(!output.status.success(), "{}", combined(&output));
    let text = stderr(&output);
    assert!(text.contains("unknown tool `not-a-tool`"), "{text}");
    for tool in [
        "opencode", "claude", "codex", "cline", "aider", "continue", "goose",
    ] {
        assert!(
            text.contains(tool),
            "supported tool `{tool}` missing: {text}"
        );
    }
    assert!(text.contains("Cursor"), "{text}");
    assert!(text.contains("wrap cursor"), "{text}");
    assert!(!sandbox.exists("state/tokpress/wrap"));

    let unwrap = sandbox.run(&["unwrap", "not-a-tool"]);
    assert!(!unwrap.status.success(), "{}", combined(&unwrap));
    let text = stderr(&unwrap);
    assert!(text.contains("unknown tool `not-a-tool`"), "{text}");
    assert!(text.contains("Cursor"), "{text}");
    assert!(!sandbox.exists("state/tokpress/wrap"));
}

#[test]
fn wrap_missing_binary_fails_without_leaving_state() {
    let sandbox = Sandbox::new("missing-binary");
    let empty_bin = sandbox.path("empty-bin");
    fs::create_dir_all(&empty_bin).expect("create empty PATH dir");
    let output = sandbox
        .command()
        .args(["wrap", "opencode", "--no-start-proxy"])
        .env("PATH", &empty_bin)
        .output()
        .expect("run wrap with a missing tool");
    assert!(!output.status.success(), "{}", combined(&output));
    let text = stderr(&output);
    assert!(text.contains("is not installed"), "{text}");
    assert!(text.contains("Cursor"), "{text}");
    assert!(!sandbox.exists("state/tokpress/wrap"));
}

#[test]
fn unwrap_without_a_session_is_a_harmless_no_op() {
    let sandbox = Sandbox::new("unwrap-none");
    let output = sandbox.run(&["unwrap", "opencode"]);
    assert!(output.status.success(), "{}", combined(&output));
    assert!(stdout(&output).contains("no saved opencode session"));
    assert!(!sandbox.exists("state/tokpress/wrap"));
}

#[test]
fn wrap_starts_a_foreground_proxy_and_stops_it_when_the_tool_exits() {
    let sandbox = Sandbox::new("autostart");
    let address = free_address();
    let script = sandbox.script(
        "fake-opencode",
        "#!/bin/sh\nprintf 'OPENAI_BASE_URL=%s\\n' \"$OPENAI_BASE_URL\"\n",
    );

    let output = sandbox.run(&[
        "wrap",
        "opencode",
        "--listen",
        &address.to_string(),
        "--command",
        &script.display().to_string(),
    ]);
    assert!(output.status.success(), "{}", combined(&output));
    assert_no_fake_secret(&output, "wrap autostart");
    let text = stdout(&output);
    assert!(
        text.contains(&format!("OPENAI_BASE_URL=http://{address}/v1")),
        "{text}"
    );
    assert!(text.contains("starting a session proxy"), "{text}");

    // The proxy tokpress started belongs to the session and must be gone.
    let deadline = Instant::now() + Duration::from_secs(5);
    while proxy_answers(address) {
        assert!(
            Instant::now() < deadline,
            "the session proxy on {address} was not stopped"
        );
        thread::sleep(Duration::from_millis(50));
    }
    assert!(!sandbox.exists("systemd/user/tokpress.service"));
    assert!(!sandbox.exists("config/tokpress/env.sh"));
    assert!(!sandbox.exists("state/tokpress/wrap"));
}

#[test]
fn wrap_state_can_be_recovered_by_the_next_wrap() {
    // A crash leaves state behind; starting the same tool again restores the
    // old file first, then applies a fresh session. Prove the recovery path
    // without needing a second kill.
    let sandbox = Sandbox::new("stale-state");
    let original = format!(
        "{{\n  \"openAiBaseUrl\": \"https://old.example.invalid/v1\",\n  \"apiKey\": \"{FAKE_KEY}\"\n}}\n"
    );
    sandbox.write(CLINE_CONFIG, &original);
    let (proxy, address, handle) = start_proxy();
    let script = sandbox.script("fake-cline", "#!/bin/sh\nexit 0\n");

    // First session edits and restores normally.
    let first = sandbox.run(&[
        "wrap",
        "cline",
        "--listen",
        &address.to_string(),
        "--command",
        &script.display().to_string(),
    ]);
    assert!(first.status.success(), "{}", combined(&first));
    assert_eq!(sandbox.read(CLINE_CONFIG), original);

    // Simulate the bytes a killed session would leave: a state file pointing
    // at a private backup with the same recorded path.
    let wrap_dir = sandbox.path("state/tokpress/wrap");
    let backups = wrap_dir.join("backups/cline");
    fs::create_dir_all(&backups).expect("create fake backup dir");
    fs::write(backups.join("0.bak"), original.as_bytes()).expect("write fake backup");
    fs::write(
        wrap_dir.join("cline.json"),
        format!(
            "{{\n  \"version\": 1,\n  \"tool\": \"cline\",\n  \"files\": [\n    {{\n      \"path\": \"{}\",\n      \"backup\": \"{}\",\n      \"mode\": 420\n    }}\n  ],\n  \"temp_dirs\": []\n}}\n",
            sandbox.path(CLINE_CONFIG).display(),
            backups.join("0.bak").display()
        ),
    )
    .expect("write fake wrap state");
    sandbox.write(
        CLINE_CONFIG,
        "{\"openAiBaseUrl\": \"http://stale.invalid/v1\"}\n",
    );

    let second = sandbox.run(&[
        "wrap",
        "cline",
        "--listen",
        &address.to_string(),
        "--command",
        &script.display().to_string(),
    ]);
    assert!(second.status.success(), "{}", combined(&second));
    assert!(
        stderr(&second).contains("restored"),
        "a stale session should be recovered: {}",
        stderr(&second)
    );
    assert_eq!(
        sandbox.read(CLINE_CONFIG),
        original,
        "the stale file must be restored before the new session edits it"
    );
    assert!(!sandbox.exists("state/tokpress/wrap"));

    proxy.shutdown();
    handle.join().expect("join test proxy");
}

#[test]
fn wrap_does_not_install_the_background_service_or_persistent_env() {
    let sandbox = Sandbox::new("session-only");
    let script = sandbox.script("fake-aider", "#!/bin/sh\nexit 0\n");
    let (proxy, address, handle) = start_proxy();
    let output = sandbox.run(&[
        "wrap",
        "aider",
        "--listen",
        &address.to_string(),
        "--command",
        &script.display().to_string(),
    ]);
    assert!(output.status.success(), "{}", combined(&output));
    assert_no_fake_secret(&output, "wrap aider");
    for relative in [
        "systemd/user/tokpress.service",
        "config/tokpress/env.sh",
        "home/.profile",
        "state/tokpress/state.json",
        "state/tokpress/wrap",
    ] {
        assert!(!sandbox.exists(relative), "{relative} should not exist");
    }
    proxy.shutdown();
    handle.join().expect("join test proxy");
}
