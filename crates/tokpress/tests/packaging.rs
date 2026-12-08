//! Packaging and install-method tests (milestone M8).
//!
//! These tests keep the release matrix, npm packages, install scripts, Homebrew
//! formula and packaging documentation in sync. They never contact a real
//! network: the shell installer runs against a loopback mock release server, and
//! generated artifacts stay in temporary directories. No real credentials are
//! used anywhere.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

#[cfg(unix)]
use std::collections::BTreeMap;
#[cfg(unix)]
use std::io;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::process::Output;
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
#[cfg(unix)]
use std::sync::{Arc, Mutex};
#[cfg(unix)]
use std::thread::{self, JoinHandle};
#[cfg(unix)]
use std::time::Duration;

#[cfg(unix)]
static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

#[cfg(unix)]
const UNIX_TARGET: &str = "x86_64-unknown-linux-gnu";

#[cfg(unix)]
const FAKE_TOKPRESS: &str = "#!/bin/sh\n\
if [ \"${1:-}\" = \"--version\" ]; then\n\
  echo 'tokpress 0.0.1-test'\n\
else\n\
  echo \"fake tokpress $*\"\n\
fi\n";

#[cfg(unix)]
struct TempDir(PathBuf);

#[cfg(unix)]
impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "tokpress-packaging-{}-{}-{}",
            std::process::id(),
            label,
            TEMP_COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temporary directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(unix)]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repository root")
}

fn crate_version() -> String {
    let manifest = fs::read_to_string(repo_root().join("Cargo.toml")).expect("workspace manifest");
    manifest
        .lines()
        .find_map(|line| {
            line.strip_prefix("version = \"")
                .and_then(|rest| rest.strip_suffix('"'))
        })
        .expect("workspace version")
        .to_string()
}

struct Target {
    triple: String,
    os: String,
    arch: String,
    npm: String,
}

impl Target {
    fn npm_platform(&self) -> String {
        format!("{}-{}", self.os, self.arch)
    }

    /// In-repo `npm/platforms/` directory for this package. Scoped public
    /// names such as `@tokpress/win32-x64` flatten to `tokpress-win32-x64`.
    fn npm_dir(&self) -> String {
        npm_package_dir(&self.npm)
    }

    /// GitHub Packages name under `@foisalislambd`.
    fn github_packages_name(&self) -> String {
        format!("@foisalislambd/{}", self.npm_dir())
    }
}

/// Flatten a public npm name to the in-repo platforms/ directory name.
fn npm_package_dir(name: &str) -> String {
    name.trim_start_matches('@').replace('/', "-")
}

fn targets() -> Vec<Target> {
    let raw = fs::read_to_string(repo_root().join("packaging/targets.json"))
        .expect("packaging/targets.json");
    let value: Value = serde_json::from_str(&raw).expect("targets JSON");
    value["targets"]
        .as_array()
        .expect("targets array")
        .iter()
        .map(|target| Target {
            triple: target["triple"].as_str().expect("triple").to_string(),
            os: target["os"].as_str().expect("os").to_string(),
            arch: target["arch"].as_str().expect("arch").to_string(),
            npm: target["npm"].as_str().expect("npm").to_string(),
        })
        .collect()
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).expect("read JSON")).expect("parse JSON")
}

fn command_available(name: &str) -> bool {
    Command::new(name)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn walk_files(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_files(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

#[cfg(unix)]
fn copy_tree(source: &Path, destination: &Path) -> io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Release matrix and npm metadata
// ---------------------------------------------------------------------------

#[test]
fn release_matrix_matches_targets_npm_and_installers() {
    let targets = targets();
    assert_eq!(targets.len(), 6, "six release targets");

    let manifest = read_json(&repo_root().join("packaging/targets.json"));
    assert_eq!(manifest["repository"], "foisalislambd/tokpress");
    assert_eq!(manifest["crate"], "tokpress");
    assert_eq!(manifest["archive"], "tokpress-{target}.tar.gz");
    assert_eq!(manifest["checksum"], "tokpress-{target}.tar.gz.sha256");

    let root_package = read_json(&repo_root().join("npm/tokpress/package.json"));
    let version = crate_version();
    assert_eq!(root_package["version"].as_str(), Some(version.as_str()));
    assert_eq!(root_package["name"], "tokpress");
    assert_eq!(root_package["bin"]["tokpress"], "bin/tokpress.js");
    assert_eq!(root_package["license"], "Apache-2.0");

    let install_sh =
        fs::read_to_string(repo_root().join("scripts/install.sh")).expect("install.sh");
    let install_ps1 =
        fs::read_to_string(repo_root().join("scripts/install.ps1")).expect("install.ps1");

    let mut platforms = std::collections::BTreeSet::new();
    let mut triples = std::collections::BTreeSet::new();
    for target in &targets {
        assert!(
            triples.insert(target.triple.clone()),
            "duplicate target triple {}",
            target.triple
        );
        assert!(
            platforms.insert(target.npm.clone()),
            "duplicate npm package {}",
            target.npm
        );
        assert!(
            target.triple.contains(match target.os.as_str() {
                "linux" => "linux",
                "darwin" => "apple-darwin",
                "win32" => "windows",
                other => panic!("unexpected os {other}"),
            }),
            "triple {} and os {} disagree",
            target.triple,
            target.os
        );

        let dependency = &root_package["optionalDependencies"][target.npm.as_str()];
        assert_eq!(
            dependency,
            &Value::String(version.clone()),
            "optional dependency version for {}",
            target.npm
        );

        let platform_dir = repo_root().join("npm/platforms").join(target.npm_dir());
        let platform = read_json(&platform_dir.join("package.json"));
        assert_eq!(platform["name"].as_str(), Some(target.npm.as_str()));
        assert_eq!(platform["version"].as_str(), Some(version.as_str()));
        assert_eq!(platform["license"], "Apache-2.0");
        assert_eq!(platform["os"][0].as_str(), Some(target.os.as_str()));
        assert_eq!(platform["cpu"][0].as_str(), Some(target.arch.as_str()));
        assert_eq!(platform["main"], "index.js");
        let files = platform["files"].as_array().expect("files array");
        assert!(files.iter().any(|file| file.as_str() == Some("bin")));
        assert!(files.iter().any(|file| file.as_str() == Some("index.js")));
        assert!(platform_dir.join("index.js").is_file());

        if target.os == "win32" {
            assert!(
                install_ps1.contains(&target.triple),
                "install.ps1 must know {}",
                target.triple
            );
        } else {
            assert!(
                install_sh.contains(&target.triple),
                "install.sh must know {}",
                target.triple
            );
        }

        let packaging_readme =
            fs::read_to_string(repo_root().join("packaging/README.md")).expect("packaging README");
        assert!(packaging_readme.contains(&target.triple));
        assert!(packaging_readme.contains(&target.npm));
    }

    assert_eq!(targets.iter().filter(|t| t.os == "win32").count(), 2);
    assert_eq!(targets.iter().filter(|t| t.os == "linux").count(), 2);
    assert_eq!(targets.iter().filter(|t| t.os == "darwin").count(), 2);
}

#[test]
fn npm_launcher_platform_table_matches_release_targets() {
    let source = fs::read_to_string(repo_root().join("npm/tokpress/lib/platform.js"))
        .expect("platform mapping");
    for target in targets() {
        let entry = format!("'{}': '{}'", target.npm_platform(), target.npm);
        assert!(
            source.contains(&entry),
            "npm/tokpress/lib/platform.js is missing {entry}"
        );
    }
    assert!(source.contains("packageNameFor"));
    assert!(source.contains("supportedPlatforms"));

    let root = read_json(&repo_root().join("npm/tokpress/package.json"));
    let optional = root["optionalDependencies"]
        .as_object()
        .expect("optionalDependencies object");
    assert_eq!(optional.len(), targets().len());
}

#[test]
fn npm_launcher_has_no_network_or_secret_access() {
    let launcher =
        fs::read_to_string(repo_root().join("npm/tokpress/bin/tokpress.js")).expect("launcher");
    assert!(launcher.contains("node:child_process"));
    assert!(launcher.contains("stdio: 'inherit'"));
    assert!(launcher.contains("process.exit"));
    for forbidden in [
        "Authorization",
        "api_key",
        "API_KEY",
        "http.request",
        "https.request",
        "fetch(",
    ] {
        assert!(
            !launcher.contains(forbidden),
            "npm launcher must not contain {forbidden}"
        );
    }
}

#[cfg(unix)]
#[test]
fn npm_launcher_runs_the_platform_binary_and_forwards_exit_code() {
    if !command_available("node") {
        eprintln!("node is not installed; skipping npm launcher execution test");
        return;
    }
    let Some(package) = package_for_current_platform() else {
        eprintln!("no npm platform package for this test platform");
        return;
    };

    let temp = TempDir::new("npm-launcher");
    let project = temp.path().join("project");
    let node_modules = project.join("node_modules");
    copy_tree(
        &repo_root().join("npm/tokpress"),
        &node_modules.join("tokpress"),
    )
    .expect("copy launcher package");

    let platform_dir = node_modules.join(package);
    fs::create_dir_all(platform_dir.join("bin")).expect("platform package");
    fs::write(
        platform_dir.join("index.js"),
        "module.exports = require('node:path').join(__dirname, 'bin', 'tokpress');\n",
    )
    .expect("platform index");
    let args_file = temp.path().join("args.txt");
    let fake_binary = platform_dir.join("bin/tokpress");
    fs::write(
        &fake_binary,
        "#!/bin/sh\n: > \"$TOKPRESS_TEST_ARGS\"\nfor arg in \"$@\"; do printf '%s\\n' \"$arg\" >> \"$TOKPRESS_TEST_ARGS\"; done\nexit 7\n",
    )
    .expect("fake binary");
    fs::set_permissions(&fake_binary, fs::Permissions::from_mode(0o755))
        .expect("chmod fake binary");

    let output = Command::new("node")
        .arg(node_modules.join("tokpress/bin/tokpress.js"))
        .args(["hello", "two words", "--flag"])
        .env("TOKPRESS_TEST_ARGS", &args_file)
        .current_dir(&project)
        .output()
        .expect("run node launcher");

    assert!(
        output.status.code() == Some(7),
        "launcher must forward the child exit code; status={:?}\nstdout={}\nstderr={}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
    let args = fs::read_to_string(&args_file).expect("forwarded args");
    assert_eq!(args, "hello\ntwo words\n--flag\n");
}

#[cfg(unix)]
#[test]
fn npm_launcher_reports_a_missing_optional_dependency() {
    if !command_available("node") {
        eprintln!("node is not installed; skipping npm launcher error test");
        return;
    }
    let Some(package) = package_for_current_platform() else {
        eprintln!("no npm platform package for this test platform");
        return;
    };

    let temp = TempDir::new("npm-missing");
    let project = temp.path().join("project");
    let node_modules = project.join("node_modules");
    copy_tree(
        &repo_root().join("npm/tokpress"),
        &node_modules.join("tokpress"),
    )
    .expect("copy launcher package");

    let output = Command::new("node")
        .arg(node_modules.join("tokpress/bin/tokpress.js"))
        .arg("--version")
        .current_dir(&project)
        .output()
        .expect("run node launcher");

    assert!(!output.status.success(), "missing binary must fail");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(package),
        "error should name the missing package: {stderr}"
    );
    assert!(
        stderr.contains("npm install -g tokpress"),
        "error should suggest npm: {stderr}"
    );
    assert!(!stderr.contains("Error:"), "no raw stack trace: {stderr}");
}

#[cfg(unix)]
fn package_for_current_platform() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("tokpress-linux-x64"),
        ("linux", "aarch64") => Some("tokpress-linux-arm64"),
        ("macos", "x86_64") => Some("tokpress-darwin-x64"),
        ("macos", "aarch64") => Some("tokpress-darwin-arm64"),
        ("windows", "x86_64") => Some("@tokpress/win32-x64"),
        ("windows", "aarch64") => Some("@tokpress/win32-arm64"),
        _ => None,
    }
}

#[test]
fn npm_node_unit_tests_pass() {
    if !command_available("node") {
        // The static mapping test above still covers the release table when
        // Node.js is unavailable (for example in a minimal Rust container).
        eprintln!("node is not installed; skipping `node --test`");
        return;
    }
    let test_file = repo_root().join("npm/tokpress/test/platform.test.js");
    let output = Command::new("node")
        .arg("--test")
        .arg(&test_file)
        .output()
        .expect("run node tests");
    assert!(
        output.status.success(),
        "node --test failed\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn npm_packages_contain_no_committed_binaries() {
    let mut files = Vec::new();
    walk_files(&repo_root().join("npm"), &mut files);
    assert!(!files.is_empty());
    for file in &files {
        let name = file
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        assert_ne!(name, "tokpress", "binary committed at {}", file.display());
        assert_ne!(
            name,
            "tokpress.exe",
            "binary committed at {}",
            file.display()
        );
        let size = fs::metadata(file).expect("metadata").len();
        assert!(
            size < 1_000_000,
            "{} is {} bytes (must stay below 1 MB)",
            file.display(),
            size
        );
        assert!(
            !file.ends_with(".tgz") && !file.ends_with(".tar.gz"),
            "generated archive committed at {}",
            file.display()
        );
    }

    let ignore = fs::read_to_string(repo_root().join(".gitignore")).expect(".gitignore");
    assert!(ignore.contains("/dist"));
    assert!(ignore.contains("npm/platforms/*/bin/"));
}

// ---------------------------------------------------------------------------
// Shell installer (Linux/macOS)
// ---------------------------------------------------------------------------

#[cfg(unix)]
struct MockRelease {
    base_url: String,
    stop: Arc<AtomicBool>,
    requested: Arc<Mutex<Vec<String>>>,
    handle: Option<JoinHandle<()>>,
}

#[cfg(unix)]
impl MockRelease {
    fn start(files: BTreeMap<String, Vec<u8>>) -> Self {
        use tiny_http::{Response, Server, StatusCode};

        let server = Server::http("127.0.0.1:0").expect("bind mock release server");
        let address = server
            .server_addr()
            .to_ip()
            .expect("mock release TCP address");
        let stop = Arc::new(AtomicBool::new(false));
        let requested = Arc::new(Mutex::new(Vec::new()));
        let stop_flag = Arc::clone(&stop);
        let log = Arc::clone(&requested);
        let handle = thread::spawn(move || {
            while !stop_flag.load(Ordering::SeqCst) {
                match server.recv_timeout(Duration::from_millis(50)) {
                    Ok(Some(request)) => {
                        let path = request.url().split('?').next().unwrap_or("").to_string();
                        log.lock().expect("request log").push(path.clone());
                        // Tests mount the release at /downloads/<asset>; key the
                        // mock by the asset file name only.
                        let key = path.rsplit('/').next().unwrap_or("").to_string();
                        let (status, body) = match files.get(&key) {
                            Some(body) => (200, body.clone()),
                            None => (404, b"not found\n".to_vec()),
                        };
                        let _ = request.respond(
                            Response::from_data(body).with_status_code(StatusCode(status)),
                        );
                    }
                    Ok(None) => {}
                    Err(_) => break,
                }
            }
        });
        Self {
            base_url: format!("http://{address}"),
            stop,
            requested,
            handle: Some(handle),
        }
    }
}

#[cfg(unix)]
impl Drop for MockRelease {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(unix)]
fn sha256_file(path: &Path) -> String {
    let candidates: [(&str, &[&str]); 3] = [
        ("sha256sum", &[]),
        ("shasum", &["-a", "256"]),
        ("openssl", &["dgst", "-sha256"]),
    ];
    for (command, args) in candidates {
        if let Ok(output) = Command::new(command).args(args).arg(path).output() {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                // `sha256sum` prints "<hash>  <path>", `openssl dgst` prints
                // "SHA2-256(<path>)= <hash>"; pick the 64-hex token either way.
                if let Some(hash) = text
                    .split_whitespace()
                    .find(|token| token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()))
                {
                    return hash.to_string();
                }
                panic!("could not parse sha256 output from {command}: {text}");
            }
        }
    }
    panic!("no SHA-256 command available");
}

#[cfg(unix)]
fn make_release_archive(root: &Path, triple: &str, binary: &str) -> (PathBuf, String) {
    let package = root.join(format!("tokpress-{triple}"));
    fs::create_dir_all(&package).expect("release package directory");
    let binary_name = if triple.contains("windows") {
        "tokpress.exe"
    } else {
        "tokpress"
    };
    let binary_path = package.join(binary_name);
    fs::write(&binary_path, binary).expect("write fake binary");
    fs::set_permissions(&binary_path, fs::Permissions::from_mode(0o755))
        .expect("chmod fake binary");

    let archive = root.join(format!("tokpress-{triple}.tar.gz"));
    let status = Command::new("tar")
        .arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(root)
        .arg(package.file_name().expect("package name"))
        .status()
        .expect("run tar");
    assert!(status.success(), "tar failed");
    let hash = sha256_file(&archive);
    (archive, hash)
}

#[cfg(unix)]
fn run_install_script(args: &[&str], envs: &[(&str, String)], home: &Path) -> Output {
    let script = repo_root().join("scripts/install.sh");
    let mut command = Command::new("sh");
    command.arg(script).args(args).env("HOME", home);
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().expect("run install.sh")
}

#[cfg(unix)]
#[test]
fn packaging_scripts_are_executable() {
    for relative in [
        "scripts/install.sh",
        "scripts/package-release.sh",
        "scripts/pack-npm.sh",
        "scripts/update-homebrew.sh",
        "scripts/publish-github-npm.sh",
        "scripts/publish-npmjs.sh",
        "scripts/publish-ghcr.sh",
        "npm/tokpress/bin/tokpress.js",
    ] {
        let path = repo_root().join(relative);
        let mode = fs::metadata(&path)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
            .permissions()
            .mode();
        assert_ne!(mode & 0o111, 0, "{relative} must be executable");
    }
}

#[cfg(unix)]
#[test]
fn install_sh_is_valid_posix_shell_and_documents_usage() {
    let script = repo_root().join("scripts/install.sh");
    let syntax = Command::new("sh")
        .arg("-n")
        .arg(&script)
        .output()
        .expect("sh -n");
    assert!(
        syntax.status.success(),
        "install.sh has a syntax error: {}",
        String::from_utf8_lossy(&syntax.stderr)
    );

    let help = Command::new("sh")
        .arg(&script)
        .arg("--help")
        .output()
        .expect("install.sh --help");
    assert!(help.status.success());
    let text = String::from_utf8_lossy(&help.stdout);
    for expected in [
        "--dir",
        "--version",
        "--base-url",
        "--target",
        "--no-verify",
        "--dry-run",
        "tokpress setup",
    ] {
        assert!(text.contains(expected), "help is missing {expected}");
    }
}

#[cfg(unix)]
#[test]
fn install_sh_downloads_verifies_and_installs() {
    let temp = TempDir::new("install-ok");
    let release = temp.path().join("release");
    fs::create_dir_all(&release).expect("release dir");
    let (archive, hash) = make_release_archive(&release, UNIX_TARGET, FAKE_TOKPRESS);
    let asset = format!("tokpress-{UNIX_TARGET}.tar.gz");

    let mut files = BTreeMap::new();
    files.insert(asset.clone(), fs::read(&archive).expect("archive bytes"));
    files.insert(
        format!("{asset}.sha256"),
        format!("{hash}  {asset}\n").into_bytes(),
    );
    let server = MockRelease::start(files);

    let bin_dir = temp.path().join("bin");
    let output = run_install_script(
        &[
            "--dir",
            bin_dir.to_str().expect("bin dir"),
            "--version",
            "v0.0.1",
        ],
        &[
            (
                "TOKPRESS_DOWNLOAD_BASE_URL",
                format!("{}/downloads", server.base_url),
            ),
            ("TOKPRESS_TARGET", UNIX_TARGET.to_string()),
        ],
        &temp.path().join("home"),
    );
    assert!(
        output.status.success(),
        "install failed\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let installed = bin_dir.join("tokpress");
    assert!(installed.is_file(), "installed binary missing");
    let run = Command::new(&installed)
        .arg("--version")
        .output()
        .expect("run installed binary");
    assert!(run.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "tokpress 0.0.1-test"
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("tokpress setup"),
        "installer must point at the setup command"
    );

    let requested = server.requested.lock().expect("request log").clone();
    assert!(requested.contains(&format!("/downloads/{asset}")));
    assert!(requested.contains(&format!("/downloads/{asset}.sha256")));
}

#[cfg(unix)]
#[test]
fn install_sh_rejects_a_bad_checksum_and_leaves_no_binary() {
    let temp = TempDir::new("install-bad-hash");
    let release = temp.path().join("release");
    fs::create_dir_all(&release).expect("release dir");
    let (archive, _) = make_release_archive(&release, UNIX_TARGET, FAKE_TOKPRESS);
    let asset = format!("tokpress-{UNIX_TARGET}.tar.gz");

    let mut files = BTreeMap::new();
    files.insert(asset.clone(), fs::read(&archive).expect("archive bytes"));
    files.insert(
        format!("{asset}.sha256"),
        format!("{}  {asset}\n", "0".repeat(64)).into_bytes(),
    );
    let server = MockRelease::start(files);

    let bin_dir = temp.path().join("bin");
    let output = run_install_script(
        &["--dir", bin_dir.to_str().expect("bin dir")],
        &[
            (
                "TOKPRESS_DOWNLOAD_BASE_URL",
                format!("{}/downloads", server.base_url),
            ),
            ("TOKPRESS_TARGET", UNIX_TARGET.to_string()),
        ],
        &temp.path().join("home"),
    );
    assert!(!output.status.success(), "bad checksum must fail");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("checksum verification failed"),
        "unexpected error: {stderr}"
    );
    assert!(
        !bin_dir.join("tokpress").exists(),
        "no binary may be installed after a failed checksum"
    );
}

#[cfg(unix)]
#[test]
fn install_sh_no_verify_warns_but_installs() {
    let temp = TempDir::new("install-no-verify");
    let release = temp.path().join("release");
    fs::create_dir_all(&release).expect("release dir");
    let (archive, _) = make_release_archive(&release, UNIX_TARGET, FAKE_TOKPRESS);
    let asset = format!("tokpress-{UNIX_TARGET}.tar.gz");

    let mut files = BTreeMap::new();
    files.insert(asset, fs::read(&archive).expect("archive bytes"));
    let server = MockRelease::start(files);

    let bin_dir = temp.path().join("bin");
    let output = run_install_script(
        &["--dir", bin_dir.to_str().expect("bin dir"), "--no-verify"],
        &[
            (
                "TOKPRESS_DOWNLOAD_BASE_URL",
                format!("{}/downloads", server.base_url),
            ),
            ("TOKPRESS_TARGET", UNIX_TARGET.to_string()),
        ],
        &temp.path().join("home"),
    );
    assert!(
        output.status.success(),
        "no-verify install failed\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("checksum verification skipped"),
        "no-verify should warn"
    );
    assert!(bin_dir.join("tokpress").is_file());
}

#[cfg(unix)]
#[test]
fn install_sh_rejects_unsupported_targets_and_missing_values() {
    let temp = TempDir::new("install-errors");
    let home = temp.path().join("home");
    let dir = temp.path().join("bin");
    let dir_text = dir.to_str().expect("bin dir").to_string();

    for target in ["x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"] {
        let output = run_install_script(&["--dir", &dir_text, "--target", target], &[], &home);
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("install.ps1"),
            "Windows target must point at the PowerShell installer"
        );
    }

    let output = run_install_script(
        &["--dir", &dir_text, "--target", "mips-unknown"],
        &[],
        &home,
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown target"));

    let output = run_install_script(&["--dir"], &[], &home);
    assert_eq!(
        output.status.code(),
        Some(2),
        "--dir without value is a usage error"
    );

    let output = run_install_script(&["--dry-run", "--dir", &dir_text], &[], &home);
    assert!(
        output.status.success(),
        "--dry-run must not need the network"
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("install:"));
    assert!(
        !dir.exists(),
        "--dry-run must not create the install directory"
    );
}

#[test]
fn install_ps1_documents_windows_verification_and_targets() {
    let script = fs::read_to_string(repo_root().join("scripts/install.ps1")).expect("install.ps1");
    for expected in [
        "x86_64-pc-windows-msvc",
        "aarch64-pc-windows-msvc",
        "Get-FileHash",
        "SHA256",
        "tar -xzf",
        "tokpress.exe",
        "tokpress setup",
        "[switch]$NoVerify",
        "[switch]$DryRun",
        "SetEnvironmentVariable(\"Path\"",
        "Invoke-WebRequest",
        "checksum verification failed",
    ] {
        assert!(
            script.contains(expected),
            "install.ps1 is missing {expected}"
        );
    }
    assert!(!script.contains("ClientSecret"));
    assert!(!script.contains("Authorization"));
    assert!(!script.contains("sha256 :no_check"));
}

// ---------------------------------------------------------------------------
// Release packaging and npm staging
// ---------------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn package_release_builds_archive_and_checksum() {
    let temp = TempDir::new("package-release");
    let fake_binary = temp.path().join("fake-tokpress");
    fs::write(&fake_binary, FAKE_TOKPRESS).expect("fake binary");
    fs::set_permissions(&fake_binary, fs::Permissions::from_mode(0o755)).expect("chmod");

    let out = temp.path().join("dist");
    let script = repo_root().join("scripts/package-release.sh");
    let output = Command::new("sh")
        .arg(&script)
        .args([
            "--target",
            UNIX_TARGET,
            "--bin",
            fake_binary.to_str().expect("fake binary path"),
            "--out",
            out.to_str().expect("output path"),
            "--version",
            "1.0.0",
        ])
        .output()
        .expect("run package-release.sh");
    assert!(
        output.status.success(),
        "packaging failed\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let asset = format!("tokpress-{UNIX_TARGET}.tar.gz");
    let archive = out.join(&asset);
    let checksum_file = out.join(format!("{asset}.sha256"));
    assert!(archive.is_file());
    assert!(checksum_file.is_file());
    let checksum = fs::read_to_string(&checksum_file).expect("checksum file");
    let expected = sha256_file(&archive);
    assert_eq!(checksum, format!("{expected}  {asset}\n"));

    let listing = Command::new("tar")
        .arg("-tzf")
        .arg(&archive)
        .output()
        .expect("list archive");
    assert!(listing.status.success());
    let listing = String::from_utf8_lossy(&listing.stdout);
    for expected_entry in [
        format!("tokpress-{UNIX_TARGET}/tokpress"),
        format!("tokpress-{UNIX_TARGET}/LICENSE"),
        format!("tokpress-{UNIX_TARGET}/NOTICE"),
        format!("tokpress-{UNIX_TARGET}/README.md"),
    ] {
        assert!(
            listing.contains(&expected_entry),
            "archive is missing {expected_entry}\n{listing}"
        );
    }

    let extract = temp.path().join("extract");
    fs::create_dir_all(&extract).expect("extract dir");
    let status = Command::new("tar")
        .arg("-xzf")
        .arg(&archive)
        .arg("-C")
        .arg(&extract)
        .status()
        .expect("extract archive");
    assert!(status.success());
    let packaged = extract
        .join(format!("tokpress-{UNIX_TARGET}"))
        .join("tokpress");
    assert_eq!(
        fs::read_to_string(&packaged).expect("packaged binary"),
        FAKE_TOKPRESS
    );
    let mode = fs::metadata(&packaged)
        .expect("metadata")
        .permissions()
        .mode();
    assert_ne!(mode & 0o111, 0, "packaged binary must stay executable");

    let plan = Command::new("sh")
        .arg(&script)
        .args(["--target", UNIX_TARGET, "--out", "dist", "--print-plan"])
        .output()
        .expect("print plan");
    assert!(plan.status.success());
    let plan = String::from_utf8_lossy(&plan.stdout);
    assert!(plan.contains(&asset));
    assert!(plan.contains(&format!("{asset}.sha256")));

    let unknown = Command::new("sh")
        .arg(&script)
        .arg("--target")
        .arg("i686-unknown-linux-gnu")
        .output()
        .expect("unknown target");
    assert!(!unknown.status.success());
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("unknown target"));
}

#[cfg(unix)]
#[test]
fn pack_npm_stages_binaries_from_release_archives() {
    let temp = TempDir::new("pack-npm");
    let npm_dir = temp.path().join("npm");
    copy_tree(&repo_root().join("npm"), &npm_dir).expect("copy npm tree");
    let release = temp.path().join("release");
    fs::create_dir_all(&release).expect("release dir");

    for target in targets() {
        let binary = if target.os == "win32" {
            "fake windows binary\n"
        } else {
            FAKE_TOKPRESS
        };
        make_release_archive(&release, &target.triple, binary);
    }

    let output = Command::new("sh")
        .arg(repo_root().join("scripts/pack-npm.sh"))
        .args([
            "--release-dir",
            release.to_str().expect("release dir"),
            "--npm-dir",
            npm_dir.to_str().expect("npm dir"),
            "--version",
            "1.0.0",
        ])
        .output()
        .expect("run pack-npm.sh");
    assert!(
        output.status.success(),
        "pack-npm failed\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    for target in targets() {
        let dir = npm_dir.join("platforms").join(target.npm_dir());
        let binary = if target.os == "win32" {
            dir.join("bin/tokpress.exe")
        } else {
            dir.join("bin/tokpress")
        };
        assert!(
            binary.is_file(),
            "missing staged binary {}",
            binary.display()
        );
        assert!(dir.join("LICENSE").is_file());
    }
    assert!(npm_dir.join("tokpress/LICENSE").is_file());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("npm publish --access public"));

    let broken_package = npm_dir.join("platforms/tokpress-linux-x64/package.json");
    let original = fs::read_to_string(&broken_package).expect("platform package");
    fs::write(
        &broken_package,
        original.replace("\"version\": \"1.0.0\"", "\"version\": \"9.9.9\""),
    )
    .expect("break version");
    let output = Command::new("sh")
        .arg(repo_root().join("scripts/pack-npm.sh"))
        .args([
            "--release-dir",
            release.to_str().expect("release dir"),
            "--npm-dir",
            npm_dir.to_str().expect("npm dir"),
        ])
        .output()
        .expect("run pack-npm.sh");
    assert!(!output.status.success(), "version drift must fail");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("update the npm packages"),
        "unexpected error: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

// ---------------------------------------------------------------------------
// Homebrew and crate metadata
// ---------------------------------------------------------------------------

#[test]
fn homebrew_formula_is_pinned_and_builds_the_crate() {
    let formula = fs::read_to_string(repo_root().join("Formula/tokpress.rb")).expect("formula");
    for expected in [
        "class Tokpress < Formula",
        "desc ",
        "homepage \"https://github.com/foisalislambd/tokpress\"",
        "tag: \"v1.0.0\"",
        "version \"1.0.0\"",
        "license \"Apache-2.0\"",
        "depends_on \"rust\" => :build",
        "std_cargo_args(path: \"crates/tokpress\")",
        "tokpress --version",
        "tokpress count",
    ] {
        assert!(formula.contains(expected), "formula is missing {expected}");
    }
    assert!(!formula.contains("sha256 :no_check"));
}

#[cfg(unix)]
#[test]
fn update_homebrew_rewrites_only_version_and_tag() {
    let temp = TempDir::new("homebrew");
    let formula = temp.path().join("tokpress.rb");
    fs::copy(repo_root().join("Formula/tokpress.rb"), &formula).expect("copy formula");

    let output = Command::new("sh")
        .arg(repo_root().join("scripts/update-homebrew.sh"))
        .args([
            "--version",
            "v1.2.3",
            "--file",
            formula.to_str().expect("formula path"),
        ])
        .output()
        .expect("run update-homebrew.sh");
    assert!(
        output.status.success(),
        "update failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let updated = fs::read_to_string(&formula).expect("updated formula");
    assert!(updated.contains("version \"1.2.3\""));
    assert!(updated.contains("tag: \"v1.2.3\""));
    assert!(!updated.contains("0.0.1"));

    if command_available("ruby") {
        let syntax = Command::new("ruby")
            .arg("-c")
            .arg(&formula)
            .output()
            .expect("ruby -c");
        assert!(
            syntax.status.success(),
            "formula does not parse: {}",
            String::from_utf8_lossy(&syntax.stderr)
        );
    }

    let output = Command::new("sh")
        .arg(repo_root().join("scripts/update-homebrew.sh"))
        .args([
            "--version",
            "not-a-version",
            "--file",
            formula.to_str().expect("formula path"),
        ])
        .output()
        .expect("run update-homebrew.sh");
    assert!(!output.status.success(), "invalid version must fail");
    assert!(String::from_utf8_lossy(&output.stderr).contains("not a semver"));
}

#[test]
fn crate_metadata_and_api_docs_are_publishable() {
    let manifest =
        fs::read_to_string(repo_root().join("crates/tokpress/Cargo.toml")).expect("crate manifest");
    for expected in [
        "description = ",
        "license.workspace = true",
        "repository.workspace = true",
        "authors = ",
        "documentation = ",
        "readme = \"README.md\"",
        "rust-version = ",
        "keywords = ",
        "categories = ",
        "[package.metadata.docs.rs]",
    ] {
        assert!(
            manifest.contains(expected),
            "crate manifest is missing {expected}"
        );
    }

    let readme =
        fs::read_to_string(repo_root().join("crates/tokpress/README.md")).expect("crate README");
    assert!(readme.contains("cargo install tokpress"));
    assert!(readme.contains("use tokpress::compress"));

    let lib = fs::read_to_string(repo_root().join("crates/tokpress/src/lib.rs")).expect("lib.rs");
    assert!(lib.contains("# Library quick start"));
    for module in [
        "pub mod compress;",
        "pub mod tokens;",
        "pub mod config;",
        "pub mod proxy;",
        "pub mod stats;",
        "pub mod setup;",
        "pub mod wrap;",
        "pub mod cli;",
    ] {
        assert!(lib.contains(module), "lib.rs is missing {module}");
    }
    assert!(lib.contains("cargo install tokpress"));
    assert!(lib.contains("npm install -g"));
}

#[test]
fn readme_lists_install_methods_easiest_first() {
    let readme = fs::read_to_string(repo_root().join("README.md")).expect("README");
    let install = readme
        .find("## Install")
        .expect("README must have an Install section");
    let npm = readme.find("### npm").expect("npm method");
    let scripts = readme
        .find("### One-line installers")
        .expect("one-line installers");
    let cargo = readme.find("### Cargo").expect("cargo method");
    let brew = readme.find("### Homebrew").expect("Homebrew method");
    let binaries = readme
        .find("### Prebuilt release binaries")
        .expect("prebuilt binaries");
    assert!(install < npm);
    assert!(npm < scripts);
    assert!(scripts < cargo);
    assert!(cargo < brew);
    assert!(brew < binaries);
    assert!(readme.contains("npm install -g tokpress"));
    assert!(readme.contains("scripts/install.sh"));
    assert!(readme.contains("scripts/install.ps1"));
    assert!(readme.contains("cargo install tokpress"));
    assert!(readme.contains("Formula/tokpress.rb"));
    assert!(readme.contains("tokpress setup"));

    let library = readme
        .find("## Library / Rust crate API")
        .expect("Rust crate API section");
    assert!(library > binaries);
    assert!(readme[library..].contains("use tokpress::compress"));
}

#[cfg(unix)]
#[test]
fn publish_github_npm_rewrites_packages_to_the_github_scope() {
    let temp = TempDir::new("github-npm");
    let release = temp.path().join("release");
    fs::create_dir_all(&release).expect("release dir");
    for target in targets() {
        let binary = if target.os == "win32" {
            "fake windows binary\n"
        } else {
            FAKE_TOKPRESS
        };
        make_release_archive(&release, &target.triple, binary);
    }

    let out = temp.path().join("scoped-npm");
    let output = Command::new("sh")
        .arg(repo_root().join("scripts/publish-github-npm.sh"))
        .args([
            "--release-dir",
            release.to_str().expect("release dir"),
            "--version",
            "1.0.0",
            "--stage-only",
            "--out",
            out.to_str().expect("out dir"),
        ])
        .output()
        .expect("run publish-github-npm.sh");
    assert!(
        output.status.success(),
        "publish-github-npm --stage-only failed\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let root = read_json(&out.join("tokpress/package.json"));
    assert_eq!(root["name"], "@foisalislambd/tokpress");
    assert_eq!(
        root["publishConfig"]["registry"],
        "https://npm.pkg.github.com"
    );
    let optional = root["optionalDependencies"]
        .as_object()
        .expect("scoped optionalDependencies");
    for target in targets() {
        let scoped = target.github_packages_name();
        assert!(
            optional.contains_key(&scoped),
            "missing scoped optional dependency {scoped}"
        );
        assert!(
            !optional.contains_key(&target.npm),
            "public name {} left behind",
            target.npm
        );
        let platform = read_json(
            &out.join("platforms")
                .join(target.npm_dir())
                .join("package.json"),
        );
        assert_eq!(platform["name"], scoped);
        assert_eq!(
            platform["publishConfig"]["registry"],
            "https://npm.pkg.github.com"
        );
    }

    // The in-repo launcher stays unscoped (`tokpress`) so the public npm
    // package name does not change. Windows platform packages are scoped
    // under @tokpress on npmjs; GitHub Packages still uses @foisalislambd.
    let git_root = read_json(&repo_root().join("npm/tokpress/package.json"));
    assert_eq!(git_root["name"], "tokpress");
}

#[cfg(unix)]
#[test]
fn publish_npmjs_stages_public_packages_without_github_scope() {
    let temp = TempDir::new("npmjs");
    let release = temp.path().join("release");
    fs::create_dir_all(&release).expect("release dir");
    for target in targets() {
        let binary = if target.os == "win32" {
            "fake windows binary\n"
        } else {
            FAKE_TOKPRESS
        };
        make_release_archive(&release, &target.triple, binary);
    }

    let out = temp.path().join("npmjs-packages");
    let output = Command::new("sh")
        .arg(repo_root().join("scripts/publish-npmjs.sh"))
        .args([
            "--release-dir",
            release.to_str().expect("release dir"),
            "--version",
            "1.0.0",
            "--stage-only",
            "--out",
            out.to_str().expect("out dir"),
        ])
        .output()
        .expect("run publish-npmjs.sh");
    assert!(
        output.status.success(),
        "publish-npmjs --stage-only failed\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let root = read_json(&out.join("tokpress/package.json"));
    assert_eq!(root["name"], "tokpress");
    assert_eq!(
        root["publishConfig"]["registry"],
        "https://registry.npmjs.org"
    );
    assert_eq!(root["publishConfig"]["access"], "public");
    let optional = root["optionalDependencies"]
        .as_object()
        .expect("public optionalDependencies");
    for target in targets() {
        assert!(
            optional.contains_key(&target.npm),
            "missing public optional dependency {}",
            target.npm
        );
        let github = target.github_packages_name();
        assert!(
            !optional.contains_key(&github),
            "GitHub Packages name {github} should not appear in the npmjs package"
        );
        let platform = read_json(
            &out.join("platforms")
                .join(target.npm_dir())
                .join("package.json"),
        );
        assert_eq!(platform["name"], target.npm);
        assert_eq!(
            platform["publishConfig"]["registry"],
            "https://registry.npmjs.org"
        );
        assert_eq!(platform["publishConfig"]["access"], "public");
        let exe = if target.os == "win32" {
            "tokpress.exe"
        } else {
            "tokpress"
        };
        assert!(
            out.join("platforms")
                .join(target.npm_dir())
                .join("bin")
                .join(exe)
                .is_file(),
            "missing staged binary for {}",
            target.npm
        );
    }
}

#[cfg(unix)]
#[test]
fn publish_ghcr_stages_linux_binaries_for_both_architectures() {
    let temp = TempDir::new("github-ghcr");
    let release = temp.path().join("release");
    fs::create_dir_all(&release).expect("release dir");
    make_release_archive(&release, "x86_64-unknown-linux-gnu", FAKE_TOKPRESS);
    make_release_archive(&release, "aarch64-unknown-linux-gnu", FAKE_TOKPRESS);

    let out = temp.path().join("context");
    let output = Command::new("sh")
        .arg(repo_root().join("scripts/publish-ghcr.sh"))
        .args([
            "--release-dir",
            release.to_str().expect("release dir"),
            "--version",
            "1.0.0",
            "--stage-only",
            "--out",
            out.to_str().expect("out dir"),
        ])
        .output()
        .expect("run publish-ghcr.sh");
    assert!(
        output.status.success(),
        "publish-ghcr --stage-only failed\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(out.join("Dockerfile").is_file());
    assert!(out.join("binaries/amd64/tokpress").is_file());
    assert!(out.join("binaries/arm64/tokpress").is_file());
}

#[test]
fn github_package_scripts_never_echo_tokens() {
    for relative in [
        "scripts/publish-github-npm.sh",
        "scripts/publish-npmjs.sh",
        "scripts/publish-ghcr.sh",
        ".github/workflows/packages.yml",
        ".github/workflows/release.yml",
    ] {
        let source = fs::read_to_string(repo_root().join(relative)).expect(relative);
        for forbidden in [
            "echo $GITHUB_TOKEN",
            "echo \"$GITHUB_TOKEN\"",
            "echo ${GITHUB_TOKEN}",
            "echo $NPM_TOKEN",
            "printenv",
            "set -x",
        ] {
            assert!(
                !source.contains(forbidden),
                "{relative} must not print secrets: found {forbidden}"
            );
        }
    }
}

#[test]
fn npm_launcher_resolves_the_github_packages_scope() {
    let launcher =
        fs::read_to_string(repo_root().join("npm/tokpress/bin/tokpress.js")).expect("launcher");
    assert!(launcher.contains("githubPackagesName(packageName)"));
    assert!(launcher.contains("packageCandidates"));
}
