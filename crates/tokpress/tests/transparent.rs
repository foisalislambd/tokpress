//! Integration tests for optional transparent mode (milestone M10).
//!
//! The CLI tests point every writer at a throwaway `HOME` / XDG tree, a fake
//! hosts file and a fake trust directory. The TLS test uses loopback mock
//! servers only. No real trust store, hosts file or network is touched, and
//! no private key is ever printed.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use tokpress::proxy::{CacheConfig, Proxy, ProxyConfig, PruneConfig, Route};
use tokpress::transparent::ca;
use tokpress::transparent::policy::HostPolicy;
use tokpress::transparent::{ListenerConfig, TransparentListener};

const FAKE_KEY: &str = "sk-test-transparent-not-real";
const CARGO: &str = include_str!("fixtures/cargo_test_output.txt");

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(label: &str) -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "tokpress-transparent-{}-{label}-{unique}",
            std::process::id()
        ));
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
            .env(
                "TOKPRESS_TRANSPARENT_DIR",
                self.path("state/tokpress/transparent"),
            )
            .env("TOKPRESS_TRANSPARENT_HOSTS", self.path("etc/hosts"))
            .env("TOKPRESS_TRANSPARENT_TRUST_DIR", self.path("trust"))
            .env("TOKPRESS_TRANSPARENT_NO_COMMANDS", "1")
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
            .expect("run tokpress transparent test command")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn combined(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .expect("metadata for permission check")
        .permissions()
        .mode()
        & 0o777
}

fn assert_no_secret(output: &Output, context: &str) {
    let text = combined(output);
    assert!(
        !text.contains("PRIVATE KEY"),
        "{context} printed a private key"
    );
    assert!(
        !text.contains("Authorization") && !text.contains("authorization"),
        "{context} printed an Authorization header"
    );
    assert!(!text.contains(FAKE_KEY), "{context} printed a fake key");
}

#[test]
fn enable_status_and_disable_restore_hosts_and_trust_exactly() {
    let sandbox = Sandbox::new("roundtrip");
    let original = "127.0.0.1 localhost\n# keep this comment\n192.0.2.1 keep.example\n";
    sandbox.write("etc/hosts", original);
    sandbox.write("trust/tokpress-local-ca.crt", "original trust bytes\n");

    let enabled = sandbox.run(&[
        "transparent",
        "enable",
        "--port",
        "8443",
        "--proxy",
        "127.0.0.1:8787",
    ]);
    assert!(enabled.status.success(), "{}", combined(&enabled));
    assert_no_secret(&enabled, "transparent enable");
    let text = combined(&enabled);
    assert!(text.contains("enabled"), "{text}");
    assert!(text.contains("api.openai.com"), "{text}");
    assert!(text.contains("api2.cursor.sh"), "{text}");

    let hosts = sandbox.read("etc/hosts");
    assert!(hosts.starts_with(original), "{hosts}");
    assert_eq!(hosts.matches("# >>> tokpress transparent >>>").count(), 1);
    assert!(hosts.contains("127.0.0.1 api.openai.com\n"), "{hosts}");
    assert!(hosts.contains("127.0.0.1 api.anthropic.com\n"), "{hosts}");
    assert!(!hosts.contains("api2.cursor.sh"), "{hosts}");

    let trust = sandbox.read("trust/tokpress-local-ca.crt");
    assert!(trust.contains("BEGIN CERTIFICATE"), "{trust}");
    assert_ne!(trust, "original trust bytes\n");

    let state = sandbox.path("state/tokpress/transparent");
    assert!(state.join("ca-cert.pem").is_file());
    #[cfg(unix)]
    {
        assert_eq!(mode(&state), 0o700, "state directory must be private");
        for key in ["ca-key.pem", "leaf-key.pem"] {
            assert_eq!(mode(&state.join(key)), 0o600, "{key} must be private");
        }
    }

    let status = sandbox.run(&["transparent", "status"]);
    assert!(status.status.success(), "{}", combined(&status));
    assert_no_secret(&status, "transparent status");
    let text = combined(&status);
    assert!(text.contains("enabled"), "{text}");
    assert!(text.contains("TLS port 8443"), "{text}");
    assert!(text.contains("api.openai.com"), "{text}");
    assert!(text.contains("api2.cursor.sh"), "{text}");

    let disabled = sandbox.run(&["transparent", "disable"]);
    assert!(disabled.status.success(), "{}", combined(&disabled));
    assert_no_secret(&disabled, "transparent disable");
    assert_eq!(sandbox.read("etc/hosts"), original);
    assert_eq!(
        sandbox.read("trust/tokpress-local-ca.crt"),
        "original trust bytes\n"
    );
    assert!(!state.exists(), "private state should be removed");
}

#[test]
fn enable_is_idempotent_and_pinned_hosts_are_never_intercepted() {
    let sandbox = Sandbox::new("idempotent");
    let original = "127.0.0.1 localhost\n";
    sandbox.write("etc/hosts", original);

    let args = [
        "transparent",
        "enable",
        "--host",
        "api.openai.com",
        "--host",
        "api.anthropic.com",
        "--pin",
        "pinned.example.test",
        "--port",
        "8443",
    ];
    let first = sandbox.run(&args);
    assert!(first.status.success(), "{}", combined(&first));
    let second = sandbox.run(&args);
    assert!(second.status.success(), "{}", combined(&second));
    assert!(
        combined(&second).contains("re-enabled"),
        "{}",
        combined(&second)
    );

    let hosts = sandbox.read("etc/hosts");
    assert_eq!(hosts.matches("# >>> tokpress transparent >>>").count(), 1);
    assert!(hosts.contains("127.0.0.1 api.openai.com\n"), "{hosts}");
    assert!(hosts.contains("127.0.0.1 api.anthropic.com\n"), "{hosts}");
    assert!(!hosts.contains("pinned.example.test"), "{hosts}");

    let status = sandbox.run(&["transparent", "status"]);
    assert!(status.status.success(), "{}", combined(&status));
    assert!(
        combined(&status).contains("pinned.example.test"),
        "{}",
        combined(&status)
    );

    // A host that is both intercepted and pinned is rejected, and the earlier
    // working setup is left untouched.
    let conflict = sandbox.run(&[
        "transparent",
        "enable",
        "--host",
        "api.openai.com",
        "--pin",
        "api.openai.com",
    ]);
    assert!(!conflict.status.success());
    assert!(
        combined(&conflict).to_lowercase().contains("both"),
        "{}",
        combined(&conflict)
    );
    let status = sandbox.run(&["transparent", "status"]);
    assert!(
        combined(&status).contains("enabled"),
        "{}",
        combined(&status)
    );

    let disabled = sandbox.run(&["transparent", "disable"]);
    assert!(disabled.status.success(), "{}", combined(&disabled));
    assert_eq!(sandbox.read("etc/hosts"), original);
}

#[test]
fn setup_with_transparent_and_uninstall_roll_back_everything() {
    let sandbox = Sandbox::new("setup-uninstall");
    let original = "# original hosts\n127.0.0.1 localhost\n";
    sandbox.write("etc/hosts", original);

    let setup = sandbox.run(&[
        "setup",
        "--transparent",
        "--no-env",
        "--no-tools",
        "--no-start",
        "--no-commands",
        "--listen",
        "127.0.0.1:8787",
    ]);
    assert!(setup.status.success(), "{}", combined(&setup));
    assert_no_secret(&setup, "setup --transparent");
    let text = combined(&setup);
    assert!(text.contains("transparent"), "{text}");
    assert!(sandbox
        .read("etc/hosts")
        .contains("127.0.0.1 api.openai.com"));

    let status = sandbox.run(&["transparent", "status"]);
    assert!(
        combined(&status).contains("enabled"),
        "{}",
        combined(&status)
    );

    let uninstall = sandbox.run(&["uninstall", "--no-stop", "--no-commands"]);
    assert!(uninstall.status.success(), "{}", combined(&uninstall));
    assert!(
        combined(&uninstall).contains("restored transparent mode"),
        "{}",
        combined(&uninstall)
    );
    assert_eq!(sandbox.read("etc/hosts"), original);
    assert!(!sandbox.path("trust/tokpress-local-ca.crt").exists());
    assert!(!sandbox.path("state/tokpress/transparent").exists());
}

struct MockRequest {
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl MockRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(field, _)| field.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

fn read_mock_request(reader: &mut BufReader<TcpStream>) -> MockRequest {
    let mut line = String::new();
    reader.read_line(&mut line).expect("read request line");
    let path = line
        .trim_end()
        .split(' ')
        .nth(1)
        .expect("request path")
        .to_string();
    let mut headers = Vec::new();
    let mut content_length = 0usize;
    loop {
        line.clear();
        let read = reader.read_line(&mut line).expect("read header");
        assert!(read > 0, "client closed before headers ended");
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            break;
        }
        let (field, value) = trimmed.split_once(':').expect("header colon");
        let field = field.trim().to_string();
        let value = value.trim().to_string();
        if field.eq_ignore_ascii_case("content-length") {
            content_length = value.parse().expect("content-length number");
        }
        headers.push((field, value));
    }
    let mut body = vec![0u8; content_length];
    reader.read_exact(&mut body).expect("read request body");
    MockRequest {
        path,
        headers,
        body,
    }
}

fn spawn_upstream<F>(handler: F) -> (SocketAddr, JoinHandle<()>)
where
    F: FnOnce(MockRequest, TcpStream) + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock upstream");
    let address = listener.local_addr().expect("mock address");
    let handle = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accept mock client");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("mock read timeout");
        let mut reader = BufReader::new(stream.try_clone().expect("clone mock stream"));
        let request = read_mock_request(&mut reader);
        handler(request, stream);
    });
    (address, handle)
}

struct RunningProxy {
    proxy: Proxy,
    address: SocketAddr,
    runner: JoinHandle<()>,
}

fn start_proxy(upstream: String, host_routes: Vec<Route>) -> RunningProxy {
    let proxy = Proxy::bind(ProxyConfig {
        listen: "127.0.0.1:0".to_string(),
        upstream,
        routes: Vec::new(),
        host_routes,
        compress: true,
        prune: PruneConfig::default(),
        cache: CacheConfig::default(),
        max_body_bytes: 4 * 1024 * 1024,
        max_concurrent_requests: 256,
        stats: false,
        stats_store: None,
        chars_per_token: tokpress::tokens::DEFAULT_CHARS_PER_TOKEN,
        profiles: std::collections::BTreeMap::new(),
        logger: None,
    })
    .expect("bind proxy");
    let address = proxy.local_addr();
    let runner = proxy.clone();
    let runner = thread::spawn(move || runner.run().expect("proxy run"));
    RunningProxy {
        proxy,
        address,
        runner,
    }
}

fn start_listener(
    proxy_addr: SocketAddr,
    policy: HostPolicy,
    material: ca::TlsMaterial,
) -> (TransparentListener, SocketAddr, JoinHandle<()>) {
    let listener = TransparentListener::bind(ListenerConfig {
        listen: "127.0.0.1:0".to_string(),
        proxy_addr: proxy_addr.to_string(),
        policy,
        material,
        logger: None,
    })
    .expect("bind transparent listener");
    let address = listener.local_addr();
    let runner = listener.clone();
    let runner = thread::spawn(move || runner.run().expect("transparent listener run"));
    (listener, address, runner)
}

fn tls_exchange(
    address: SocketAddr,
    material: &ca::TlsMaterial,
    server_name: &str,
    request: &[u8],
) -> Result<Vec<u8>, String> {
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(rustls::pki_types::CertificateDer::from(
            material.ca_cert_der()?,
        ))
        .map_err(|error| format!("cannot trust CA certificate: {error}"))?;
    let config = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(server_name.to_string())
        .map_err(|error| format!("invalid server name: {error}"))?;
    let connection = rustls::ClientConnection::new(Arc::new(config), name)
        .map_err(|error| format!("cannot create TLS client: {error}"))?;
    let socket = TcpStream::connect_timeout(&address, Duration::from_secs(5))
        .map_err(|error| format!("cannot connect: {error}"))?;
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .map_err(|error| format!("cannot set read timeout: {error}"))?;
    let mut tls = rustls::StreamOwned::new(connection, socket);
    tls.write_all(request)
        .map_err(|error| format!("cannot write request: {error}"))?;
    tls.flush()
        .map_err(|error| format!("cannot flush request: {error}"))?;
    let mut response = Vec::new();
    tls.read_to_end(&mut response)
        .map_err(|error| format!("cannot read response: {error}"))?;
    Ok(response)
}

#[test]
fn transparent_tls_decrypts_compresses_and_forwards() {
    let body = serde_json::json!({
        "model": "gpt-test",
        "messages": [
            {"role": "system", "content": "You are terse."},
            {"role": "user", "content": "run the tests"},
            {"role": "tool", "tool_call_id": "call_1", "content": CARGO}
        ],
        "stream": false
    })
    .to_string();

    let (mock_address, mock) = spawn_upstream(move |request, mut stream| {
        assert_eq!(request.path, "/v1/chat/completions");
        assert_eq!(
            request.header("authorization"),
            Some("Bearer sk-test-transparent-not-real")
        );
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let content = body["messages"][2]["content"]
            .as_str()
            .expect("tool content is a string");
        assert!(
            content.len() < CARGO.len(),
            "tool output must be compressed"
        );
        assert!(content.contains("error[E0425]"), "{content}");
        assert!(content.contains("test result: FAILED"), "{content}");
        let response =
            br#"{"id":"chatcmpl-transparent","choices":[{"message":{"role":"assistant","content":"ok"}}]}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            response.len()
        )
        .expect("write mock response head");
        stream
            .write_all(response)
            .expect("write mock response body");
        stream.flush().expect("flush mock response");
    });

    let proxy = start_proxy(
        format!("http://{mock_address}"),
        vec![Route::new(
            "api.openai.com",
            format!("http://{mock_address}"),
        )],
    );
    let policy = HostPolicy::new(
        &["api.openai.com".to_string()],
        &["api2.cursor.sh".to_string()],
    )
    .expect("host policy");
    let material =
        ca::generate_material(&["api.openai.com".to_string(), "api2.cursor.sh".to_string()])
            .expect("certificate material");
    let (listener, listener_address, listener_runner) =
        start_listener(proxy.address, policy, material.clone());

    let request = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: api.openai.com\r\nAuthorization: Bearer {FAKE_KEY}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let raw = tls_exchange(
        listener_address,
        &material,
        "api.openai.com",
        request.as_bytes(),
    )
    .expect("TLS exchange");
    let text = String::from_utf8_lossy(&raw);
    assert!(text.starts_with("HTTP/1.1 200"), "{text}");
    assert!(text.contains("chatcmpl-transparent"), "{text}");
    assert!(!text.contains(FAKE_KEY), "response echoed the request key");

    mock.join().expect("mock upstream thread");
    listener.shutdown();
    listener_runner.join().expect("transparent listener thread");
    proxy.proxy.shutdown();
    proxy.runner.join().expect("proxy thread");
}

#[test]
fn transparent_listener_skips_pinned_and_rejects_unlisted_host_headers() {
    let policy = HostPolicy::new(
        &["api.openai.com".to_string()],
        &["api2.cursor.sh".to_string()],
    )
    .expect("host policy");
    let material =
        ca::generate_material(&["api.openai.com".to_string(), "api2.cursor.sh".to_string()])
            .expect("certificate material");

    // Use a port that was just closed so an attempted forward would fail with
    // 502. Pinned and mismatched hosts must never reach that point.
    let closed = TcpListener::bind("127.0.0.1:0").expect("reserve closed port");
    let closed_address = closed.local_addr().expect("closed address");
    drop(closed);

    let listener = TransparentListener::bind(ListenerConfig {
        listen: "127.0.0.1:0".to_string(),
        proxy_addr: closed_address.to_string(),
        policy,
        material: material.clone(),
        logger: None,
    })
    .expect("bind transparent listener");
    let address = listener.local_addr();
    let runner = listener.clone();
    let runner = thread::spawn(move || runner.run().expect("transparent listener run"));

    let pinned_request =
        b"GET /v1/models HTTP/1.1\r\nHost: api2.cursor.sh\r\nConnection: close\r\n\r\n";
    // Dropping a TLS stream without close_notify is an acceptable signal that
    // the host was skipped; the important part is no HTTP response.
    if let Ok(raw) = tls_exchange(address, &material, "api2.cursor.sh", pinned_request) {
        assert!(
            raw.is_empty(),
            "pinned host must not get a proxied response: {}",
            String::from_utf8_lossy(&raw)
        );
    }

    let mismatched_request =
        b"GET /v1/models HTTP/1.1\r\nHost: evil.example\r\nConnection: close\r\n\r\n";
    let raw = tls_exchange(address, &material, "api.openai.com", mismatched_request)
        .expect("TLS exchange for rejected Host");
    let text = String::from_utf8_lossy(&raw);
    assert!(text.starts_with("HTTP/1.1 403"), "{text}");
    assert!(text.contains("allow-list"), "{text}");
    assert!(!text.contains("502"), "{text}");

    listener.shutdown();
    runner.join().expect("transparent listener thread");
}
