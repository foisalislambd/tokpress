//! Release and version-policy tests (milestone M9).
//!
//! `VERSION.md` is the single source of truth for the release version. These
//! tests prove that the shell policy used by `.github/workflows/release.yml`
//! implements strict semver ordering (greater / same / lower / malformed), that
//! every package version stays in sync, and that the workflow is gated on the
//! checks and never echoes a publish token.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

#[cfg(unix)]
use std::io::Write;
#[cfg(unix)]
use std::process::{Command, Output, Stdio};
#[cfg(unix)]
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(unix)]
static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repository root")
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).expect("read JSON")).expect("parse JSON")
}

/// Read the first non-empty, non-comment line of VERSION.md without running a
/// shell, so the package-sync test also works on Windows.
fn version_md_value() -> String {
    let text = fs::read_to_string(repo_root().join("VERSION.md")).expect("VERSION.md");
    let mut in_comment = false;
    for raw in text.lines() {
        let line = raw.trim();
        if in_comment {
            if line.contains("-->") {
                in_comment = false;
            }
            continue;
        }
        if line.starts_with("<!--") {
            if !line.contains("-->") {
                in_comment = true;
            }
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        return line.strip_prefix('v').unwrap_or(line).to_string();
    }
    panic!("VERSION.md must contain a version line");
}

fn workspace_version() -> String {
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

fn formula_version(text: &str) -> Option<&str> {
    text.lines().find_map(|line| {
        line.strip_prefix("  version \"")
            .and_then(|rest| rest.strip_suffix('"'))
    })
}

fn formula_tag(text: &str) -> Option<&str> {
    text.lines()
        .find_map(|line| line.strip_prefix("      tag: \"v"))
        .and_then(|rest| rest.strip_suffix('"'))
}

/// Flatten a public npm name to the in-repo platforms/ directory name.
fn npm_package_dir(name: &str) -> String {
    name.trim_start_matches('@').replace('/', "-")
}

#[test]
fn version_file_matches_every_package_version() {
    let version = version_md_value();
    assert!(
        !version.is_empty() && version.chars().next().is_some_and(|c| c.is_ascii_digit()),
        "VERSION.md must start with a numeric semver, got {version:?}"
    );
    assert_eq!(
        version,
        workspace_version(),
        "VERSION.md vs workspace crate"
    );

    let crate_manifest =
        fs::read_to_string(repo_root().join("crates/tokpress/Cargo.toml")).expect("crate manifest");
    assert!(
        crate_manifest.contains("version.workspace = true"),
        "the crate must inherit the workspace version"
    );

    let root_package = read_json(&repo_root().join("npm/tokpress/package.json"));
    assert_eq!(root_package["version"].as_str(), Some(version.as_str()));
    let optional = root_package["optionalDependencies"]
        .as_object()
        .expect("optionalDependencies");
    assert_eq!(optional.len(), 6);
    for (name, pinned) in optional {
        assert_eq!(
            pinned.as_str(),
            Some(version.as_str()),
            "optionalDependencies.{name}"
        );
        let platform = read_json(
            &repo_root()
                .join("npm/platforms")
                .join(npm_package_dir(name))
                .join("package.json"),
        );
        assert_eq!(
            platform["version"].as_str(),
            Some(version.as_str()),
            "{name} package version"
        );
    }

    let formula = fs::read_to_string(repo_root().join("Formula/tokpress.rb")).expect("formula");
    assert_eq!(
        formula_version(&formula),
        Some(version.as_str()),
        "Formula version"
    );
    assert_eq!(formula_tag(&formula), Some(version.as_str()), "Formula tag");

    let pyproject = fs::read_to_string(repo_root().join("python/pyproject.toml"))
        .expect("python/pyproject.toml");
    let pyproject_version = pyproject.lines().find_map(|line| {
        line.strip_prefix("version = \"")
            .and_then(|rest| rest.strip_suffix('"'))
    });
    assert_eq!(
        pyproject_version,
        Some(version.as_str()),
        "Python SDK pyproject version"
    );
    let python_init = fs::read_to_string(repo_root().join("python/tokpress/__init__.py"))
        .expect("python/tokpress/__init__.py");
    assert!(
        python_init.contains(&format!("__version__ = \"{version}\"")),
        "Python SDK __version__ must match VERSION.md"
    );
}

// ---------------------------------------------------------------------------
// Shell version policy (scripts/version.sh)
// ---------------------------------------------------------------------------

#[cfg(unix)]
struct TempDir(PathBuf);

#[cfg(unix)]
impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "tokpress-release-{}-{}-{}",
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

#[cfg(unix)]
fn script_path() -> PathBuf {
    repo_root().join("scripts/version.sh")
}

#[cfg(unix)]
fn run_version(args: &[&str]) -> Output {
    Command::new("sh")
        .arg(script_path())
        .args(args)
        .output()
        .expect("run scripts/version.sh")
}

#[cfg(unix)]
fn run_version_stdin(args: &[&str], input: &str) -> Output {
    let mut child = Command::new("sh")
        .arg(script_path())
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn scripts/version.sh");
    child
        .stdin
        .as_mut()
        .expect("child stdin")
        .write_all(input.as_bytes())
        .expect("write version tags");
    child.wait_with_output().expect("read version output")
}

#[cfg(unix)]
fn expect_value(output: &Output, expected: &str) {
    assert!(
        output.status.success(),
        "version.sh failed\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        expected,
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(unix)]
fn expect_failure(output: &Output) {
    assert!(
        !output.status.success(),
        "malformed input must fail\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("version: error:"),
        "failure must explain itself, got: {stderr}"
    );
    assert!(!stderr.contains("panicked"), "no panic output: {stderr}");
}

#[cfg(unix)]
#[test]
fn version_script_is_executable_and_documents_its_commands() {
    use std::os::unix::fs::PermissionsExt;

    let script = script_path();
    let mode = fs::metadata(&script)
        .expect("scripts/version.sh metadata")
        .permissions()
        .mode();
    assert_ne!(mode & 0o111, 0, "scripts/version.sh must be executable");

    let syntax = Command::new("sh")
        .arg("-n")
        .arg(&script)
        .output()
        .expect("sh -n");
    assert!(
        syntax.status.success(),
        "scripts/version.sh has a syntax error: {}",
        String::from_utf8_lossy(&syntax.stderr)
    );

    let help = run_version(&["--help"]);
    assert!(help.status.success());
    let text = String::from_utf8_lossy(&help.stdout);
    for command in ["read", "normalize", "compare", "decide", "latest"] {
        assert!(text.contains(command), "help is missing {command}");
    }
}

#[cfg(unix)]
#[test]
fn version_read_skips_comments_and_normalizes_a_leading_v() {
    expect_value(&run_version(&["read"]), &version_md_value());

    let temp = TempDir::new("read");
    let file = temp.path().join("VERSION.md");
    fs::write(&file, "# comment\n\n<!--\n9.9.9\n-->\nv1.2.3\n2.3.4\n").expect("write version file");
    expect_value(
        &run_version(&["read", file.to_str().expect("path")]),
        "1.2.3",
    );

    let comments_only = temp.path().join("empty.md");
    fs::write(&comments_only, "# only comments\n\n").expect("write empty version file");
    expect_failure(&run_version(&[
        "read",
        comments_only.to_str().expect("path"),
    ]));

    let malformed = temp.path().join("bad.md");
    fs::write(&malformed, "1.2\n").expect("write malformed version file");
    expect_failure(&run_version(&["read", malformed.to_str().expect("path")]));

    let missing = temp.path().join("missing.md");
    expect_failure(&run_version(&["read", missing.to_str().expect("path")]));
}

#[cfg(unix)]
#[test]
fn semver_comparison_rules_are_strict() {
    let cases = [
        ("1.2.3", "1.2.4", "lower"),
        ("1.2.4", "1.2.3", "greater"),
        ("v1.2.3", "1.2.3", "same"),
        ("1.10.0", "1.9.9", "greater"),
        ("2.0.0", "10.0.0", "lower"),
        ("1.0.0+build.1", "1.0.0+build.2", "same"),
        ("2.0.0-rc.1", "2.0.0", "lower"),
        ("2.0.0", "2.0.0-rc.1", "greater"),
        ("2.0.0-rc.2", "2.0.0-rc.10", "lower"),
        ("2.0.0-alpha", "2.0.0-alpha.1", "lower"),
        ("2.0.0-alpha.1", "2.0.0-alpha.beta", "lower"),
    ];
    for (a, b, expected) in cases {
        expect_value(&run_version(&["compare", a, b]), expected);
    }

    for malformed in [
        "",
        "v",
        "1",
        "1.2",
        "1.2.3.4",
        "01.2.3",
        "1.02.3",
        "1.2.03",
        "1.2.3-",
        "1.2.3-beta..1",
        "1.2.3+",
        "1.2.x",
        "1.2.3_4",
        "not-a-version",
    ] {
        expect_failure(&run_version(&["compare", malformed, "1.2.3"]));
        expect_failure(&run_version(&["compare", "1.2.3", malformed]));
    }
}

#[cfg(unix)]
#[test]
fn release_decision_requires_a_strictly_greater_version() {
    expect_value(&run_version(&["decide", "2.0.0", ""]), "true");
    expect_value(&run_version(&["decide", "2.0.0", "none"]), "true");
    expect_value(&run_version(&["decide", "2.0.0", "v2.0.0"]), "false");
    expect_value(&run_version(&["decide", "1.9.9", "v2.0.0"]), "false");
    expect_value(&run_version(&["decide", "2.0.1", "v2.0.0"]), "true");
    expect_value(&run_version(&["decide", "2.0.0-rc.1", "v1.9.0"]), "true");
    expect_value(&run_version(&["decide", "2.0.0-rc.1", "v2.0.0"]), "false");
    expect_failure(&run_version(&["decide", "not-a-version", "v1.0.0"]));
    expect_failure(&run_version(&["decide", "1.0.0", "not-a-version"]));
}

#[cfg(unix)]
#[test]
fn latest_tag_selection_uses_semver_not_string_order() {
    let output = run_version_stdin(
        &["latest"],
        "v1.9.9\nv1.10.0\nv1.2.3\nnot-a-tag\n1.10.1\nv1.10.0-rc.2\n",
    );
    expect_value(&output, "1.10.1");

    expect_value(
        &run_version_stdin(&["latest"], "v2.0.0-rc.2\nv2.0.0-rc.10\n"),
        "2.0.0-rc.10",
    );

    let none = run_version_stdin(&["latest"], "garbage\nv-not-semver\n");
    expect_value(&none, "");
}

// ---------------------------------------------------------------------------
// Workflow and documentation
// ---------------------------------------------------------------------------

fn release_workflow() -> String {
    fs::read_to_string(repo_root().join(".github/workflows/release.yml")).expect("release workflow")
}

#[test]
fn release_workflow_gates_tag_and_release_on_version_and_checks() {
    let workflow = release_workflow();
    for expected in [
        "on:",
        "push:",
        "branches: [main]",
        "workflow_dispatch:",
        "permissions:",
        "contents: write",
        "scripts/version.sh read",
        "scripts/version.sh latest",
        "scripts/version.sh decide",
        "scripts/test-all.sh",
        "needs: [version, check]",
        "needs: [version, check, build]",
        "if: needs.version.outputs.release == 'true'",
        "git tag \"$tag\" \"$GITHUB_SHA\"",
        "git push origin \"$tag\"",
        "gh release create \"$tag\"",
        "--generate-notes",
        "SHA256SUMS",
        "actions/upload-artifact@v7",
        "actions/download-artifact@v8",
        "merge-multiple: true",
    ] {
        assert!(
            workflow.contains(expected),
            "release workflow is missing {expected}"
        );
    }
    assert!(
        !workflow.contains("pull_request"),
        "the release workflow must run on push to main, not pull requests"
    );
    assert_eq!(
        workflow
            .matches("if: needs.version.outputs.release == 'true'")
            .count(),
        2,
        "both the build and release jobs must be gated"
    );
}

#[test]
fn ci_runs_the_full_test_script() {
    let workflow = release_workflow();
    assert!(
        workflow.contains("sh scripts/test-all.sh"),
        "CI must run scripts/test-all.sh"
    );

    let path = repo_root().join("scripts/test-all.sh");
    let script = fs::read_to_string(&path).expect("scripts/test-all.sh");
    for expected in [
        "cargo fmt --all --check",
        "cargo clippy --workspace --all-targets -- -D warnings",
        "cargo build --workspace",
        "cargo test --workspace",
        "mock_upstream",
        "--requests 2",
        "tokpress serve",
        " setup ",
        " doctor ",
        " uninstall ",
        "cmp \"$tmp/invalid.json\" \"$tmp/captures/request-2.body\"",
        "cmp \"$tmp/opencode.original\"",
        "cmp \"$tmp/profile.original\"",
        "nothing to remove",
        "python3 -m unittest discover",
        "python/tests",
    ] {
        assert!(
            script.contains(expected),
            "scripts/test-all.sh is missing {expected}"
        );
    }
    assert!(
        script.contains("curl "),
        "scripts/test-all.sh must exercise the proxy over loopback"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&path)
            .expect("scripts/test-all.sh metadata")
            .permissions()
            .mode();
        assert_ne!(mode & 0o111, 0, "scripts/test-all.sh must be executable");
    }
}

#[test]
fn release_workflow_builds_every_packaging_target() {
    let workflow = release_workflow();
    let manifest = read_json(&repo_root().join("packaging/targets.json"));
    let targets = manifest["targets"].as_array().expect("targets");
    assert_eq!(targets.len(), 6);
    for target in targets {
        let triple = target["triple"].as_str().expect("triple");
        assert!(
            workflow.contains(triple),
            "release workflow does not build {triple}"
        );
    }
    assert!(workflow.contains("scripts/package-release.sh"));
    assert!(workflow.contains("--target \"${{ matrix.target }}\""));
    assert!(workflow.contains("--out dist"));
}

#[test]
fn release_workflow_publishes_only_with_tokens_and_never_echoes_them() {
    let workflow = release_workflow();
    for expected in [
        "secrets.CARGO_REGISTRY_TOKEN != ''",
        "CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}",
        "cargo publish --locked --package tokpress",
        "id-token: write",
        "node-version: \"24\"",
        "npm i -g npm@latest",
        "scripts/publish-npmjs.sh --release-dir dist",
        "Trusted Publishing",
        "release.yml",
    ] {
        assert!(
            workflow.contains(expected),
            "release workflow is missing {expected}"
        );
    }
    for unexpected in ["secrets.NPM_TOKEN", "NODE_AUTH_TOKEN"] {
        assert!(
            !workflow.contains(unexpected),
            "release workflow should publish to npmjs with Trusted Publishing, found {unexpected}"
        );
    }
    let publish =
        fs::read_to_string(repo_root().join("scripts/publish-npmjs.sh")).expect("publish-npmjs.sh");
    for expected in [
        "npm publish --access public",
        "already published",
        "npm view",
    ] {
        assert!(
            publish.contains(expected),
            "publish-npmjs.sh is missing {expected}"
        );
    }
    for forbidden in [
        "echo $NPM_TOKEN",
        "echo \"$NPM_TOKEN\"",
        "echo ${NPM_TOKEN}",
        "echo $CARGO_REGISTRY_TOKEN",
        "echo \"$CARGO_REGISTRY_TOKEN\"",
        "echo ${CARGO_REGISTRY_TOKEN}",
        "set -x",
        "printenv",
        "cat \"$npmrc\"",
    ] {
        assert!(
            !workflow.contains(forbidden),
            "release workflow must not print secrets: found {forbidden}"
        );
        assert!(
            !publish.contains(forbidden),
            "publish-npmjs.sh must not print secrets: found {forbidden}"
        );
    }
}

#[test]
fn docs_document_the_version_policy_and_optional_secrets() {
    let packaging =
        fs::read_to_string(repo_root().join("packaging/README.md")).expect("packaging README");
    for expected in [
        "VERSION.md",
        "single source of truth",
        "scripts/version.sh",
        "strictly greater",
        "CARGO_REGISTRY_TOKEN",
        "Trusted Publishing",
        "release.yml",
        "SHA256SUMS",
        "never echoed",
    ] {
        assert!(
            packaging.contains(expected),
            "packaging/README.md is missing {expected}"
        );
    }

    let readme = fs::read_to_string(repo_root().join("README.md")).expect("README");
    assert!(readme.contains("VERSION.md"));
    assert!(readme.contains("CARGO_REGISTRY_TOKEN"));
}

#[test]
fn packages_workflow_publishes_an_existing_release_without_retagging() {
    let workflow = fs::read_to_string(repo_root().join(".github/workflows/packages.yml"))
        .expect("packages workflow");
    for expected in [
        "workflow_dispatch:",
        "packages: write",
        "default: \"v1.0.0\"",
        "scripts/publish-github-npm.sh",
        "scripts/publish-ghcr.sh",
        "ghcr.io",
        "npm.pkg.github.com",
        "secrets.GITHUB_TOKEN",
        "gh release download",
        "sha256sum -c --ignore-missing SHA256SUMS",
    ] {
        assert!(
            workflow.contains(expected),
            "packages workflow is missing {expected}"
        );
    }
    for forbidden in [
        "git tag ",
        "git push origin",
        "gh release create",
        "gh release upload",
        "cargo publish",
        "npm publish --access public",
        "NODE_AUTH_TOKEN",
        "pull_request",
        "echo $GITHUB_TOKEN",
        "echo \"$GITHUB_TOKEN\"",
        "echo ${GITHUB_TOKEN}",
        "echo $NPM_TOKEN",
        "set -x",
        "printenv",
        "cat \"$npmrc\"",
    ] {
        assert!(
            !workflow.contains(forbidden),
            "packages workflow must not {forbidden}"
        );
    }
}

#[test]
fn dockerfile_declares_required_oci_labels() {
    let dockerfile = fs::read_to_string(repo_root().join("Dockerfile")).expect("Dockerfile");
    for expected in [
        "org.opencontainers.image.source=\"https://github.com/foisalislambd/tokpress\"",
        "org.opencontainers.image.licenses=\"Apache-2.0\"",
        "org.opencontainers.image.description=\"Compress LLM tool output and logs — fewer tokens, every error kept.\"",
        "ENTRYPOINT [\"/usr/local/bin/tokpress\"]",
        "binaries/${TARGETARCH}/tokpress",
        "USER nobody",
    ] {
        assert!(
            dockerfile.contains(expected),
            "Dockerfile is missing {expected}"
        );
    }
}

#[test]
fn release_workflow_publishes_github_packages_with_the_builtin_token() {
    let workflow = release_workflow();
    for expected in [
        "docker/login-action@v4",
        "packages: write",
        "scripts/publish-github-npm.sh",
        "scripts/publish-ghcr.sh",
        "ghcr.io",
        "docker/setup-buildx-action@v4",
    ] {
        assert!(
            workflow.contains(expected),
            "release workflow is missing {expected}"
        );
    }
    for forbidden in [
        "echo $GITHUB_TOKEN",
        "echo \"$GITHUB_TOKEN\"",
        "echo ${GITHUB_TOKEN}",
    ] {
        assert!(
            !workflow.contains(forbidden),
            "release workflow must not print secrets: found {forbidden}"
        );
    }
}
