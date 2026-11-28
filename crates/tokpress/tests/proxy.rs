//! Integration tests for the local proxy (milestones M2 and M3).
//!
//! All upstreams are loopback mock servers written here. No real network calls
//! and no real credentials: the fake key below exists only to prove headers are
//! forwarded untouched and never logged.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::{json, Value};
use tokpress::proxy::{Proxy, ProxyConfig, Route};
use tokpress::stats::StatsStore;

const CARGO: &str = include_str!("fixtures/cargo_test_output.txt");
const GRADLE_FAILURE: &str = include_str!("fixtures/gradle_build_failure.txt");
const CMAKE_FAILURE: &str = include_str!("fixtures/cmake_build_failure.txt");
const VITE_FAILURE: &str = include_str!("fixtures/vite_build_failure.txt");
const ASTRO_FAILURE: &str = include_str!("fixtures/astro_build_failure.txt");
const RSPEC_FAILURE: &str = include_str!("fixtures/rspec_output.txt");
const RUBOCOP_OFFENSES: &str = include_str!("fixtures/rubocop_output.txt");
const SWIFT_FAILURE: &str = include_str!("fixtures/swift_build_failure.txt");
const XCODE_FAILURE: &str = include_str!("fixtures/xcodebuild_failure.txt");
const TERRAFORM_FAILURE: &str = include_str!("fixtures/terraform_plan_failure.txt");
const KUBECTL_DESCRIBE: &str = include_str!("fixtures/kubectl_describe_failure.txt");
const READ: &str = include_str!("fixtures/repeated_file_read.txt");
const FAKE_KEY: &str = "sk-test-tokpress-not-real";
const ANTHROPIC_FAKE_KEY: &str = "ant-test-tokpress-not-real";
const GEMINI_FAKE_KEY: &str = "gem-test-tokpress-not-real";

const GEMINI_RESPONSE: &[u8] = br#"{"candidates":[{"content":{"parts":[{"text":"The failing test is tests::test_div_zero."}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":123,"candidatesTokenCount":45,"cachedContentTokenCount":100,"totalTokenCount":168}}"#;

const ANTHROPIC_FIRST_EVENT: &[u8] = br#"event: message_start
data: {"type":"message_start","message":{"id":"msg_anthropic_test","type":"message","role":"assistant","model":"claude-test","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":10,"output_tokens":1}}}

"#;

const ANTHROPIC_REMAINING_EVENTS: &[u8] = br#"event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}

event: ping
data: {"type":"ping"}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Done"}}

event: content_block_stop
data: {"type":"content_block_stop","index":0}

event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":2}}

event: message_stop
data: {"type":"message_stop"}

"#;

struct MockRequest {
    method: String,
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

fn spawn_mock<F>(handler: F) -> (SocketAddr, JoinHandle<()>)
where
    F: FnOnce(MockRequest, TcpStream) + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock upstream");
    let address = listener.local_addr().expect("mock address");
    let handle = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accept client");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("mock read timeout");
        let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));
        let request = read_mock_request(&mut reader);
        handler(request, stream);
    });
    (address, handle)
}

fn read_mock_request(reader: &mut BufReader<TcpStream>) -> MockRequest {
    let mut line = String::new();
    reader.read_line(&mut line).expect("read request line");
    let mut parts = line.trim_end().splitn(3, ' ');
    let method = parts.next().expect("method").to_string();
    let path = parts.next().expect("path").to_string();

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
        method,
        path,
        headers,
        body,
    }
}

fn respond(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) {
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    )
    .expect("write response head");
    for (field, value) in headers {
        write!(stream, "{field}: {value}\r\n").expect("write response header");
    }
    write!(stream, "\r\n").expect("write response separator");
    stream.write_all(body).expect("write response body");
    stream.flush().expect("flush response");
}

fn write_chunk(stream: &mut TcpStream, data: &[u8]) {
    write!(stream, "{:x}\r\n", data.len()).expect("write chunk size");
    stream.write_all(data).expect("write chunk");
    stream.write_all(b"\r\n").expect("write chunk terminator");
    stream.flush().expect("flush chunk");
}

fn send_request(
    address: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> TcpStream {
    send_request_with_connection(address, method, path, headers, body, "close")
}

fn send_request_with_connection(
    address: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    connection: &str,
) -> TcpStream {
    let mut stream = TcpStream::connect(address).expect("connect proxy");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("client read timeout");
    write!(stream, "{method} {path} HTTP/1.1\r\nHost: {address}\r\n").expect("write request line");
    for (field, value) in headers {
        write!(stream, "{field}: {value}\r\n").expect("write request header");
    }
    write!(
        stream,
        "Content-Length: {}\r\nConnection: {connection}\r\n\r\n",
        body.len()
    )
    .expect("write request separator");
    stream.write_all(body).expect("write request body");
    stream.flush().expect("flush request");
    stream
}

fn read_all(stream: &mut TcpStream) -> Vec<u8> {
    let mut output = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => output.extend_from_slice(&buffer[..read]),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                break;
            }
            Err(_) => break,
        }
    }
    output
}

fn read_until_contains(stream: &mut TcpStream, buffer: &mut Vec<u8>, needle: &[u8]) {
    let mut chunk = [0u8; 1024];
    while !buffer.windows(needle.len()).any(|window| window == needle) {
        let read = stream.read(&mut chunk).expect("read streamed event");
        assert!(read > 0, "proxy closed before the first event arrived");
        buffer.extend_from_slice(&chunk[..read]);
    }
}

fn parse_response(raw: &[u8]) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("response header terminator");
    let head = String::from_utf8_lossy(&raw[..split]);
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .expect("status line")
        .split(' ')
        .nth(1)
        .expect("status code")
        .parse()
        .expect("numeric status");
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| {
            let (field, value) = line.split_once(':')?;
            Some((field.trim().to_string(), value.trim().to_string()))
        })
        .collect();
    let mut body = raw[split + 4..].to_vec();
    if header_value(&headers, "transfer-encoding")
        .map(|value| value.eq_ignore_ascii_case("chunked"))
        .unwrap_or(false)
    {
        body = decode_chunked(&body);
    }
    (status, headers, body)
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(field, _)| field.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn decode_chunked(mut body: &[u8]) -> Vec<u8> {
    let mut output = Vec::new();
    loop {
        let line_end = body
            .windows(2)
            .position(|window| window == b"\r\n")
            .expect("chunk size line");
        let size_text = std::str::from_utf8(&body[..line_end]).expect("chunk size utf8");
        let size_text = size_text.split(';').next().unwrap_or(size_text).trim();
        let size = usize::from_str_radix(size_text, 16).expect("chunk size hex");
        body = &body[line_end + 2..];
        if size == 0 {
            break;
        }
        output.extend_from_slice(&body[..size]);
        body = &body[size..];
        if body.starts_with(b"\r\n") {
            body = &body[2..];
        }
    }
    output
}

struct RunningProxy {
    proxy: Proxy,
    address: SocketAddr,
    runner: JoinHandle<()>,
    logs: Arc<Mutex<Vec<String>>>,
}

fn start_proxy(upstream: String, compress: bool, stats: bool) -> RunningProxy {
    start_proxy_with_limit(upstream, compress, stats, 4 * 1024 * 1024)
}

fn start_proxy_with_limit(
    upstream: String,
    compress: bool,
    stats: bool,
    max_body_bytes: usize,
) -> RunningProxy {
    start_proxy_with_prune(
        upstream,
        compress,
        stats,
        max_body_bytes,
        tokpress::proxy::PruneConfig::default(),
    )
}

fn start_proxy_with_prune(
    upstream: String,
    compress: bool,
    stats: bool,
    max_body_bytes: usize,
    prune: tokpress::proxy::PruneConfig,
) -> RunningProxy {
    start_proxy_with_prune_and_cache(
        upstream,
        compress,
        stats,
        max_body_bytes,
        prune,
        tokpress::proxy::CacheConfig::default(),
    )
}

fn start_proxy_with_prune_and_cache(
    upstream: String,
    compress: bool,
    stats: bool,
    max_body_bytes: usize,
    prune: tokpress::proxy::PruneConfig,
    cache: tokpress::proxy::CacheConfig,
) -> RunningProxy {
    start_proxy_full(
        upstream,
        compress,
        stats,
        max_body_bytes,
        prune,
        cache,
        None,
        tokpress::tokens::DEFAULT_CHARS_PER_TOKEN,
    )
}

fn start_proxy_with_store(
    upstream: String,
    compress: bool,
    stats: bool,
    store: StatsStore,
) -> RunningProxy {
    start_proxy_full(
        upstream,
        compress,
        stats,
        4 * 1024 * 1024,
        tokpress::proxy::PruneConfig::default(),
        tokpress::proxy::CacheConfig::default(),
        Some(store),
        tokpress::tokens::DEFAULT_CHARS_PER_TOKEN,
    )
}

#[allow(clippy::too_many_arguments)]
fn start_proxy_full(
    upstream: String,
    compress: bool,
    stats: bool,
    max_body_bytes: usize,
    prune: tokpress::proxy::PruneConfig,
    cache: tokpress::proxy::CacheConfig,
    stats_store: Option<StatsStore>,
    chars_per_token: usize,
) -> RunningProxy {
    start_proxy_config(ProxyConfig {
        listen: "127.0.0.1:0".to_string(),
        upstream,
        routes: tokpress::proxy::default_routes(),
        host_routes: Vec::new(),
        compress,
        prune,
        cache,
        max_body_bytes,
        max_concurrent_requests: 256,
        stats,
        stats_store,
        chars_per_token,
        profiles: std::collections::BTreeMap::new(),
        logger: None,
    })
}

fn start_gemini_proxy(
    upstream: String,
    stats: bool,
    stats_store: Option<StatsStore>,
) -> RunningProxy {
    start_proxy_config(ProxyConfig {
        listen: "127.0.0.1:0".to_string(),
        upstream: upstream.clone(),
        routes: vec![Route::new("gemini", upstream)],
        host_routes: Vec::new(),
        compress: true,
        prune: tokpress::proxy::PruneConfig::default(),
        cache: tokpress::proxy::CacheConfig::default(),
        max_body_bytes: 4 * 1024 * 1024,
        max_concurrent_requests: 256,
        stats,
        stats_store,
        chars_per_token: tokpress::tokens::DEFAULT_CHARS_PER_TOKEN,
        profiles: std::collections::BTreeMap::new(),
        logger: None,
    })
}

fn start_proxy_config(mut config: ProxyConfig) -> RunningProxy {
    let logs = Arc::new(Mutex::new(Vec::new()));
    let sink = logs.clone();
    config.logger = Some(Arc::new(move |line| {
        sink.lock().expect("log lock").push(line.to_string());
    }));
    let proxy = Proxy::bind(config).expect("bind proxy");
    let address = proxy.local_addr();
    let runner = proxy.clone();
    let runner = thread::spawn(move || runner.run().expect("proxy run"));
    RunningProxy {
        proxy,
        address,
        runner,
        logs,
    }
}

impl RunningProxy {
    fn finish(self) -> Vec<String> {
        self.proxy.shutdown();
        self.runner.join().expect("proxy thread");
        self.logs.lock().expect("log lock").clone()
    }
}

struct CliProxy {
    child: Child,
    address: SocketAddr,
    lines: mpsc::Receiver<String>,
    reader: Option<JoinHandle<()>>,
}

impl CliProxy {
    fn start(upstream: SocketAddr) -> Self {
        Self::start_with(upstream, &[], &[])
    }

    fn start_with(upstream: SocketAddr, extra_args: &[&str], envs: &[(&str, &str)]) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tokpress"));
        command.args([
            "serve",
            "--listen",
            "127.0.0.1:0",
            "--upstream",
            &format!("http://{upstream}"),
            "--stats",
        ]);
        command.args(extra_args);
        command.env("TOKPRESS_RECORD_STATS", "0");
        for (name, value) in envs {
            command.env(name, value);
        }
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn tokpress serve");
        let stderr = child.stderr.take().expect("piped serve stderr");
        let (sender, lines) = mpsc::channel();
        let reader = thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if sender.send(line.clone()).is_err() {
                            break;
                        }
                    }
                }
            }
        });

        let first = lines
            .recv_timeout(Duration::from_secs(5))
            .expect("serve startup line");
        let marker = "listening on http://";
        let start = first.find(marker).expect("listen address in startup") + marker.len();
        let address = first[start..]
            .trim()
            .parse()
            .expect("numeric proxy listen address");
        for _ in 0..2 {
            lines
                .recv_timeout(Duration::from_secs(5))
                .expect("remaining serve startup lines");
        }
        Self {
            child,
            address,
            lines,
            reader: Some(reader),
        }
    }

    fn line(&self) -> String {
        self.lines
            .recv_timeout(Duration::from_secs(5))
            .expect("proxy measurement line")
    }
}

impl Drop for CliProxy {
    fn drop(&mut self) {
        let _ = self.child.kill();
        self.child.wait().expect("reap tokpress serve");
        self.reader
            .take()
            .expect("serve stderr reader handle")
            .join()
            .expect("serve stderr reader");
    }
}

fn chat_request(tool_content: &str, stream: bool) -> String {
    json!({
        "model": "gpt-4o-mini",
        "messages": [
            {"role": "system", "content": "You are a terse assistant."},
            {"role": "user", "content": "run the tests"},
            {"role": "tool", "tool_call_id": "call_1", "content": tool_content}
        ],
        "stream": stream
    })
    .to_string()
}

fn anthropic_request(tool_content: &str, stream: bool) -> String {
    json!({
        "model": "claude-test",
        "max_tokens": 128,
        "system": [{
            "type": "text",
            "text": "You are a terse assistant.",
            "cache_control": {"type": "ephemeral"}
        }],
        "messages": [
            {"role": "user", "content": [{"type": "text", "text": "run the tests"}]},
            {"role": "assistant", "content": [{
                "type": "tool_use",
                "id": "toolu_1",
                "name": "shell",
                "input": {"command": "cargo test"}
            }]},
            {"role": "user", "content": [{
                "type": "tool_result",
                "tool_use_id": "toolu_1",
                "is_error": true,
                "content": tool_content
            }]}
        ],
        "stream": stream
    })
    .to_string()
}

#[test]
fn compresses_tool_results_and_forwards_headers_and_body() {
    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        assert_eq!(request.method, "POST");
        assert_eq!(
            request.path,
            "/v1/chat/completions?trace=1&api_key=sk-test-tokpress-not-real"
        );
        assert_eq!(
            request.header("authorization"),
            Some("Bearer sk-test-tokpress-not-real")
        );
        assert_eq!(request.header("x-request-id"), Some("req-1"));

        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let content = body["messages"][2]["content"]
            .as_str()
            .expect("tool content is a string");
        assert!(
            content.len() < CARGO.len(),
            "tool output must be compressed"
        );
        assert!(!content.contains("Compiling proc-macro2"));
        assert!(content.contains("error[E0425]"));
        assert!(content.contains("test result: FAILED"));
        assert!(content.contains("src/lib.rs:5:9"));
        assert!(content.contains("attempt to divide by zero"));
        assert_eq!(body["messages"][0]["content"], "You are a terse assistant.");
        assert_eq!(body["messages"][1]["content"], "run the tests");
        assert_eq!(body["messages"][2]["tool_call_id"], "call_1");
        assert_eq!(body["stream"], false);

        let response = br#"{"id":"chatcmpl-test","choices":[{"message":{"role":"assistant","content":"ok"}}]}"#;
        respond(
            &mut stream,
            200,
            "OK",
            &[
                ("Content-Type", "application/json"),
                ("x-request-id", "req-1"),
            ],
            response,
        );
    });

    let proxy = start_proxy(format!("http://{mock_address}"), true, true);
    let body = chat_request(CARGO, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions?trace=1&api_key=sk-test-tokpress-not-real",
        &[
            ("Authorization", "Bearer sk-test-tokpress-not-real"),
            ("Content-Type", "application/json"),
            ("X-Request-Id", "req-1"),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, headers, response_body) = parse_response(&raw);

    assert_eq!(status, 200);
    assert_eq!(header_value(&headers, "x-request-id"), Some("req-1"));
    assert_eq!(
        response_body,
        br#"{"id":"chatcmpl-test","choices":[{"message":{"role":"assistant","content":"ok"}}]}"#
    );

    mock.join().expect("mock thread");
    let logs = proxy.finish();
    let joined = logs.join("\n");
    assert!(joined.contains("tool output"), "{joined}");
    assert!(joined.contains("tokens"), "{joined}");
    assert!(joined.contains("bytes"), "{joined}");
    assert!(
        !joined.contains(FAKE_KEY),
        "credentials must never be logged"
    );
    assert!(
        !joined.contains("Bearer"),
        "auth headers must never be logged"
    );
}

#[test]
fn proxy_records_secret_free_stats_to_the_store() {
    let dir = std::env::temp_dir().join(format!("tokpress-proxy-stats-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let content = body["messages"][2]["content"]
            .as_str()
            .expect("tool content is a string");
        assert!(
            content.len() < CARGO.len(),
            "tool output must be compressed"
        );
        assert!(content.contains("error[E0425]"));
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"chatcmpl-stats","choices":[]}"#,
        );
    });

    let proxy = start_proxy_with_store(
        format!("http://{mock_address}"),
        true,
        true,
        StatsStore::new(&path),
    );
    let body = chat_request(CARGO, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[
            ("Authorization", "Bearer sk-test-tokpress-not-real"),
            ("Content-Type", "application/json"),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish();
    assert!(!logs.join("\n").contains(FAKE_KEY));

    let outcome = wait_for_stats(&path, 1);
    let summary = outcome.summary;
    assert_eq!(summary.proxy.requests, 1);
    assert_eq!(summary.trim.requests, 0);
    assert_eq!(summary.by_kind.len(), 1);
    assert_eq!(summary.by_kind[0].kind, "/v1/chat/completions");
    assert!(summary.totals.before_tokens > summary.totals.after_tokens);
    assert!(summary.totals.saved_bytes() > 0);
    assert_eq!(summary.totals.tool_outputs, 1);
    assert_eq!(summary.totals.pruned_results, 0);
    assert_eq!(summary.totals.deduped_reads, 0);
    assert_eq!(summary.skipped, 0);

    let stored = std::fs::read_to_string(&path).expect("stored stats line");
    assert!(
        !stored.contains(FAKE_KEY),
        "credentials must never be stored"
    );
    assert!(!stored.contains("Authorization"));
    assert!(
        !stored.contains("error[E0425]"),
        "bodies must never be stored"
    );
    assert!(!stored.contains("You are a terse assistant"));
    assert!(stored.contains("\"source\":\"proxy\""));
    assert!(stored.contains("\"kind\":\"/v1/chat/completions\""));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gradle_tool_output_is_compressed_and_keeps_failures_secret_free() {
    let dir = std::env::temp_dir().join(format!("tokpress-proxy-gradle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let content = body["messages"][2]["content"]
            .as_str()
            .expect("tool content is a string");
        assert!(
            content.len() < GRADLE_FAILURE.len(),
            "Gradle output must be compressed"
        );
        assert!(!content.contains("Reusing configuration cache."));
        assert!(content.contains("BUILD FAILED in 3s"));
        assert!(content.contains("Execution failed for task ':app:compileKotlin'."));
        assert!(content.contains(
            "e: file:///home/dev/app/src/main/kotlin/com/example/App.kt:12:5 Unresolved reference: missing"
        ));
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"chatcmpl-gradle","choices":[]}"#,
        );
    });

    let proxy = start_proxy_with_store(
        format!("http://{mock_address}"),
        true,
        true,
        StatsStore::new(&path),
    );
    let body = chat_request(GRADLE_FAILURE, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[
            ("Authorization", "Bearer sk-test-tokpress-not-real"),
            ("Content-Type", "application/json"),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish();
    let joined = logs.join("\n");
    assert!(joined.contains("tool output"), "{joined}");
    assert!(!joined.contains(FAKE_KEY), "{joined}");
    assert!(!joined.contains("Unresolved reference"), "{joined}");

    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.summary.totals.requests, 1);
    assert_eq!(outcome.summary.totals.tool_outputs, 1);
    assert!(outcome.summary.totals.before_tokens > outcome.summary.totals.after_tokens);
    assert!(outcome.summary.totals.saved_bytes() > 0);

    let stored = std::fs::read_to_string(&path).expect("stored stats line");
    assert!(!stored.contains(FAKE_KEY));
    assert!(!stored.contains("Unresolved reference"));
    assert!(!stored.contains("compileKotlin"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn frontend_tool_output_is_compressed_and_keeps_errors_secret_free() {
    let dir = std::env::temp_dir().join(format!("tokpress-proxy-frontend-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let content = body["messages"][2]["content"]
            .as_str()
            .expect("tool content is a string");
        assert!(
            content.len() < VITE_FAILURE.len(),
            "Vite output must be compressed"
        );
        assert!(!content.contains("38 modules transformed"));
        assert!(content.contains("[vite:build-import-analysis] Failed to parse source"));
        assert!(content.contains("file: /home/dev/app/src/components/Chart.tsx:12:9"));
        assert!(content.contains("error during build:"));
        assert!(content.contains(
            "Error: Failed to parse source for import analysis because the content contains invalid JS syntax."
        ));
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"chatcmpl-frontend","choices":[]}"#,
        );
    });

    let proxy = start_proxy_with_store(
        format!("http://{mock_address}"),
        true,
        true,
        StatsStore::new(&path),
    );
    let body = chat_request(VITE_FAILURE, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[
            ("Authorization", "Bearer sk-test-tokpress-not-real"),
            ("Content-Type", "application/json"),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish();
    let joined = logs.join("\n");
    assert!(joined.contains("tool output"), "{joined}");
    assert!(!joined.contains(FAKE_KEY), "{joined}");
    assert!(!joined.contains("Failed to parse source"), "{joined}");

    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.summary.totals.requests, 1);
    assert_eq!(outcome.summary.totals.tool_outputs, 1);
    assert!(outcome.summary.totals.before_tokens > outcome.summary.totals.after_tokens);
    assert!(outcome.summary.totals.saved_bytes() > 0);

    let stored = std::fs::read_to_string(&path).expect("stored stats line");
    assert!(!stored.contains(FAKE_KEY));
    assert!(!stored.contains("Failed to parse source"));
    assert!(!stored.contains("Chart.tsx"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn anthropic_frontend_tool_result_is_compressed_and_keeps_the_failing_page() {
    let dir = std::env::temp_dir().join(format!(
        "tokpress-proxy-frontend-anthropic-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        assert_eq!(request.path, "/v1/messages");
        assert_eq!(request.header("x-api-key"), Some(ANTHROPIC_FAKE_KEY));
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let content = body["messages"][2]["content"][0]["content"]
            .as_str()
            .expect("tool result content is a string");
        assert!(
            content.len() < ASTRO_FAILURE.len(),
            "Astro output must shrink"
        );
        assert!(!content.contains("generating static routes"));
        assert!(content.contains("✘ Failed to generate page /blog/hello"));
        assert!(content.contains("file: /home/dev/app/src/pages/blog/[slug].astro:8:12"));
        assert!(content.contains("Error: Cannot read properties of undefined (reading 'data')"));
        assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"msg_frontend","type":"message","role":"assistant","content":[]}"#,
        );
    });

    let proxy = start_proxy_with_store(
        format!("http://{mock_address}"),
        true,
        true,
        StatsStore::new(&path),
    );
    let body = anthropic_request(ASTRO_FAILURE, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/messages",
        &[
            ("Content-Type", "application/json"),
            ("X-Api-Key", ANTHROPIC_FAKE_KEY),
            ("Anthropic-Version", "2023-06-01"),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish().join("\n");
    assert!(logs.contains("tool output"), "{logs}");
    assert!(!logs.contains(ANTHROPIC_FAKE_KEY), "{logs}");
    assert!(!logs.contains("Failed to generate page"), "{logs}");

    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.summary.totals.tool_outputs, 1);
    assert!(outcome.summary.totals.before_tokens > outcome.summary.totals.after_tokens);
    assert!(outcome.summary.totals.saved_bytes() > 0);
    let stored = std::fs::read_to_string(&path).expect("stored stats line");
    assert!(!stored.contains(ANTHROPIC_FAKE_KEY));
    assert!(!stored.contains("getEntry"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ruby_tool_output_is_compressed_and_keeps_failures_secret_free() {
    let dir = std::env::temp_dir().join(format!("tokpress-proxy-ruby-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let content = body["messages"][2]["content"]
            .as_str()
            .expect("tool content is a string");
        assert!(
            content.len() < RSPEC_FAILURE.len(),
            "RSpec output must shrink"
        );
        assert!(!content.contains("....F"));
        assert!(!content.contains("Finished in 0.42 seconds"));
        assert!(content.contains("1) User#validate rejects a blank email"));
        assert!(content.contains("Failure/Error: expect(user).not_to be_valid"));
        assert!(content
            .contains("# ./spec/models/user_spec.rb:42:in `block (3 levels) in <top (required)>'"));
        assert!(content.contains("48 examples, 2 failures"));
        assert!(content.contains("rspec ./spec/requests/sessions_spec.rb:81"));
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"chatcmpl-ruby","choices":[]}"#,
        );
    });

    let proxy = start_proxy_with_store(
        format!("http://{mock_address}"),
        true,
        true,
        StatsStore::new(&path),
    );
    let body = chat_request(RSPEC_FAILURE, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[
            ("Authorization", "Bearer sk-test-tokpress-not-real"),
            ("Content-Type", "application/json"),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish().join("\n");
    assert!(logs.contains("tool output"), "{logs}");
    assert!(!logs.contains(FAKE_KEY), "{logs}");
    assert!(!logs.contains("User#validate"), "{logs}");

    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.summary.totals.requests, 1);
    assert_eq!(outcome.summary.totals.tool_outputs, 1);
    assert!(outcome.summary.totals.before_tokens > outcome.summary.totals.after_tokens);
    assert!(outcome.summary.totals.saved_bytes() > 0);

    let stored = std::fs::read_to_string(&path).expect("stored stats line");
    assert!(!stored.contains(FAKE_KEY));
    assert!(!stored.contains("user_spec.rb"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn anthropic_ruby_tool_result_is_compressed_and_keeps_offenses_secret_free() {
    let dir = std::env::temp_dir().join(format!(
        "tokpress-proxy-ruby-anthropic-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        assert_eq!(request.path, "/v1/messages");
        assert_eq!(request.header("x-api-key"), Some(ANTHROPIC_FAKE_KEY));
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let content = body["messages"][2]["content"][0]["content"]
            .as_str()
            .expect("tool result content is a string");
        assert!(
            content.len() < RUBOCOP_OFFENSES.len(),
            "RuboCop output must shrink"
        );
        assert!(!content.contains("Inspecting 42 files"));
        assert!(content.contains("Offenses:"));
        assert!(content.contains("app/models/user.rb:12:5: C: [Correctable] Style/RedundantReturn"));
        assert!(content.contains("  ^^^^^^^^^^^"));
        assert!(content.contains("42 files inspected, 2 offenses detected"));
        assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"msg_ruby","type":"message","role":"assistant","content":[]}"#,
        );
    });

    let proxy = start_proxy_with_store(
        format!("http://{mock_address}"),
        true,
        true,
        StatsStore::new(&path),
    );
    let body = anthropic_request(RUBOCOP_OFFENSES, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/messages",
        &[
            ("Content-Type", "application/json"),
            ("X-Api-Key", ANTHROPIC_FAKE_KEY),
            ("Anthropic-Version", "2023-06-01"),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish().join("\n");
    assert!(logs.contains("tool output"), "{logs}");
    assert!(!logs.contains(ANTHROPIC_FAKE_KEY), "{logs}");
    assert!(!logs.contains("Style/RedundantReturn"), "{logs}");

    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.summary.totals.tool_outputs, 1);
    assert!(outcome.summary.totals.before_tokens > outcome.summary.totals.after_tokens);
    assert!(outcome.summary.totals.saved_bytes() > 0);
    let stored = std::fs::read_to_string(&path).expect("stored stats line");
    assert!(!stored.contains(ANTHROPIC_FAKE_KEY));
    assert!(!stored.contains("user_spec.rb"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn swift_tool_output_is_compressed_and_keeps_errors_secret_free() {
    let dir = std::env::temp_dir().join(format!("tokpress-proxy-swift-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let content = body["messages"][2]["content"]
            .as_str()
            .expect("tool content is a string");
        assert!(
            content.len() < SWIFT_FAILURE.len(),
            "Swift build must shrink"
        );
        assert!(!content.contains("[2/9] Compiling App API.swift"));
        assert!(!content.contains("Fetching https://github.com/apple/swift-log.git"));
        assert!(
            content.contains("Sources/App/API.swift:14:9: error: cannot find 'client' in scope")
        );
        assert!(content.contains(" 12 |     let id = request.id"));
        assert!(content.contains("    |         ^~~~~~ cannot find 'client' in scope"));
        assert!(content.contains("Sources/App/API.swift:14:21: note: did you mean 'self.client'?"));
        assert!(content.contains("error: swift build failed"));
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"chatcmpl-swift","choices":[]}"#,
        );
    });

    let proxy = start_proxy_with_store(
        format!("http://{mock_address}"),
        true,
        true,
        StatsStore::new(&path),
    );
    let body = chat_request(SWIFT_FAILURE, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[
            ("Authorization", "Bearer sk-test-tokpress-not-real"),
            ("Content-Type", "application/json"),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish().join("\n");
    assert!(logs.contains("tool output"), "{logs}");
    assert!(!logs.contains(FAKE_KEY), "{logs}");
    assert!(!logs.contains("cannot find 'client'"), "{logs}");

    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.summary.totals.requests, 1);
    assert_eq!(outcome.summary.totals.tool_outputs, 1);
    assert!(outcome.summary.totals.before_tokens > outcome.summary.totals.after_tokens);
    assert!(outcome.summary.totals.saved_bytes() > 0);

    let stored = std::fs::read_to_string(&path).expect("stored stats line");
    assert!(!stored.contains(FAKE_KEY));
    assert!(!stored.contains("API.swift"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn anthropic_swift_tool_result_is_compressed_and_keeps_failures_secret_free() {
    let dir = std::env::temp_dir().join(format!(
        "tokpress-proxy-swift-anthropic-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        assert_eq!(request.path, "/v1/messages");
        assert_eq!(request.header("x-api-key"), Some(ANTHROPIC_FAKE_KEY));
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let content = body["messages"][2]["content"][0]["content"]
            .as_str()
            .expect("tool result content is a string");
        assert!(
            content.len() < XCODE_FAILURE.len(),
            "xcodebuild must shrink"
        );
        assert!(!content.contains("Check dependencies"));
        assert!(!content.contains("CompileAssetCatalog "));
        assert!(
            content.contains("=== BUILD TARGET App OF PROJECT App WITH CONFIGURATION Debug ===")
        );
        assert!(
            content.contains("Sources/App/API.swift:14:9: error: cannot find 'client' in scope")
        );
        assert!(content.contains("** BUILD FAILED **"));
        assert!(content.contains("The following build commands failed:"));
        assert!(content.contains("CompileSwift normal arm64 (in target 'App' from project 'App')"));
        assert!(content.contains("(1 failure)"));
        assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"msg_swift","type":"message","role":"assistant","content":[]}"#,
        );
    });

    let proxy = start_proxy_with_store(
        format!("http://{mock_address}"),
        true,
        true,
        StatsStore::new(&path),
    );
    let body = anthropic_request(XCODE_FAILURE, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/messages",
        &[
            ("Content-Type", "application/json"),
            ("X-Api-Key", ANTHROPIC_FAKE_KEY),
            ("Anthropic-Version", "2023-06-01"),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish().join("\n");
    assert!(logs.contains("tool output"), "{logs}");
    assert!(!logs.contains(ANTHROPIC_FAKE_KEY), "{logs}");
    assert!(!logs.contains("BUILD FAILED"), "{logs}");

    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.summary.totals.tool_outputs, 1);
    assert!(outcome.summary.totals.before_tokens > outcome.summary.totals.after_tokens);
    assert!(outcome.summary.totals.saved_bytes() > 0);
    let stored = std::fs::read_to_string(&path).expect("stored stats line");
    assert!(!stored.contains(ANTHROPIC_FAKE_KEY));
    assert!(!stored.contains("API.swift"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn native_build_tool_output_is_compressed_and_keeps_errors_secret_free() {
    let dir = std::env::temp_dir().join(format!("tokpress-proxy-native-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let content = body["messages"][2]["content"]
            .as_str()
            .expect("tool content is a string");
        assert!(
            content.len() < CMAKE_FAILURE.len(),
            "CMake output must be compressed"
        );
        assert!(!content.contains("-- The C compiler identification is GNU"));
        assert!(!content.contains("[ 20%] Building C object"));
        assert!(content.contains("error: 'config' undeclared (first use in this function)"));
        assert!(content.contains("/home/dev/app/src/main.c:12:9:"));
        assert!(content.contains("undefined reference to `config_load'"));
        assert!(content.contains("collect2: error: ld returned 1 exit status"));
        assert!(content.contains("make: *** [Makefile:91: all] Error 2"));
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"chatcmpl-native","choices":[]}"#,
        );
    });

    let proxy = start_proxy_with_store(
        format!("http://{mock_address}"),
        true,
        true,
        StatsStore::new(&path),
    );
    let body = chat_request(CMAKE_FAILURE, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[
            ("Authorization", "Bearer sk-test-tokpress-not-real"),
            ("Content-Type", "application/json"),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish();
    let joined = logs.join("\n");
    assert!(joined.contains("tool output"), "{joined}");
    assert!(!joined.contains(FAKE_KEY), "{joined}");
    assert!(!joined.contains("config_load"), "{joined}");

    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.summary.totals.requests, 1);
    assert_eq!(outcome.summary.totals.tool_outputs, 1);
    assert!(outcome.summary.totals.before_tokens > outcome.summary.totals.after_tokens);
    assert!(outcome.summary.totals.saved_bytes() > 0);

    let stored = std::fs::read_to_string(&path).expect("stored stats line");
    assert!(!stored.contains(FAKE_KEY));
    assert!(!stored.contains("config_load"));
    assert!(!stored.contains("main.c"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn terraform_tool_output_is_compressed_and_keeps_errors_secret_free() {
    let dir = std::env::temp_dir().join(format!("tokpress-proxy-terraform-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let content = body["messages"][2]["content"]
            .as_str()
            .expect("tool content is a string");
        assert!(
            content.len() < TERRAFORM_FAILURE.len(),
            "Terraform output must be compressed"
        );
        assert!(!content.contains("aws_instance.web: Refreshing state..."));
        assert!(content.contains("│ Error: Invalid value for variable"));
        assert!(content.contains("│   on variables.tf line 7, in variable \"instance_type\":"));
        assert!(content.contains("Error: Failed to query available provider packages"));
        assert!(content.contains("Plan: 1 to add, 0 to change, 1 to destroy."));
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"chatcmpl-terraform","choices":[]}"#,
        );
    });

    let proxy = start_proxy_with_store(
        format!("http://{mock_address}"),
        true,
        true,
        StatsStore::new(&path),
    );
    let body = chat_request(TERRAFORM_FAILURE, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[
            ("Authorization", "Bearer sk-test-tokpress-not-real"),
            ("Content-Type", "application/json"),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish();
    let joined = logs.join("\n");
    assert!(joined.contains("tool output"), "{joined}");
    assert!(!joined.contains(FAKE_KEY), "{joined}");
    assert!(!joined.contains("Invalid value for variable"), "{joined}");

    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.summary.totals.requests, 1);
    assert_eq!(outcome.summary.totals.tool_outputs, 1);
    assert!(outcome.summary.totals.before_tokens > outcome.summary.totals.after_tokens);
    assert!(outcome.summary.totals.saved_bytes() > 0);

    let stored = std::fs::read_to_string(&path).expect("stored stats line");
    assert!(!stored.contains(FAKE_KEY));
    assert!(!stored.contains("Invalid value for variable"));
    assert!(!stored.contains("main.tf"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn kubectl_tool_output_is_compressed_and_keeps_warnings_secret_free() {
    let dir = std::env::temp_dir().join(format!("tokpress-proxy-kubectl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let content = body["messages"][2]["content"]
            .as_str()
            .expect("tool content is a string");
        assert!(
            content.len() < KUBECTL_DESCRIBE.len(),
            "kubectl output must be compressed"
        );
        assert!(!content.contains("Successfully assigned default/web"));
        assert!(content.contains("kubernetes progress line(s) omitted"));
        assert!(content.contains("Warning  BackOff"));
        assert!(content.contains("Warning  FailedMount"));
        assert!(content.contains("prober.go:121"));
        assert!(content.contains("Ready          False"));
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"chatcmpl-kubectl","choices":[]}"#,
        );
    });

    let proxy = start_proxy_with_store(
        format!("http://{mock_address}"),
        true,
        true,
        StatsStore::new(&path),
    );
    let body = chat_request(KUBECTL_DESCRIBE, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[
            ("Authorization", "Bearer sk-test-tokpress-not-real"),
            ("Content-Type", "application/json"),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish();
    let joined = logs.join("\n");
    assert!(joined.contains("tool output"), "{joined}");
    assert!(!joined.contains(FAKE_KEY), "{joined}");
    assert!(!joined.contains("Liveness probe failed"), "{joined}");

    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.summary.totals.requests, 1);
    assert_eq!(outcome.summary.totals.tool_outputs, 1);
    assert!(outcome.summary.totals.before_tokens > outcome.summary.totals.after_tokens);
    assert!(outcome.summary.totals.saved_bytes() > 0);

    let stored = std::fs::read_to_string(&path).expect("stored stats line");
    assert!(!stored.contains(FAKE_KEY));
    assert!(!stored.contains("Liveness probe failed"));
    assert!(!stored.contains("web-7d9f8c6b4-x2kqp"));
    let _ = std::fs::remove_dir_all(&dir);
}

fn wait_for_stats(path: &std::path::Path, requests: usize) -> tokpress::stats::ReadOutcome {
    for _ in 0..200 {
        let outcome = StatsStore::new(path).read().expect("read stats store");
        if outcome.summary.totals.requests >= requests {
            return outcome;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("stats store did not receive {requests} request(s)");
}

#[test]
fn non_streaming_provider_usage_is_recorded_without_changing_the_response() {
    const RESPONSE: &[u8] = br#"{"id":"chatcmpl-usage","choices":[],"usage":{"prompt_tokens":123,"completion_tokens":45,"total_tokens":168,"prompt_tokens_details":{"cached_tokens":100}}}"#;
    let dir = std::env::temp_dir().join(format!("tokpress-proxy-usage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|_request, mut stream| {
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            RESPONSE,
        );
    });
    let proxy = start_proxy_with_store(
        format!("http://{mock_address}"),
        true,
        true,
        StatsStore::new(&path),
    );
    let body = chat_request("small tool output", false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[("Content-Type", "application/json")],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, response_body) = parse_response(&raw);
    assert_eq!(status, 200);
    assert_eq!(
        response_body, RESPONSE,
        "usage inspection must not rewrite the response"
    );
    mock.join().expect("mock thread");

    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.summary.totals.usage_requests, 1);
    assert_eq!(outcome.summary.totals.usage_input_tokens, 123);
    assert_eq!(outcome.summary.totals.usage_output_tokens, 45);
    assert_eq!(outcome.summary.totals.usage_cached_input_tokens, 100);
    assert_eq!(
        outcome.entries[0].usage,
        Some(tokpress::stats::TokenUsage::new(123, 45, 100))
    );
    let stored = std::fs::read_to_string(&path).expect("stored stats line");
    assert!(stored.contains("\"usage\""));
    assert!(stored.contains("\"input_tokens\":123"));
    assert!(!stored.contains("small tool output"));
    let logs = proxy.finish().join("\n");
    assert!(
        logs.contains("provider usage input 123 output 45 cached 100"),
        "{logs}"
    );
    assert!(!logs.contains("small tool output"), "{logs}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn proxy_records_provider_model_and_uses_the_matching_profile_divisor() {
    const RESPONSE: &[u8] = br#"{"id":"chatcmpl-profile","choices":[]}"#;
    let dir = std::env::temp_dir().join(format!("tokpress-proxy-profile-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");

    // 1) A path route names the provider; `openrouter/*` supplies divisor 8.
    let path = dir.join("openrouter.jsonl");
    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        assert_eq!(request.path, "/v1/chat/completions");
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            RESPONSE,
        );
    });
    let mut profiles = std::collections::BTreeMap::new();
    profiles.insert("openrouter/*".to_string(), 8);
    let proxy = start_proxy_config(ProxyConfig {
        listen: "127.0.0.1:0".to_string(),
        upstream: format!("http://{mock_address}"),
        routes: vec![Route::new("openrouter", format!("http://{mock_address}"))],
        host_routes: Vec::new(),
        compress: true,
        prune: tokpress::proxy::PruneConfig::default(),
        cache: tokpress::proxy::CacheConfig::default(),
        max_body_bytes: 4 * 1024 * 1024,
        max_concurrent_requests: 256,
        stats: true,
        stats_store: Some(StatsStore::new(&path)),
        chars_per_token: 4,
        profiles,
        logger: None,
    });
    let body = chat_request("small tool output", false);
    let authorization = format!("Bearer {FAKE_KEY}");
    let mut client = send_request(
        proxy.address,
        "POST",
        "/openrouter/v1/chat/completions",
        &[
            ("Content-Type", "application/json"),
            ("Authorization", authorization.as_str()),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, response_body) = parse_response(&raw);
    assert_eq!(status, 200);
    assert_eq!(response_body, RESPONSE);
    mock.join().expect("mock thread");

    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.entries[0].provider.as_deref(), Some("openrouter"));
    assert_eq!(outcome.entries[0].model.as_deref(), Some("gpt-4o-mini"));
    assert_eq!(outcome.entries[0].divisor, 8);
    assert_eq!(outcome.summary.by_profile.len(), 1);
    assert_eq!(
        outcome.summary.by_profile[0].profile,
        "openrouter/gpt-4o-mini"
    );
    let logs = proxy.finish().join("\n");
    assert!(!logs.contains(FAKE_KEY), "{logs}");
    assert!(!logs.contains("small tool output"), "{logs}");

    // 2) With no route prefix the endpoint shape names the provider, and an
    // exact `openai/model` profile beats the global divisor.
    let path = dir.join("openai.jsonl");
    let (mock_address, mock) = spawn_mock(|_request, mut stream| {
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            RESPONSE,
        );
    });
    let mut profiles = std::collections::BTreeMap::new();
    profiles.insert("openai/gpt-4o-mini".to_string(), 2);
    let proxy = start_proxy_config(ProxyConfig {
        listen: "127.0.0.1:0".to_string(),
        upstream: format!("http://{mock_address}"),
        routes: tokpress::proxy::default_routes(),
        host_routes: Vec::new(),
        compress: true,
        prune: tokpress::proxy::PruneConfig::default(),
        cache: tokpress::proxy::CacheConfig::default(),
        max_body_bytes: 4 * 1024 * 1024,
        max_concurrent_requests: 256,
        stats: false,
        stats_store: Some(StatsStore::new(&path)),
        chars_per_token: 4,
        profiles,
        logger: None,
    });
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[("Content-Type", "application/json")],
        body.as_bytes(),
    );
    let _ = read_all(&mut client);
    mock.join().expect("mock thread");

    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.entries[0].provider.as_deref(), Some("openai"));
    assert_eq!(outcome.entries[0].model.as_deref(), Some("gpt-4o-mini"));
    assert_eq!(outcome.entries[0].divisor, 2);
    let stored = std::fs::read_to_string(&path).expect("stored stats");
    assert!(stored.contains("\"provider\":\"openai\""), "{stored}");
    assert!(stored.contains("\"model\":\"gpt-4o-mini\""), "{stored}");
    assert!(!stored.contains(FAKE_KEY));
    assert!(!stored.contains("small tool output"));
    proxy.finish();

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn anthropic_stream_usage_is_summed_without_rewriting_events() {
    let dir = std::env::temp_dir().join(format!("tokpress-proxy-usage-sse-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|_request, mut stream| {
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
        )
        .expect("write SSE headers");
        write_chunk(&mut stream, ANTHROPIC_FIRST_EVENT);
        write_chunk(&mut stream, ANTHROPIC_REMAINING_EVENTS);
        stream.write_all(b"0\r\n\r\n").expect("finish chunked body");
        stream.flush().expect("flush SSE");
    });
    let proxy = start_proxy_with_store(
        format!("http://{mock_address}"),
        true,
        false,
        StatsStore::new(&path),
    );
    let body = anthropic_request(CARGO, true);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/messages",
        &[("Content-Type", "application/json")],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, response_body) = parse_response(&raw);
    assert_eq!(status, 200);
    let expected = [ANTHROPIC_FIRST_EVENT, ANTHROPIC_REMAINING_EVENTS].concat();
    assert_eq!(response_body, expected, "SSE events pass through verbatim");
    mock.join().expect("mock thread");

    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.summary.totals.usage_requests, 1);
    assert_eq!(outcome.summary.totals.usage_input_tokens, 10);
    // message_start reports 1 output token, message_delta the final 2.
    assert_eq!(outcome.summary.totals.usage_output_tokens, 2);
    assert_eq!(outcome.summary.totals.usage_cached_input_tokens, 0);
    proxy.finish();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn openai_stream_final_usage_chunk_is_recorded() {
    let dir = std::env::temp_dir().join(format!(
        "tokpress-proxy-usage-openai-sse-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");
    let first = b"data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n".to_vec();
    let usage =
        b"data: {\"choices\":[],\"usage\":{\"prompt_tokens\":77,\"completion_tokens\":8}}\n\n";
    let done = b"data: [DONE]\n\n";

    let first_for_mock = first.clone();
    let (mock_address, mock) = spawn_mock(move |_request, mut stream| {
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
        )
        .expect("write SSE headers");
        write_chunk(&mut stream, &first_for_mock);
        write_chunk(&mut stream, usage);
        write_chunk(&mut stream, done);
        stream.write_all(b"0\r\n\r\n").expect("finish chunked body");
        stream.flush().expect("flush SSE");
    });
    let proxy = start_proxy_with_store(
        format!("http://{mock_address}"),
        true,
        false,
        StatsStore::new(&path),
    );
    let body = chat_request("small tool output", true);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[("Content-Type", "application/json")],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, response_body) = parse_response(&raw);
    assert_eq!(status, 200);
    let expected = [first, usage.to_vec(), done.to_vec()].concat();
    assert_eq!(response_body, expected, "SSE bytes pass through verbatim");
    mock.join().expect("mock thread");

    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.summary.totals.usage_requests, 1);
    assert_eq!(outcome.summary.totals.usage_input_tokens, 77);
    assert_eq!(outcome.summary.totals.usage_output_tokens, 8);
    proxy.finish();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gemini_function_response_is_compressed_and_usage_is_recorded() {
    let dir = std::env::temp_dir().join(format!("tokpress-proxy-gemini-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/v1beta/models/gemini-test:generateContent");
        assert_eq!(request.header("x-goog-api-key"), Some(GEMINI_FAKE_KEY));
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let result = body["contents"][2]["parts"][0]["functionResponse"]["response"]["result"]
            .as_str()
            .expect("function response result is a string");
        assert!(result.len() < CARGO.len(), "tool output must be compressed");
        assert!(!result.contains("Compiling proc-macro2"));
        assert!(result.contains("error[E0425]"));
        assert!(result.contains("test result: FAILED"));
        assert!(result.contains("src/lib.rs:5:9"));
        assert!(result.contains("attempt to divide by zero"));
        assert_eq!(body["contents"][0]["parts"][0]["text"], "Run the tests.");
        assert_eq!(
            body["contents"][1]["parts"][0]["functionCall"]["args"]["command"],
            "cargo test"
        );
        assert_eq!(
            body["contents"][2]["parts"][0]["functionResponse"]["response"]["exitCode"],
            101
        );
        assert_eq!(body["systemInstruction"]["parts"][0]["text"], "Be terse.");
        assert_eq!(body["generationConfig"]["temperature"], 0);
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            GEMINI_RESPONSE,
        );
    });

    let proxy = start_gemini_proxy(
        format!("http://{mock_address}"),
        true,
        Some(StatsStore::new(&path)),
    );
    let body = gemini_request();
    let mut client = send_request(
        proxy.address,
        "POST",
        "/gemini/v1beta/models/gemini-test:generateContent",
        &[
            ("Content-Type", "application/json"),
            ("x-goog-api-key", GEMINI_FAKE_KEY),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, response_body) = parse_response(&raw);
    assert_eq!(status, 200);
    assert_eq!(
        response_body, GEMINI_RESPONSE,
        "Gemini responses must pass through byte for byte"
    );

    mock.join().expect("mock thread");
    let outcome = wait_for_stats(&path, 1);
    let summary = outcome.summary;
    assert_eq!(summary.proxy.requests, 1);
    assert_eq!(summary.totals.tool_outputs, 1);
    assert!(summary.totals.before_tokens > summary.totals.after_tokens);
    assert_eq!(summary.totals.usage_requests, 1);
    assert_eq!(summary.totals.usage_input_tokens, 123);
    assert_eq!(summary.totals.usage_output_tokens, 45);
    assert_eq!(summary.totals.usage_cached_input_tokens, 100);
    assert_eq!(
        outcome.entries[0].usage,
        Some(tokpress::stats::TokenUsage::new(123, 45, 100))
    );
    assert_eq!(outcome.entries[0].provider.as_deref(), Some("gemini"));
    assert_eq!(outcome.entries[0].model.as_deref(), Some("gemini-test"));

    let stored = std::fs::read_to_string(&path).expect("stored stats line");
    assert!(!stored.contains(GEMINI_FAKE_KEY));
    assert!(!stored.contains("Authorization"));
    assert!(!stored.contains("error[E0425]"));
    assert!(!stored.contains("Run the tests."));
    assert!(stored.contains("\"provider\":\"gemini\""));
    assert!(stored.contains("\"model\":\"gemini-test\""));

    let logs = proxy.finish().join("\n");
    assert!(!logs.contains(GEMINI_FAKE_KEY), "{logs}");
    assert!(!logs.contains("error[E0425]"), "{logs}");
    assert!(!logs.contains("Run the tests."), "{logs}");
    assert!(
        logs.contains("provider usage input 123 output 45 cached 100"),
        "{logs}"
    );
    assert!(logs.contains("tool output"), "{logs}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gemini_streaming_sse_is_forwarded_and_usage_is_recorded() {
    const FIRST: &[u8] =
        b"data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Done\"}]}}]}\n\n";
    const USAGE: &[u8] = b"data: {\"candidates\":[],\"usageMetadata\":{\"promptTokenCount\":40,\"candidatesTokenCount\":9,\"cachedContentTokenCount\":12}}\n\n";

    let dir =
        std::env::temp_dir().join(format!("tokpress-proxy-gemini-sse-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        assert_eq!(
            request.path,
            "/v1beta/models/gemini-test:streamGenerateContent?alt=sse"
        );
        assert_eq!(request.header("x-goog-api-key"), Some(GEMINI_FAKE_KEY));
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let result = body["contents"][2]["parts"][0]["functionResponse"]["response"]["result"]
            .as_str()
            .expect("function response result is a string");
        assert!(result.contains("error[E0425]"));
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
        )
        .expect("write SSE headers");
        write_chunk(&mut stream, FIRST);
        write_chunk(&mut stream, USAGE);
        stream.write_all(b"0\r\n\r\n").expect("finish chunked body");
        stream.flush().expect("flush SSE");
    });

    let proxy = start_gemini_proxy(
        format!("http://{mock_address}"),
        false,
        Some(StatsStore::new(&path)),
    );
    let body = gemini_request();
    let mut client = send_request(
        proxy.address,
        "POST",
        "/gemini/v1beta/models/gemini-test:streamGenerateContent?alt=sse",
        &[
            ("Content-Type", "application/json"),
            ("x-goog-api-key", GEMINI_FAKE_KEY),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, response_body) = parse_response(&raw);
    assert_eq!(status, 200);
    assert_eq!(
        response_body,
        [FIRST, USAGE].concat(),
        "Gemini SSE bytes must pass through verbatim"
    );

    mock.join().expect("mock thread");
    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.summary.totals.usage_requests, 1);
    assert_eq!(outcome.summary.totals.usage_input_tokens, 40);
    assert_eq!(outcome.summary.totals.usage_output_tokens, 9);
    assert_eq!(outcome.summary.totals.usage_cached_input_tokens, 12);
    assert_eq!(outcome.entries[0].provider.as_deref(), Some("gemini"));
    assert_eq!(outcome.entries[0].model.as_deref(), Some("gemini-test"));
    proxy.finish();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gemini_invalid_json_is_forwarded_byte_for_byte() {
    let invalid = b"{not valid gemini json";
    let (mock_address, mock) = spawn_mock(move |request, mut stream| {
        assert_eq!(request.body, invalid);
        respond(
            &mut stream,
            400,
            "Bad Request",
            &[("Content-Type", "application/json")],
            br#"{"error":{"message":"bad request"}}"#,
        );
    });

    let proxy = start_gemini_proxy(format!("http://{mock_address}"), false, None);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/gemini/v1beta/models/gemini-test:generateContent",
        &[("Content-Type", "application/json")],
        invalid,
    );
    let raw = read_all(&mut client);
    let (status, _, body) = parse_response(&raw);
    assert_eq!(status, 400);
    assert_eq!(body, br#"{"error":{"message":"bad request"}}"#);
    mock.join().expect("mock thread");
    proxy.finish();
}

fn gemini_request() -> String {
    json!({
        "contents": [
            {"role": "user", "parts": [{"text": "Run the tests."}]},
            {"role": "model", "parts": [{
                "functionCall": {"name": "shell", "args": {"command": "cargo test"}}
            }]},
            {"role": "user", "parts": [{
                "functionResponse": {
                    "name": "shell",
                    "response": {"result": CARGO, "exitCode": 101}
                }
            }]}
        ],
        "systemInstruction": {"parts": [{"text": "Be terse."}]},
        "generationConfig": {"temperature": 0}
    })
    .to_string()
}

#[test]
fn gemini_layer2_prune_and_dedup_reach_the_upstream_without_leaking_secrets() {
    let dir = std::env::temp_dir().join(format!(
        "tokpress-proxy-gemini-layer2-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/v1beta/models/gemini-test:generateContent");
        assert_eq!(request.header("x-goog-api-key"), Some(GEMINI_FAKE_KEY));
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");

        // The repeated short read became a reference to the first read.
        let second_read = body["contents"][4]["parts"][0]["functionResponse"]["response"]
            .as_str()
            .expect("dedup stub");
        assert!(
            second_read.contains("already read above at message 2"),
            "{second_read}"
        );
        let first_read = body["contents"][1]["parts"][0]["functionResponse"]["response"]
            .as_str()
            .expect("first read");
        assert!(first_read.contains("const DATA"), "{first_read}");
        assert!(!first_read.contains("already read above"), "{first_read}");

        // The old failing tool output was pruned, but every diagnostic and the
        // surrounding struct fields survived.
        let old = body["contents"][5]["parts"][0]["functionResponse"]["response"]["result"]
            .as_str()
            .expect("pruned result");
        assert!(old.contains("output pruned"), "{old}");
        assert!(old.contains("error[E0425]"), "{old}");
        assert!(
            old.contains("test tests::test_div_zero ... FAILED"),
            "{old}"
        );
        assert!(old.contains("test result: FAILED"), "{old}");
        assert!(old.contains("src/lib.rs:5:9"), "{old}");
        assert!(old.contains("attempt to divide by zero"), "{old}");
        assert!(!old.contains("Compiling proc-macro2"));
        assert_eq!(
            body["contents"][5]["parts"][0]["functionResponse"]["response"]["exitCode"],
            101
        );
        assert_eq!(
            body["contents"][5]["parts"][0]["functionResponse"]["name"],
            "shell"
        );

        // The newest result is never pruned, only compressed by layer 1.
        let recent = body["contents"][6]["parts"][0]["functionResponse"]["response"]["result"]
            .as_str()
            .expect("recent result");
        assert!(!recent.contains("output pruned"));
        assert!(recent.contains("error[E0425]"));
        assert!(recent.len() < CARGO.len());
        assert_eq!(body["contents"][2]["parts"][0]["text"], "Read it again.");

        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            GEMINI_RESPONSE,
        );
    });

    let proxy = start_proxy_config(ProxyConfig {
        listen: "127.0.0.1:0".to_string(),
        upstream: format!("http://{mock_address}"),
        routes: vec![Route::new("gemini", format!("http://{mock_address}"))],
        host_routes: Vec::new(),
        compress: true,
        prune: tokpress::proxy::PruneConfig {
            enabled: true,
            dedup_reads: true,
            keep_recent_results: 1,
            min_prune_bytes: 256,
            min_dedup_bytes: 64,
            max_kept_lines: 32,
            chars_per_token: tokpress::tokens::DEFAULT_CHARS_PER_TOKEN,
        },
        cache: tokpress::proxy::CacheConfig::default(),
        max_body_bytes: 4 * 1024 * 1024,
        max_concurrent_requests: 256,
        stats: true,
        stats_store: Some(StatsStore::new(&path)),
        chars_per_token: tokpress::tokens::DEFAULT_CHARS_PER_TOKEN,
        profiles: std::collections::BTreeMap::new(),
        logger: None,
    });
    let body = gemini_layer2_request();
    let mut client = send_request(
        proxy.address,
        "POST",
        "/gemini/v1beta/models/gemini-test:generateContent",
        &[
            ("Content-Type", "application/json"),
            ("x-goog-api-key", GEMINI_FAKE_KEY),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, response_body) = parse_response(&raw);
    assert_eq!(status, 200);
    assert_eq!(response_body, GEMINI_RESPONSE);

    mock.join().expect("mock thread");
    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.summary.totals.pruned_results, 1);
    assert_eq!(outcome.summary.totals.deduped_reads, 1);
    assert!(outcome.summary.totals.before_tokens > outcome.summary.totals.after_tokens);
    assert_eq!(outcome.entries[0].provider.as_deref(), Some("gemini"));
    assert_eq!(outcome.entries[0].model.as_deref(), Some("gemini-test"));

    let stored = std::fs::read_to_string(&path).expect("stored stats line");
    assert!(!stored.contains(GEMINI_FAKE_KEY));
    assert!(!stored.contains("Authorization"));
    assert!(!stored.contains("error[E0425]"));
    assert!(!stored.contains("Read it again."));

    let logs = proxy.finish().join("\n");
    assert!(!logs.contains(GEMINI_FAKE_KEY), "{logs}");
    assert!(!logs.contains("error[E0425]"), "{logs}");
    assert!(
        logs.contains("1 pruned result(s), 1 deduped read(s)"),
        "{logs}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_serve_applies_gemini_layer2_flags_from_the_command_line() {
    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        assert_eq!(request.path, "/v1beta/models/gemini-test:generateContent");
        assert_eq!(request.header("x-goog-api-key"), Some(GEMINI_FAKE_KEY));
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let old = body["contents"][5]["parts"][0]["functionResponse"]["response"]["result"]
            .as_str()
            .expect("pruned result");
        assert!(old.contains("output pruned"), "{old}");
        assert!(old.contains("error[E0425]"), "{old}");
        assert!(old.contains("test result: FAILED"), "{old}");
        assert!(old.contains("src/lib.rs:5:9"), "{old}");
        let deduped = body["contents"][4]["parts"][0]["functionResponse"]["response"]
            .as_str()
            .expect("dedup stub");
        assert!(
            deduped.contains("already read above at message 2"),
            "{deduped}"
        );
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            GEMINI_RESPONSE,
        );
    });

    let dir =
        std::env::temp_dir().join(format!("tokpress-cli-gemini-layer2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create config dir");
    let config = dir.join("config.toml");
    std::fs::write(
        &config,
        format!("[serve.routes]\ngemini = \"http://{mock_address}\"\n"),
    )
    .expect("write config");
    let config_text = config.display().to_string();

    let proxy = CliProxy::start_with(
        mock_address,
        &[
            "--config",
            &config_text,
            "--prune",
            "--dedup-reads",
            "--keep-recent",
            "1",
            "--prune-min-bytes",
            "256",
            "--dedup-min-bytes",
            "64",
        ],
        &[],
    );
    let mut client = send_request(
        proxy.address,
        "POST",
        "/gemini/v1beta/models/gemini-test:generateContent",
        &[
            ("Content-Type", "application/json"),
            ("x-goog-api-key", GEMINI_FAKE_KEY),
        ],
        gemini_layer2_request().as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);
    mock.join().expect("mock thread");

    let stats = proxy.line();
    assert!(
        stats.contains("1 pruned result(s), 1 deduped read(s)"),
        "{stats}"
    );
    assert!(!stats.contains(GEMINI_FAKE_KEY), "{stats}");
    drop(proxy);
    let _ = std::fs::remove_dir_all(&dir);
}

const SHORT_READ: &str = "const DATA: &str = \"alpha\";\n";

fn gemini_layer2_request() -> String {
    let short_read = SHORT_READ.repeat(6);
    json!({
        "contents": [
            {"role": "model", "parts": [{
                "functionCall": {"name": "read_file", "args": {"file_path": "src/lib.rs"}}
            }]},
            {"role": "user", "parts": [{
                "functionResponse": {"name": "read_file", "response": short_read}
            }]},
            {"role": "model", "parts": [{"text": "Read it again."}]},
            {"role": "model", "parts": [{
                "functionCall": {"name": "read_file", "args": {"file_path": "./src/lib.rs"}}
            }]},
            {"role": "user", "parts": [{
                "functionResponse": {"name": "read_file", "response": short_read}
            }]},
            {"role": "user", "parts": [{
                "functionResponse": {
                    "name": "shell",
                    "response": {"result": CARGO, "exitCode": 101}
                }
            }]},
            {"role": "user", "parts": [{
                "functionResponse": {
                    "name": "shell",
                    "response": {"result": CARGO, "exitCode": 101}
                }
            }]}
        ]
    })
    .to_string()
}

#[test]
fn cli_serve_records_stats_store_when_asked() {
    let dir = std::env::temp_dir().join(format!("tokpress-cli-stats-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");
    let path_text = path.display().to_string();

    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        assert!(body["messages"][2]["content"]
            .as_str()
            .expect("tool content")
            .contains("error[E0425]"));
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"chatcmpl-cli-stats","choices":[]}"#,
        );
    });

    let proxy = CliProxy::start_with(
        mock_address,
        &["--record"],
        &[("TOKPRESS_STATS_PATH", path_text.as_str())],
    );
    let body = chat_request(CARGO, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[
            ("Authorization", "Bearer sk-test-tokpress-not-real"),
            ("Content-Type", "application/json"),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);
    mock.join().expect("mock thread");

    let outcome = wait_for_stats(&path, 1);
    let summary = outcome.summary;
    assert_eq!(summary.proxy.requests, 1);
    assert_eq!(summary.by_kind[0].kind, "/v1/chat/completions");
    assert!(summary.totals.before_tokens > summary.totals.after_tokens);
    assert_eq!(summary.totals.tool_outputs, 1);
    let stored = std::fs::read_to_string(&path).expect("stored stats line");
    assert!(!stored.contains(FAKE_KEY));
    assert!(!stored.contains("Authorization"));

    drop(proxy);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_serve_writes_worker_stats_to_unlocked_stderr() {
    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let content = body["messages"][2]["content"]
            .as_str()
            .expect("tool content is a string");
        assert!(content.contains("error[E0425]"));
        assert!(content.contains("test result: FAILED"));
        assert!(content.contains("src/lib.rs:5:9"));
        assert!(content.contains("attempt to divide by zero"));
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"chatcmpl-cli","choices":[]}"#,
        );
    });

    let proxy = CliProxy::start(mock_address);
    let body = chat_request(CARGO, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[
            ("Authorization", "Bearer sk-test-tokpress-not-real"),
            ("Content-Type", "application/json"),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);
    mock.join().expect("mock thread");

    let stats = proxy.line();
    assert!(
        stats.contains("POST /v1/chat/completions tool output"),
        "{stats}"
    );
    assert!(stats.contains("tokens"), "{stats}");
    assert!(stats.contains("bytes"), "{stats}");
    assert!(
        !stats.contains(FAKE_KEY),
        "credentials must never be logged"
    );
    assert!(
        !stats.contains("Bearer"),
        "auth headers must never be logged"
    );
}

#[test]
fn invalid_json_is_forwarded_byte_for_byte() {
    let invalid = b"{not valid json";
    let (mock_address, mock) = spawn_mock(move |request, mut stream| {
        assert_eq!(request.method, "POST");
        assert_eq!(request.body, invalid);
        respond(
            &mut stream,
            400,
            "Bad Request",
            &[("Content-Type", "application/json")],
            br#"{"error":{"message":"bad request"}}"#,
        );
    });

    let proxy = start_proxy(format!("http://{mock_address}"), true, true);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[("Content-Type", "application/json")],
        invalid,
    );
    let raw = read_all(&mut client);
    let (status, _, body) = parse_response(&raw);
    assert_eq!(status, 400);
    assert_eq!(body, br#"{"error":{"message":"bad request"}}"#);

    mock.join().expect("mock thread");
    proxy.finish();
}

#[test]
fn no_compress_forwards_tool_requests_byte_for_byte() {
    let body = serde_json::to_string_pretty(&json!({
        "model": "gpt-4o-mini",
        "messages": [{"role": "tool", "tool_call_id": "call_1", "content": CARGO}],
        "stream": false
    }))
    .expect("pretty request JSON");
    let expected = body.clone();
    let (mock_address, mock) = spawn_mock(move |request, mut stream| {
        assert_eq!(request.body, expected.as_bytes());
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"chatcmpl-unchanged","choices":[]}"#,
        );
    });

    let proxy = start_proxy(format!("http://{mock_address}"), false, true);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[("Content-Type", "application/json")],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish().join("\n");
    assert!(logs.contains("forwarded unchanged"), "{logs}");
    assert!(!logs.contains("tool output"), "{logs}");
}

#[test]
fn valid_json_without_tool_results_is_forwarded_byte_for_byte() {
    let body = serde_json::to_string_pretty(&json!({
        "model": "gpt-4o-mini",
        "messages": [
            {"role": "user", "content": CARGO},
            {"role": "assistant", "content": "The failure is in src/lib.rs."}
        ]
    }))
    .expect("pretty request JSON");
    let expected = body.clone();
    let (mock_address, mock) = spawn_mock(move |request, mut stream| {
        assert_eq!(request.body, expected.as_bytes());
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"chatcmpl-user","choices":[]}"#,
        );
    });

    let proxy = start_proxy(format!("http://{mock_address}"), true, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[("Content-Type", "application/json")],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish();
    assert!(
        logs.is_empty(),
        "stats-disabled requests must not emit measurements: {logs:?}"
    );
}

#[test]
fn models_and_authorization_pass_through() {
    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        assert_eq!(request.method, "GET");
        assert_eq!(request.path, "/v1/models?api_key=sk-test-tokpress-not-real");
        assert_eq!(
            request.header("authorization"),
            Some("Bearer sk-test-tokpress-not-real")
        );
        assert!(request.body.is_empty());
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"object":"list","data":[{"id":"gpt-test","object":"model"}]}"#,
        );
    });

    let proxy = start_proxy(format!("http://{mock_address}"), true, true);
    let mut client = send_request(
        proxy.address,
        "GET",
        "/v1/models?api_key=sk-test-tokpress-not-real",
        &[("Authorization", "Bearer sk-test-tokpress-not-real")],
        b"",
    );
    let raw = read_all(&mut client);
    let (status, _, body) = parse_response(&raw);
    assert_eq!(status, 200);
    assert_eq!(
        body,
        br#"{"object":"list","data":[{"id":"gpt-test","object":"model"}]}"#
    );

    mock.join().expect("mock thread");
    let logs = proxy.finish().join("\n");
    assert!(logs.contains("/v1/models forwarded unchanged"), "{logs}");
    assert!(!logs.contains(FAKE_KEY), "credentials must never be logged");
}

#[test]
fn keep_alive_clients_receive_a_complete_length_delimited_response() {
    let (mock_address, mock) = spawn_mock(|_request, mut stream| {
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"object":"list","data":[]}"#,
        );
    });

    let proxy = start_proxy(format!("http://{mock_address}"), true, true);
    let request_body = chat_request(CARGO, false);
    let mut client = send_request_with_connection(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[
            ("Content-Type", "application/json"),
            ("Accept-Encoding", "identity"),
        ],
        request_body.as_bytes(),
        "keep-alive",
    );
    let mut raw = Vec::new();
    read_until_contains(&mut client, &mut raw, br#"{"object":"list","data":[]}"#);
    let (status, headers, body) = parse_response(&raw);
    assert_eq!(status, 200);
    assert_eq!(header_value(&headers, "connection"), Some("keep-alive"));
    assert_eq!(body, br#"{"object":"list","data":[]}"#);
    drop(client);

    mock.join().expect("mock thread");
    proxy.finish();
}

#[test]
fn http_1_0_upstream_response_passes_through() {
    let (mock_address, mock) = spawn_mock(|_request, mut stream| {
        let body = br#"{"object":"list","data":[]}"#;
        write!(
            stream,
            "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .expect("write HTTP/1.0 response head");
        stream.write_all(body).expect("write HTTP/1.0 body");
        stream.flush().expect("flush HTTP/1.0 response");
    });

    let proxy = start_proxy(format!("http://{mock_address}"), true, true);
    let mut client = send_request(proxy.address, "GET", "/v1/models", &[], b"");
    let raw = read_all(&mut client);
    let (status, _, body) = parse_response(&raw);
    assert_eq!(status, 200);
    assert_eq!(body, br#"{"object":"list","data":[]}"#);

    mock.join().expect("mock thread");
    proxy.finish();
}

#[test]
fn request_body_limit_returns_413_without_calling_upstream() {
    let proxy = start_proxy_with_limit("http://127.0.0.1:1".to_string(), true, true, 32);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[("Content-Type", "application/json")],
        &[b'x'; 33],
    );
    let raw = read_all(&mut client);
    let (status, _, body) = parse_response(&raw);
    assert_eq!(status, 413);
    assert!(String::from_utf8_lossy(&body).contains("request body too large"));

    let logs = proxy.finish().join("\n");
    assert!(logs.contains("body larger than 32 bytes"), "{logs}");
    assert!(
        !logs.contains("xxxxxxxx"),
        "request bodies must not be logged"
    );
}

#[test]
fn error_statuses_pass_through_instead_of_becoming_502() {
    let (mock_address, mock) = spawn_mock(|_request, mut stream| {
        respond(
            &mut stream,
            429,
            "Too Many Requests",
            &[("Content-Type", "application/json"), ("Retry-After", "7")],
            br#"{"error":{"message":"rate limited","type":"rate_limit_error"}}"#,
        );
    });

    let proxy = start_proxy(format!("http://{mock_address}"), true, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[("Content-Type", "application/json")],
        br#"{"model":"m","messages":[]}"#,
    );
    let raw = read_all(&mut client);
    let (status, headers, body) = parse_response(&raw);
    assert_eq!(status, 429);
    assert_eq!(header_value(&headers, "retry-after"), Some("7"));
    assert_eq!(
        body,
        br#"{"error":{"message":"rate limited","type":"rate_limit_error"}}"#
    );

    mock.join().expect("mock thread");
    proxy.finish();
}

#[test]
fn responses_api_function_output_is_compressed() {
    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let output = body["input"][1]["output"]
            .as_str()
            .expect("function output");
        assert!(output.len() < CARGO.len());
        assert!(output.contains("src/lib.rs:5:9"));
        assert_eq!(body["input"][1]["call_id"], "call_1");
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"resp_1","output":[]}"#,
        );
    });

    let proxy = start_proxy(format!("http://{mock_address}"), true, false);
    let body = json!({
        "model": "gpt-5",
        "input": [
            {"type": "message", "role": "user", "content": "run the tests"},
            {"type": "function_call_output", "call_id": "call_1", "output": CARGO}
        ]
    })
    .to_string();
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/responses",
        &[("Content-Type", "application/json")],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish();
    assert!(
        logs.is_empty(),
        "stats-disabled compressed requests must not emit measurements: {logs:?}"
    );
}

#[test]
fn prunes_old_tool_results_and_keeps_diagnostics_in_forwarded_body() {
    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let old = body["messages"][1]["content"]
            .as_str()
            .expect("old tool content is a string");
        assert!(old.starts_with("[tokpress:"), "expected a stub: {old}");
        assert!(old.contains("output pruned"));
        assert!(old.contains("error[E0425]"));
        assert!(old.contains("test result: FAILED"));
        assert!(old.contains("src/lib.rs:5:9"));
        assert!(old.contains("attempt to divide by zero"));
        assert!(!old.contains("Compiling proc-macro2"));
        assert_eq!(body["messages"][1]["tool_call_id"], "old");
        let recent = body["messages"][2]["content"].as_str().unwrap();
        assert!(recent.contains("test result: FAILED"));
        assert!(recent.contains("attempt to divide by zero"));
        assert!(recent.len() > old.len());
        assert_eq!(body["messages"][0]["content"], "run the tests twice");
        assert_eq!(body["stream"], false);

        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"chatcmpl-test","choices":[]}"#,
        );
    });

    let prune = tokpress::proxy::PruneConfig {
        enabled: true,
        keep_recent_results: 1,
        min_prune_bytes: 256,
        ..tokpress::proxy::PruneConfig::default()
    };
    let proxy = start_proxy_with_prune(
        format!("http://{mock_address}"),
        true,
        true,
        4 * 1024 * 1024,
        prune,
    );
    let body = json!({
        "model": "gpt-4o-mini",
        "messages": [
            {"role": "user", "content": "run the tests twice"},
            {"role": "tool", "tool_call_id": "old", "content": CARGO},
            {"role": "tool", "tool_call_id": "new", "content": CARGO}
        ],
        "stream": false
    })
    .to_string();
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[("Content-Type", "application/json")],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish();
    assert!(
        logs.iter().any(|line| line.contains("1 pruned result(s)")),
        "stats line must report pruning: {logs:?}"
    );
}

#[test]
fn deduplicates_repeated_file_reads_in_forwarded_body() {
    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        assert_eq!(body["messages"][2]["content"], READ);
        assert_eq!(body["messages"][2]["tool_call_id"], "read_1");
        let second = body["messages"][5]["content"]
            .as_str()
            .expect("second read content is a string");
        assert!(
            second.contains("already read above at message 3"),
            "{second}"
        );
        assert!(second.contains("identical file content omitted"));
        assert_eq!(body["messages"][5]["tool_call_id"], "read_2");

        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"chatcmpl-test","choices":[]}"#,
        );
    });

    let prune = tokpress::proxy::PruneConfig {
        dedup_reads: true,
        min_dedup_bytes: 64,
        ..tokpress::proxy::PruneConfig::default()
    };
    let proxy = start_proxy_with_prune(
        format!("http://{mock_address}"),
        true,
        true,
        4 * 1024 * 1024,
        prune,
    );
    let read_call = |id: &str| {
        json!({
            "role": "assistant",
            "content": null,
            "tool_calls": [{
                "id": id,
                "type": "function",
                "function": {
                    "name": "read_file",
                    "arguments": "{\"file_path\":\"src/lib.rs\"}"
                }
            }]
        })
    };
    let body = json!({
        "model": "gpt-4o-mini",
        "messages": [
            {"role": "user", "content": "inspect the file"},
            read_call("read_1"),
            {"role": "tool", "tool_call_id": "read_1", "content": READ},
            {"role": "assistant", "content": "read it again"},
            read_call("read_2"),
            {"role": "tool", "tool_call_id": "read_2", "content": READ}
        ],
        "stream": false
    })
    .to_string();
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[("Content-Type", "application/json")],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish();
    assert!(
        logs.iter().any(|line| line.contains("1 deduped read(s)")),
        "stats line must report read deduplication: {logs:?}"
    );
}

#[test]
fn anthropic_pruning_and_dedup_preserve_cache_markers_and_errors() {
    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");

        let old = &body["messages"][2]["content"][0];
        let stub = old["content"].as_str().expect("pruned tool result");
        assert!(stub.starts_with("[tokpress:"));
        assert!(stub.contains("error[E0425]"));
        assert!(stub.contains("test result: FAILED"));
        assert_eq!(old["type"], "tool_result");
        assert_eq!(old["tool_use_id"], "toolu_1");
        assert_eq!(old["cache_control"]["type"], "ephemeral");

        let last = &body["messages"][4]["content"][0];
        let recent = last["content"].as_str().expect("recent tool result");
        assert!(recent.contains("test result: FAILED"));
        assert!(recent.contains("attempt to divide by zero"));
        assert_eq!(last["is_error"], true);

        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"msg_test","type":"message","content":[]}"#,
        );
    });

    let prune = tokpress::proxy::PruneConfig {
        enabled: true,
        keep_recent_results: 1,
        min_prune_bytes: 256,
        ..tokpress::proxy::PruneConfig::default()
    };
    // This test checks that pruning rewrites an old tool result while keeping
    // its `cache_control` marker and error text. A marker on that result is
    // also the layer-3 cache boundary, which by default protects the whole
    // marked prefix from rewriting, so disable that protection here (the same
    // opt-out as `--no-respect-cache-control`). Marker preservation is still
    // asserted on the pruned block below.
    let cache = tokpress::proxy::CacheConfig {
        respect_cache_control: false,
        ..tokpress::proxy::CacheConfig::default()
    };
    let proxy = start_proxy_with_prune_and_cache(
        format!("http://{mock_address}"),
        true,
        true,
        4 * 1024 * 1024,
        prune,
        cache,
    );
    let body = json!({
        "model": "claude-test",
        "max_tokens": 128,
        "system": [{
            "type": "text",
            "text": "You are a terse assistant.",
            "cache_control": {"type": "ephemeral"}
        }],
        "messages": [
            {"role": "user", "content": [{"type": "text", "text": "run the tests twice"}]},
            {"role": "assistant", "content": [{
                "type": "tool_use", "id": "toolu_1", "name": "shell",
                "input": {"command": "cargo test"}
            }]},
            {"role": "user", "content": [{
                "type": "tool_result", "tool_use_id": "toolu_1", "is_error": true,
                "content": CARGO,
                "cache_control": {"type": "ephemeral"}
            }]},
            {"role": "assistant", "content": [{
                "type": "tool_use", "id": "toolu_2", "name": "shell",
                "input": {"command": "cargo test"}
            }]},
            {"role": "user", "content": [{
                "type": "tool_result", "tool_use_id": "toolu_2", "is_error": true,
                "content": CARGO
            }]}
        ]
    })
    .to_string();
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/messages",
        &[("Content-Type", "application/json")],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);

    mock.join().expect("mock thread");
    let logs = proxy.finish();
    assert!(
        logs.iter().any(|line| line.contains("1 pruned result(s)")),
        "stats line must report Anthropic pruning: {logs:?}"
    );
}

#[test]
fn streams_sse_events_as_they_arrive() {
    let (sender, receiver) = mpsc::channel::<()>();
    let (mock_address, mock) = spawn_mock(move |request, mut stream| {
        assert_eq!(request.method, "POST");
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
        )
        .expect("write SSE headers");
        write_chunk(
            &mut stream,
            b"data: {\"choices\":[{\"delta\":{\"content\":\"hel\"}}]}\n\n",
        );

        // The test only signals after it has actually received the first event
        // through the proxy. If the proxy buffered the whole response, this
        // times out and the test fails.
        receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("proxy streamed the first SSE event without buffering");

        write_chunk(
            &mut stream,
            b"data: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\n",
        );
        write_chunk(&mut stream, b"data: [DONE]\n\n");
        stream.write_all(b"0\r\n\r\n").expect("finish chunked body");
        stream.flush().expect("flush SSE");
    });

    let proxy = start_proxy(format!("http://{mock_address}"), true, false);
    let body = chat_request("small output", true);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[("Content-Type", "application/json")],
        body.as_bytes(),
    );

    let mut received = Vec::new();
    read_until_contains(&mut client, &mut received, b"\"hel\"");
    sender.send(()).expect("tell mock to continue");
    received.extend_from_slice(&read_all(&mut client));

    let mut headers = Vec::new();
    let (status, parsed_headers, body) = parse_response(&received);
    headers.extend(parsed_headers);
    assert_eq!(status, 200);
    assert_eq!(
        header_value(&headers, "content-type"),
        Some("text/event-stream")
    );
    let text = String::from_utf8(body).expect("SSE text");
    assert!(text.contains("\"hel\""), "{text}");
    assert!(text.contains("\"lo\""), "{text}");
    assert!(text.contains("data: [DONE]"), "{text}");

    mock.join().expect("mock thread");
    proxy.finish();
}

#[test]
fn anthropic_tool_results_compress_and_preserve_headers_and_errors() {
    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/v1/messages?trace=1");
        assert_eq!(request.header("x-api-key"), Some(ANTHROPIC_FAKE_KEY));
        assert_eq!(request.header("anthropic-version"), Some("2023-06-01"));
        assert_eq!(request.header("anthropic-beta"), Some("tools-2024-05-16"));
        assert_eq!(request.header("x-request-id"), Some("req-anthropic-1"));

        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        let content = body["messages"][2]["content"][0]["content"]
            .as_str()
            .expect("tool result content is a string");
        assert!(content.len() < CARGO.len(), "tool result must shrink");
        assert!(!content.contains("Compiling proc-macro2"));
        assert!(content.contains("error[E0425]: cannot find value `missing` in this scope"));
        assert!(content.contains("test tests::test_div_zero ... FAILED"));
        assert!(content.contains("test result: FAILED. 5 passed; 1 failed"));
        assert!(content.contains("src/lib.rs:5:9"));
        assert!(content.contains("attempt to divide by zero"));
        assert_eq!(body["model"], "claude-test");
        assert_eq!(body["max_tokens"], 128);
        assert_eq!(body["system"][0]["text"], "You are a terse assistant.");
        assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(body["messages"][0]["content"][0]["text"], "run the tests");
        assert_eq!(body["messages"][1]["content"][0]["type"], "tool_use");
        assert_eq!(
            body["messages"][1]["content"][0]["input"]["command"],
            "cargo test"
        );
        assert_eq!(body["messages"][2]["content"][0]["tool_use_id"], "toolu_1");
        assert_eq!(body["messages"][2]["content"][0]["is_error"], true);
        assert_eq!(body["stream"], false);

        respond(
            &mut stream,
            200,
            "OK",
            &[
                ("Content-Type", "application/json"),
                ("request-id", "req-anthropic-1"),
            ],
            br#"{"id":"msg_1","type":"message","role":"assistant","content":[{"type":"text","text":"ok"}],"stop_reason":"end_turn"}"#,
        );
    });

    let proxy = start_proxy(format!("http://{mock_address}"), true, true);
    let body = anthropic_request(CARGO, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/messages?trace=1",
        &[
            ("Content-Type", "application/json"),
            ("X-Api-Key", ANTHROPIC_FAKE_KEY),
            ("Anthropic-Version", "2023-06-01"),
            ("Anthropic-Beta", "tools-2024-05-16"),
            ("X-Request-Id", "req-anthropic-1"),
        ],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, headers, response_body) = parse_response(&raw);
    assert_eq!(status, 200);
    assert_eq!(
        header_value(&headers, "request-id"),
        Some("req-anthropic-1")
    );
    assert_eq!(
        response_body,
        br#"{"id":"msg_1","type":"message","role":"assistant","content":[{"type":"text","text":"ok"}],"stop_reason":"end_turn"}"#
    );

    mock.join().expect("mock thread");
    let logs = proxy.finish().join("\n");
    assert!(logs.contains("POST /v1/messages tool output"), "{logs}");
    assert!(logs.contains("tokens"), "{logs}");
    assert!(logs.contains("bytes"), "{logs}");
    assert!(!logs.contains(ANTHROPIC_FAKE_KEY), "API keys never logged");
    assert!(
        !logs.contains("x-api-key"),
        "header names need not be logged"
    );
    assert!(!logs.contains("cargo test"), "request bodies never logged");
}

#[test]
fn anthropic_sse_events_stream_as_they_arrive_without_rewriting() {
    let (sender, receiver) = mpsc::channel::<()>();
    let (mock_address, mock) = spawn_mock(move |request, mut stream| {
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/v1/messages");
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        assert_eq!(body["stream"], true);
        let content = body["messages"][2]["content"][0]["content"]
            .as_str()
            .expect("tool result content");
        assert!(content.len() < CARGO.len());
        assert!(content.contains("error[E0425]"));
        assert!(content.contains("src/lib.rs:5:9"));
        assert!(content.contains("attempt to divide by zero"));

        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
        )
        .expect("write Anthropic SSE headers");
        write_chunk(&mut stream, ANTHROPIC_FIRST_EVENT);

        // Receiving this signal proves the proxy flushed message_start before
        // the upstream had sent any of the remaining events.
        receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("proxy streamed the first Anthropic event without buffering");
        write_chunk(&mut stream, ANTHROPIC_REMAINING_EVENTS);
        stream.write_all(b"0\r\n\r\n").expect("finish chunked body");
        stream.flush().expect("flush Anthropic SSE");
    });

    let proxy = start_proxy(format!("http://{mock_address}"), true, false);
    let body = anthropic_request(CARGO, true);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/messages",
        &[
            ("Content-Type", "application/json"),
            ("X-Api-Key", ANTHROPIC_FAKE_KEY),
            ("Anthropic-Version", "2023-06-01"),
        ],
        body.as_bytes(),
    );

    let mut received = Vec::new();
    read_until_contains(&mut client, &mut received, b"msg_anthropic_test");
    sender.send(()).expect("tell mock to continue");
    received.extend_from_slice(&read_all(&mut client));

    let (status, headers, response_body) = parse_response(&received);
    assert_eq!(status, 200);
    assert_eq!(
        header_value(&headers, "content-type"),
        Some("text/event-stream")
    );
    assert_eq!(header_value(&headers, "cache-control"), Some("no-cache"));
    let expected = [ANTHROPIC_FIRST_EVENT, ANTHROPIC_REMAINING_EVENTS].concat();
    assert_eq!(
        response_body, expected,
        "SSE events must pass through verbatim"
    );

    mock.join().expect("mock thread");
    proxy.finish();
}

#[test]
fn health_endpoint_does_not_contact_the_upstream() {
    // Port 1 is almost certainly closed; /health must still succeed locally.
    let proxy = start_proxy("http://127.0.0.1:1".to_string(), true, false);
    let mut client = send_request(
        proxy.address,
        "GET",
        "/health",
        &[("Accept", "application/json")],
        b"",
    );
    let raw = read_all(&mut client);
    let (status, headers, body) = parse_response(&raw);
    assert_eq!(status, 200);
    assert_eq!(
        header_value(&headers, "content-type"),
        Some("application/json")
    );
    assert!(String::from_utf8_lossy(&body).contains("\"status\":\"ok\""));
    proxy.finish();
}

#[test]
fn unreachable_upstream_returns_a_clean_502() {
    let proxy = start_proxy("http://127.0.0.1:1".to_string(), true, true);
    let mut client = send_request(
        proxy.address,
        "GET",
        "/v1/models",
        &[("Authorization", "Bearer sk-test-tokpress-not-real")],
        b"",
    );
    let raw = read_all(&mut client);
    let (status, _, body) = parse_response(&raw);
    assert_eq!(status, 502);
    let text = String::from_utf8_lossy(&body);
    assert!(text.contains("upstream request failed"), "{text}");

    let logs = proxy.finish();
    let joined = logs.join("\n");
    assert!(joined.contains("upstream request failed"), "{joined}");
    assert!(
        !joined.contains(FAKE_KEY),
        "credentials must never be logged"
    );
}

#[test]
fn proxy_measurement_uses_and_records_the_configured_divisor() {
    let dir = std::env::temp_dir().join(format!("tokpress-proxy-divisor-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create stats dir");
    let path = dir.join("stats.jsonl");

    let (mock_address, mock) = spawn_mock(|request, mut stream| {
        let body: Value = serde_json::from_slice(&request.body).expect("forwarded JSON");
        assert!(body["messages"][2]["content"]
            .as_str()
            .expect("tool content")
            .contains("error[E0425]"));
        respond(
            &mut stream,
            200,
            "OK",
            &[("Content-Type", "application/json")],
            br#"{"id":"chatcmpl-divisor","choices":[]}"#,
        );
    });

    let proxy = start_proxy_full(
        format!("http://{mock_address}"),
        true,
        true,
        4 * 1024 * 1024,
        tokpress::proxy::PruneConfig::default(),
        tokpress::proxy::CacheConfig::default(),
        Some(StatsStore::new(&path)),
        2,
    );
    let body = chat_request(CARGO, false);
    let mut client = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[("Content-Type", "application/json")],
        body.as_bytes(),
    );
    let raw = read_all(&mut client);
    let (status, _, _) = parse_response(&raw);
    assert_eq!(status, 200);
    mock.join().expect("mock thread");

    let outcome = wait_for_stats(&path, 1);
    assert_eq!(outcome.entries[0].divisor, 2);
    assert_eq!(
        outcome.entries[0].before_tokens,
        tokpress::tokens::estimate_with(&body, 2)
    );
    assert!(outcome.entries[0].before_tokens > outcome.entries[0].after_tokens);

    drop(proxy);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn concurrency_cap_rejects_extra_requests_with_503_and_recovers() {
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let (seen_tx, seen_rx) = mpsc::channel::<()>();
    let (mock_address, mock) = spawn_mock(move |_request, mut stream| {
        seen_tx.send(()).expect("signal request seen");
        // Hold the first request open until the test has probed the cap.
        release_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("release signal");
        respond(&mut stream, 200, "OK", &[], b"{\"ok\":true}");
    });

    let mut config = ProxyConfig::new(format!("http://{mock_address}"));
    config.listen = "127.0.0.1:0".to_string();
    config.max_concurrent_requests = 1;
    let proxy = start_proxy_config(config);

    let mut first = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[("Content-Type", "application/json")],
        br#"{"model":"m","messages":[]}"#,
    );
    seen_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("first request reaches the upstream");

    let mut second = send_request(
        proxy.address,
        "POST",
        "/v1/chat/completions",
        &[
            ("Content-Type", "application/json"),
            ("Authorization", "Bearer sk-secret-cap"),
        ],
        br#"{"model":"m","messages":[]}"#,
    );
    let raw = read_all(&mut second);
    let (status, headers, body) = parse_response(&raw);
    assert_eq!(status, 503);
    assert_eq!(header_value(&headers, "retry-after"), Some("1"));
    assert!(String::from_utf8_lossy(&body).contains("too many concurrent requests"));

    release_tx.send(()).expect("release first request");
    let raw = read_all(&mut first);
    let (status, _, body) = parse_response(&raw);
    assert_eq!(status, 200);
    assert_eq!(body, b"{\"ok\":true}");
    mock.join().expect("mock thread");

    let logs = proxy.finish().join("\n");
    assert!(logs.contains("too many concurrent requests"), "{logs}");
    assert!(!logs.contains("sk-secret-cap"), "keys must never be logged");
}

#[test]
fn serve_warns_when_bound_to_a_non_loopback_address() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tokpress"))
        .args(["serve", "--listen", "0.0.0.0:0", "--no-config"])
        .env("TOKPRESS_RECORD_STATS", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn tokpress serve");
    let stderr = child.stderr.take().expect("stderr pipe");
    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            let _ = tx.send(line);
        }
    });
    let mut lines = Vec::new();
    let found = loop {
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(line) => {
                let warned = line.contains("non-loopback");
                lines.push(line);
                if warned {
                    break true;
                }
            }
            Err(_) => break false,
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    let _ = reader.join();
    assert!(found, "expected a non-loopback warning, got {lines:?}");
}
