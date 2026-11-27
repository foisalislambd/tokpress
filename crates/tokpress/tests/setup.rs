//! End-to-end tests for `tokpress setup`, `install`, `doctor` and `uninstall`.
//!
//! Every test points the writers at a throwaway `HOME` / XDG tree and a fake
//! systemd unit directory, so no real service manager or admin session is
//! needed. Fake credentials exist only to prove they are preserved in files
//! and never printed to stdout or stderr.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::thread;

use tokpress::proxy::{Proxy, ProxyConfig};

const FAKE_KEY: &str = "sk-fake-setup-secret-not-real";

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(label: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("tokpress-setup-{}-{label}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("home")).expect("create sandbox home");
        fs::create_dir_all(root.join("xdg-config")).expect("create sandbox config");
        fs::create_dir_all(root.join("xdg-state")).expect("create sandbox state");
        Self { root }
    }

    fn home(&self) -> PathBuf {
        self.root.join("home")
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

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tokpress"));
        command
            .arg("--no-config")
            .env("HOME", self.home())
            .env("XDG_CONFIG_HOME", self.path("xdg-config"))
            .env("XDG_STATE_HOME", self.path("xdg-state"))
            .env("TOKPRESS_CONFIG_DIR", self.path("config/tokpress"))
            .env("TOKPRESS_STATE_DIR", self.path("state/tokpress"))
            .env("TOKPRESS_SYSTEMD_DIR", self.path("systemd/user"))
            .env("TOKPRESS_PROFILE", self.home().join(".profile"))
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
            .expect("run tokpress setup test command")
    }

    fn doctor(&self, extra: &[&str]) -> Output {
        let mut args = vec!["doctor", "--no-commands"];
        args.extend_from_slice(extra);
        self.run(&args)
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

/// Seed the tool config files that setup is expected to update. The contents
/// deliberately contain user settings (and a fake key) that must survive.
fn seed_tool_configs(sandbox: &Sandbox) {
    sandbox.write(
        "xdg-config/opencode/opencode.json",
        &format!(
            "{{\n  \"model\": \"gpt-4o\",\n  \"provider\": {{\n    \"openai\": {{\n      \"options\": {{\n        \"apiKey\": \"{FAKE_KEY}\"\n      }}\n    }}\n  }}\n}}\n"
        ),
    );
    sandbox.write(
        "home/.claude/settings.json",
        "{\n  \"env\": {\n    \"CLAUDE_CODE_KEEP\": \"yes\"\n  }\n}\n",
    );
    sandbox.write(
        "home/.continue/config.json",
        "{\n  \"models\": [\n    {\n      \"title\": \"my-model\",\n      \"provider\": \"openai\",\n      \"model\": \"gpt-4o-mini\"\n    }\n  ]\n}\n",
    );
    sandbox.write(
        "home/.aider.conf.yml",
        "# my aider settings\nmodel: gpt-4o\n",
    );
    sandbox.write("home/.profile", "export KEEP=1\n");
}

#[test]
fn setup_writes_service_env_profile_and_tool_configs() {
    let sandbox = Sandbox::new("writes");
    seed_tool_configs(&sandbox);

    let output = sandbox.run(&["setup", "--no-commands", "--no-start"]);
    assert!(output.status.success(), "{}", combined(&output));
    assert_no_fake_secret(&output, "setup");

    // The systemd user unit is written at the fake unit directory and keeps
    // the documented foreground command.
    let unit = sandbox.read("systemd/user/tokpress.service");
    assert!(unit.contains("ExecStart="), "{unit}");
    assert!(unit.contains("serve --listen \"127.0.0.1:8787\""), "{unit}");
    assert!(unit.contains("WantedBy=default.target"), "{unit}");
    assert_eq!(unit.matches("ExecStart=").count(), 1, "{unit}");

    // OpenAI-style clients get /v1; Anthropic gets the root URL.
    let env = sandbox.read("config/tokpress/env.sh");
    assert!(env.contains("export OPENAI_BASE_URL='http://127.0.0.1:8787/v1'"));
    assert!(env.contains("export ANTHROPIC_BASE_URL='http://127.0.0.1:8787'"));
    assert!(env.contains("export OPENROUTER_BASE_URL='http://127.0.0.1:8787/openrouter/v1'"));
    assert!(!env.contains(FAKE_KEY));

    // The shell profile gets one managed block and keeps the user's lines.
    let profile = sandbox.read("home/.profile");
    assert!(profile.contains("export KEEP=1"), "{profile}");
    assert!(profile.contains("# >>> tokpress setup >>>"), "{profile}");
    assert_eq!(profile.matches("# >>> tokpress setup >>>").count(), 1);

    // Tool configs are updated in place and keep every user setting.
    let opencode = sandbox.read("xdg-config/opencode/opencode.json");
    assert!(opencode.contains("\"model\": \"gpt-4o\""), "{opencode}");
    assert!(opencode.contains(FAKE_KEY), "{opencode}");
    assert!(
        opencode.contains("\"baseURL\": \"http://127.0.0.1:8787/v1\""),
        "{opencode}"
    );
    assert!(
        opencode.contains("\"baseURL\": \"http://127.0.0.1:8787\""),
        "{opencode}"
    );

    let claude = sandbox.read("home/.claude/settings.json");
    assert!(claude.contains("\"CLAUDE_CODE_KEEP\": \"yes\""), "{claude}");
    assert!(
        claude.contains("\"ANTHROPIC_BASE_URL\": \"http://127.0.0.1:8787\""),
        "{claude}"
    );

    let cline = sandbox.read(
        "xdg-config/Code/User/globalStorage/saoudrizwan.claude-dev/settings/cline_settings.json",
    );
    assert!(
        cline.contains("\"openAiBaseUrl\": \"http://127.0.0.1:8787/v1\""),
        "{cline}"
    );

    let continue_config = sandbox.read("home/.continue/config.json");
    assert!(
        continue_config.contains("\"title\": \"my-model\""),
        "{continue_config}"
    );
    assert!(
        continue_config.contains("\"title\": \"tokpress\""),
        "{continue_config}"
    );
    assert!(
        continue_config.contains("\"apiBase\": \"http://127.0.0.1:8787/v1\""),
        "{continue_config}"
    );

    let aider = sandbox.read("home/.aider.conf.yml");
    assert!(aider.contains("# my aider settings"), "{aider}");
    assert!(aider.contains("model: gpt-4o"), "{aider}");
    assert!(
        aider.contains("openai-api-base: http://127.0.0.1:8787/v1"),
        "{aider}"
    );
    assert!(
        aider.contains("anthropic-api-base: http://127.0.0.1:8787"),
        "{aider}"
    );

    // Every pre-existing file that setup changed has a backup on disk.
    let backups = fs::read_dir(sandbox.path("state/tokpress/backups"))
        .expect("backups directory")
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "bak"))
        .count();
    assert!(backups >= 5, "expected at least 5 backups, found {backups}");
}

#[test]
fn doctor_distinguishes_missing_and_configured_state() {
    let sandbox = Sandbox::new("doctor");

    let missing = sandbox.doctor(&[]);
    assert!(missing.status.success(), "{}", combined(&missing));
    let text = stdout(&missing);
    assert!(text.contains("tokpress doctor"), "{text}");
    assert!(text.contains("binary:"), "{text}");
    assert!(text.contains("listen: http://127.0.0.1:8787"), "{text}");
    assert!(text.contains("service: missing"), "{text}");
    assert!(text.contains("shell profile: not configured"), "{text}");
    assert!(text.contains("opencode: missing"), "{text}");
    assert!(text.contains("health: unreachable"), "{text}");
    assert_no_fake_secret(&missing, "doctor before setup");

    let setup = sandbox.run(&["setup", "--no-commands", "--no-start"]);
    assert!(setup.status.success(), "{}", combined(&setup));

    let healthy = sandbox.doctor(&[]);
    assert!(healthy.status.success(), "{}", combined(&healthy));
    let text = stdout(&healthy);
    assert!(
        text.contains("service: systemd installed"),
        "unexpected doctor report: {text}"
    );
    assert!(text.contains("service state: state unknown"), "{text}");
    assert!(text.contains("shell profile: configured"), "{text}");
    assert!(text.contains("opencode: configured"), "{text}");
    assert!(text.contains("Claude Code: configured"), "{text}");
    assert!(text.contains("Cline: configured"), "{text}");
    assert!(text.contains("Continue: configured"), "{text}");
    assert!(text.contains("Aider: configured"), "{text}");
    assert_no_fake_secret(&healthy, "doctor after setup");
}

#[test]
fn doctor_reports_a_running_proxy_health_check() {
    let sandbox = Sandbox::new("doctor-health");
    let mut config = ProxyConfig::new("http://127.0.0.1:9");
    // Bind an ephemeral port so this test cannot collide with another test
    // (or a real service) that happens to use the default 8787.
    config.listen = "127.0.0.1:0".to_string();
    let proxy = Proxy::bind(config).expect("bind health proxy");
    let address = proxy.local_addr();
    let runner = proxy.clone();
    let handle = thread::spawn(move || runner.run().expect("run health proxy"));

    let output = sandbox.doctor(&["--listen", &address.to_string()]);
    assert!(output.status.success(), "{}", combined(&output));
    let text = stdout(&output);
    assert!(text.contains("health: ok"), "{text}");
    assert!(
        text.contains(&format!("listen: http://{address}")),
        "{text}"
    );

    proxy.shutdown();
    handle.join().expect("join health proxy");
}

#[test]
fn uninstall_restores_every_changed_file_byte_for_byte() {
    let sandbox = Sandbox::new("restore");
    seed_tool_configs(&sandbox);
    let originals = [
        ("home/.profile", sandbox.read("home/.profile")),
        (
            "xdg-config/opencode/opencode.json",
            sandbox.read("xdg-config/opencode/opencode.json"),
        ),
        (
            "home/.claude/settings.json",
            sandbox.read("home/.claude/settings.json"),
        ),
        (
            "home/.continue/config.json",
            sandbox.read("home/.continue/config.json"),
        ),
        ("home/.aider.conf.yml", sandbox.read("home/.aider.conf.yml")),
    ];

    let setup = sandbox.run(&["setup", "--no-commands", "--no-start"]);
    assert!(setup.status.success(), "{}", combined(&setup));

    let uninstall = sandbox.run(&["uninstall", "--no-commands"]);
    assert!(uninstall.status.success(), "{}", combined(&uninstall));
    assert_no_fake_secret(&uninstall, "uninstall");

    for (relative, original) in originals {
        assert_eq!(
            sandbox.read(relative),
            original,
            "{relative} was not restored exactly"
        );
    }

    // Files that setup created are removed again.
    for created in [
        "config/tokpress/env.sh",
        "config/tokpress",
        "systemd/user/tokpress.service",
        "xdg-config/Code/User/globalStorage/saoudrizwan.claude-dev/settings/cline_settings.json",
        "state/tokpress/state.json",
        "state/tokpress",
    ] {
        assert!(!sandbox.exists(created), "{created} should be removed");
    }
    // The profile and seeded tool configs still exist because the user owned
    // them; they are asserted byte-identical above.
    assert!(sandbox.exists("home/.profile"));
    assert!(sandbox.exists("home/.claude/settings.json"));

    // A second uninstall is a harmless no-op.
    let again = sandbox.run(&["uninstall", "--no-commands"]);
    assert!(again.status.success(), "{}", combined(&again));
    assert!(stdout(&again).contains("nothing to remove"));
}

#[test]
fn setup_is_idempotent_and_works_again_after_uninstall() {
    let sandbox = Sandbox::new("idempotent");
    seed_tool_configs(&sandbox);
    let original_profile = sandbox.read("home/.profile");

    let first = sandbox.run(&["setup", "--no-commands", "--no-start"]);
    assert!(first.status.success(), "{}", combined(&first));
    let profile_after_first = sandbox.read("home/.profile");
    let opencode_after_first = sandbox.read("xdg-config/opencode/opencode.json");

    let second = sandbox.run(&["setup", "--no-commands", "--no-start"]);
    assert!(second.status.success(), "{}", combined(&second));
    assert!(
        stdout(&second).contains("already up to date"),
        "second setup should report no changes: {}",
        combined(&second)
    );
    assert_eq!(sandbox.read("home/.profile"), profile_after_first);
    assert_eq!(
        sandbox.read("xdg-config/opencode/opencode.json"),
        opencode_after_first
    );
    assert_eq!(
        sandbox
            .read("home/.profile")
            .matches("# >>> tokpress setup >>>")
            .count(),
        1
    );
    assert_eq!(
        sandbox
            .read("systemd/user/tokpress.service")
            .matches("ExecStart=")
            .count(),
        1
    );

    // `setup --undo` follows the same rollback path.
    let undo = sandbox.run(&["setup", "--undo", "--no-commands"]);
    assert!(undo.status.success(), "{}", combined(&undo));
    assert_eq!(sandbox.read("home/.profile"), original_profile);
    assert!(!sandbox.exists("systemd/user/tokpress.service"));
    assert!(!sandbox.exists("config/tokpress/env.sh"));

    // Setup must work again after a complete rollback.
    let third = sandbox.run(&["setup", "--no-commands", "--no-start"]);
    assert!(third.status.success(), "{}", combined(&third));
    assert!(sandbox.exists("systemd/user/tokpress.service"));
    assert!(sandbox.exists("config/tokpress/env.sh"));
    assert!(sandbox
        .read("home/.profile")
        .contains("# >>> tokpress setup >>>"));

    let doctor = sandbox.doctor(&[]);
    assert!(stdout(&doctor).contains("opencode: configured"));
}

#[test]
fn install_only_writes_the_persistent_service() {
    let sandbox = Sandbox::new("install-only");

    let output = sandbox.run(&["install", "--no-commands", "--no-start"]);
    assert!(output.status.success(), "{}", combined(&output));
    assert!(sandbox.exists("systemd/user/tokpress.service"));
    // Service-only installation must not touch env or tool configs.
    assert!(!sandbox.exists("config/tokpress/env.sh"));
    assert!(!sandbox.exists("home/.profile"));
    assert!(!sandbox.exists("xdg-config/opencode/opencode.json"));

    let doctor = sandbox.doctor(&[]);
    let text = stdout(&doctor);
    assert!(text.contains("service: systemd installed"), "{text}");
    assert!(text.contains("shell profile: not configured"), "{text}");
    assert!(text.contains("opencode: missing"), "{text}");

    let uninstall = sandbox.run(&["uninstall", "--no-commands"]);
    assert!(uninstall.status.success(), "{}", combined(&uninstall));
    assert!(!sandbox.exists("systemd/user/tokpress.service"));
    assert!(!sandbox.exists("state/tokpress/state.json"));
}

#[test]
fn setup_skips_invalid_tool_configs_instead_of_overwriting_them() {
    let sandbox = Sandbox::new("invalid-config");
    let broken = "{ not valid json\n";
    sandbox.write("xdg-config/opencode/opencode.json", broken);

    let output = sandbox.run(&["setup", "--no-commands", "--no-start"]);
    assert!(output.status.success(), "{}", combined(&output));
    // The invalid file is untouched and the user is warned.
    assert_eq!(sandbox.read("xdg-config/opencode/opencode.json"), broken);
    assert!(
        stderr(&output).contains("not valid JSON"),
        "{}",
        stderr(&output)
    );

    // Other tools are still configured, so the run is useful.
    assert!(sandbox.exists("home/.claude/settings.json"));
}

#[test]
fn setup_doctor_and_uninstall_never_print_secrets() {
    let sandbox = Sandbox::new("secrets");
    seed_tool_configs(&sandbox);

    let outputs = [
        (
            "setup",
            sandbox.run(&["setup", "--no-commands", "--no-start"]),
        ),
        ("doctor", sandbox.doctor(&[])),
        ("uninstall", sandbox.run(&["uninstall", "--no-commands"])),
    ];
    for (label, output) in outputs {
        assert!(output.status.success(), "{label}: {}", combined(&output));
        assert_no_fake_secret(&output, label);
        assert!(!combined(&output).contains("sk-"), "{label}: {output:?}");
    }

    // The rollback removed the key from the files as well.
    for relative in [
        "xdg-config/opencode/opencode.json",
        "home/.claude/settings.json",
        "home/.continue/config.json",
    ] {
        assert!(
            !sandbox.read(relative).contains("tokpress"),
            "{relative} still mentions tokpress"
        );
    }
}
