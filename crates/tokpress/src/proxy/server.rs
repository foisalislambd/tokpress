//! The blocking HTTP server and upstream forwarding (milestones M2 and M3).
//!
//! Built on `tiny_http` for the local listener and `ureq` for the upstream
//! client. Streaming bodies are copied chunk by chunk, so SSE deltas reach the
//! client as soon as the upstream sends them.

use std::io::{self, Read, Write};
use std::net::SocketAddr;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use tiny_http::{Header, Request, Response, Server, StatusCode};
use ureq::http::header::{HeaderName, HeaderValue};
use ureq::http::Method;

use super::body::BodyCompression;
use super::usage::{is_usage_endpoint, ResponseTap};
use super::{
    anthropic, gemini, normalized_upstream, openai, resolve_host_target, resolve_host_target_named,
    resolve_target, resolve_target_named, ProxyConfig,
};
use crate::stats::{StatsEntry, TokenUsage};
use crate::tokens;

/// A bound local proxy. Clone it to run and shut down from different threads.
#[derive(Clone)]
pub struct Proxy {
    server: Arc<Server>,
    config: ProxyConfig,
    agent: ureq::Agent,
    /// Number of request handlers still running, used for graceful shutdown.
    active: Arc<ActiveHandlers>,
}

/// Tracks in-flight request handlers so `shutdown` can wait for them.
#[derive(Default)]
struct ActiveHandlers {
    count: Mutex<usize>,
    idle: Condvar,
}

/// Lock the in-flight counter, tolerating poisoning: the counter is a plain
/// integer that is always valid, and a panicking handler must not take the
/// whole proxy down with it.
fn lock_count(count: &Mutex<usize>) -> std::sync::MutexGuard<'_, usize> {
    count
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl ActiveHandlers {
    fn current(&self) -> usize {
        *lock_count(&self.count)
    }

    fn enter(self: &Arc<Self>) -> ActiveGuard {
        *lock_count(&self.count) += 1;
        ActiveGuard(self.clone())
    }

    fn wait_idle(&self) {
        let mut count = lock_count(&self.count);
        while *count > 0 {
            count = self
                .idle
                .wait(count)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
}

struct ActiveGuard(Arc<ActiveHandlers>);

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        let mut count = lock_count(&self.0.count);
        *count = count.saturating_sub(1);
        if *count == 0 {
            self.0.idle.notify_all();
        }
    }
}

/// Errors raised while starting the proxy.
#[derive(Debug)]
pub enum ProxyError {
    /// The configured upstream URL is not a usable http(s) URL.
    BadUpstream(String),
    /// The local listener could not be bound.
    Bind(String),
}

impl std::fmt::Display for ProxyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadUpstream(message) => write!(f, "invalid upstream: {message}"),
            Self::Bind(message) => write!(f, "failed to bind listener: {message}"),
        }
    }
}

impl std::error::Error for ProxyError {}

impl Proxy {
    /// Bind the listener and build the upstream agent.
    pub fn bind(config: ProxyConfig) -> Result<Self, ProxyError> {
        let mut config = config;
        config.upstream = normalized_upstream(&config.upstream).map_err(ProxyError::BadUpstream)?;
        for route in &mut config.routes {
            if route.name.is_empty() || route.name.contains('/') {
                return Err(ProxyError::BadUpstream(format!(
                    "route name `{}` must be non-empty and contain no `/`",
                    route.name
                )));
            }
            route.upstream =
                normalized_upstream(&route.upstream).map_err(ProxyError::BadUpstream)?;
        }
        for route in &mut config.host_routes {
            if route.name.trim().is_empty() || route.name.contains('/') {
                return Err(ProxyError::BadUpstream(format!(
                    "host route name `{}` must be non-empty and contain no `/`",
                    route.name
                )));
            }
            route.upstream =
                normalized_upstream(&route.upstream).map_err(ProxyError::BadUpstream)?;
        }

        let server =
            Server::http(&config.listen).map_err(|error| ProxyError::Bind(error.to_string()))?;
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .max_redirects_will_error(false)
            // Never ask for an encoding we cannot inspect or forward verbatim.
            .accept_encoding("")
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(300)))
            .build()
            .new_agent();

        Ok(Self {
            server: Arc::new(server),
            config,
            agent,
            active: Arc::new(ActiveHandlers::default()),
        })
    }

    /// The actual local address (useful when binding port `0`).
    pub fn local_addr(&self) -> SocketAddr {
        self.server
            .server_addr()
            .to_ip()
            .expect("Proxy::bind only creates TCP listeners")
    }

    /// Serve until [`Proxy::shutdown`] is called or the listener dies.
    pub fn run(&self) -> io::Result<()> {
        for request in self.server.incoming_requests() {
            let limit = self.config.max_concurrent_requests;
            if limit > 0 && self.active.current() >= limit {
                // Answer immediately on the accept thread: no new thread, no body read.
                self.config
                    .log("rejected request: too many concurrent requests");
                let mut response = Response::from_data(error_json(
                    "tokpress: too many concurrent requests, retry shortly",
                ))
                .with_status_code(StatusCode(503));
                for (name, value) in [("Content-Type", "application/json"), ("Retry-After", "1")] {
                    if let Ok(header) = Header::from_bytes(name, value) {
                        response = response.with_header(header);
                    }
                }
                let _ = request.respond(response);
                continue;
            }
            let config = self.config.clone();
            let agent = self.agent.clone();
            let guard = self.active.enter();
            thread::spawn(move || {
                let _guard = guard;
                // A bug in request handling must never take the proxy down. The
                // dropped request is answered with a 500 by the HTTP layer, and
                // only a fixed, secret-free line is logged.
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    handle(request, &config, &agent);
                }));
                if outcome.is_err() {
                    config.log("internal error while handling a request (request dropped)");
                }
            });
        }
        // Also wait here so joining the server thread guarantees that the
        // final handler's stats line and log output are complete, even if a
        // handler was spawned concurrently with `shutdown`.
        self.active.wait_idle();
        Ok(())
    }

    /// Stop accepting new connections and wait for in-flight responses.
    ///
    /// Handlers record their stats and log line before dropping the guard, so
    /// a caller that joins the server thread observes complete measurements.
    pub fn shutdown(&self) {
        self.server.unblock();
        self.active.wait_idle();
    }
}

fn handle(mut request: Request, config: &ProxyConfig, agent: &ureq::Agent) {
    let method = request.method().as_str().to_string();
    let url = request.url().to_string();
    let path = url.split(['?', '#']).next().unwrap_or(&url).to_string();

    if path == "/health" || path == "/healthz" {
        drop_discarded_body(&mut request);
        respond_json(
            request,
            200,
            br#"{"status":"ok","service":"tokpress"}"#.to_vec(),
        );
        return;
    }

    let headers: Vec<(String, String)> = request
        .headers()
        .iter()
        .map(|header| {
            (
                header.field.as_str().as_str().to_string(),
                header.value.as_str().to_string(),
            )
        })
        .collect();

    let body = match read_body(&mut request, config.max_body_bytes) {
        Ok(body) => body,
        Err(BodyError::TooLarge) => {
            config.log(&format!(
                "{method} {path} rejected: body larger than {} bytes",
                config.max_body_bytes
            ));
            respond_json(request, 413, error_json("tokpress: request body too large"));
            return;
        }
        Err(BodyError::Io) => {
            respond_json(
                request,
                400,
                error_json("tokpress: could not read request body"),
            );
            return;
        }
    };

    let identity = request_identity(config, &url, &headers, &body);
    let divisor = config.divisor_for(identity.provider.as_deref(), identity.model.as_deref());
    let compression = maybe_compress(&method, &url, &headers, &body, divisor, config);
    let body = match &compression {
        Some(compression) => compression.text.clone().into_bytes(),
        None => body,
    };

    forward(
        request,
        config,
        agent,
        &method,
        &url,
        &path,
        &headers,
        body,
        compression,
        identity,
        divisor,
    );
}

/// Provider and model labels for one request, used only for grouping and
/// estimator profiles. They come from the matched route and the request's
/// `model` field, never from prompts, headers or credentials.
#[derive(Clone, Debug, Default)]
struct RequestIdentity {
    provider: Option<String>,
    model: Option<String>,
}

fn request_identity(
    config: &ProxyConfig,
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> RequestIdentity {
    let path_route = resolve_target_named(&config.upstream, &config.routes, url).2;
    let host_route = header_value(headers, "host").and_then(|host| {
        resolve_host_target_named(&config.host_routes, host, url).and_then(|(_, _, name)| name)
    });
    let provider = path_route
        .or(host_route)
        .and_then(provider_label)
        .or_else(|| endpoint_provider(url));
    let model = serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("model")
                .and_then(|model| model.as_str())
                .map(str::to_string)
        })
        // Native Gemini requests carry the model in the URL, not the body.
        .or_else(|| gemini::model_from_path(url))
        .and_then(|model| tokens::sanitize_profile_label(&model));
    RequestIdentity { provider, model }
}

/// Map well-known host routes to the short provider names used by path routes.
fn provider_label(raw: &str) -> Option<String> {
    let raw = raw.trim().trim_end_matches('.');
    let mapped = match raw {
        "api.openai.com" => "openai",
        "api.anthropic.com" => "anthropic",
        "openrouter.ai" => "openrouter",
        "generativelanguage.googleapis.com" => "gemini",
        "api.groq.com" => "groq",
        "api.deepseek.com" => "deepseek",
        "api.together.xyz" => "together",
        other => other,
    };
    tokens::sanitize_profile_label(mapped)
}

/// Best-effort provider name when no route matched: the endpoint shape tells
/// us whether this is an OpenAI- or Anthropic-compatible request.
fn endpoint_provider(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    if path.ends_with("/v1/messages") {
        Some("anthropic".to_string())
    } else if gemini::is_generate_endpoint(path) {
        Some("gemini".to_string())
    } else if path.ends_with("/v1/chat/completions") || path.ends_with("/v1/responses") {
        Some("openai".to_string())
    } else {
        None
    }
}

fn maybe_compress(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
    divisor: usize,
    config: &ProxyConfig,
) -> Option<BodyCompression> {
    if !config.compress || method != "POST" || !looks_like_json(headers) {
        return None;
    }
    let text = std::str::from_utf8(body).ok()?;
    let mut prune = config.prune;
    prune.chars_per_token = divisor;
    openai::compress_request_body_with_prune(url, text, &prune, &config.cache)
        .or_else(|| anthropic::compress_request_body_with_prune(url, text, &prune, &config.cache))
        .or_else(|| gemini::compress_request_body_with_prune(url, text, &prune, &config.cache))
}

#[allow(clippy::too_many_arguments)]
fn measured_entry(
    config: &ProxyConfig,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &[u8],
    compression: Option<&BodyCompression>,
    identity: &RequestIdentity,
    divisor: usize,
) -> Option<StatsEntry> {
    if !config.compress || method != "POST" || !looks_like_json(headers) {
        return None;
    }
    if let Some(compression) = compression {
        let mut entry = StatsEntry::new(
            crate::stats::Source::Proxy,
            path,
            compression.before_tokens,
            compression.after_tokens,
            compression.before_bytes,
            compression.after_bytes,
        );
        entry.tool_outputs = compression.tool_outputs;
        entry.pruned_results = compression.pruned_results;
        entry.deduped_reads = compression.deduped_reads;
        entry.divisor = divisor;
        entry.provider = identity.provider.clone();
        entry.model = identity.model.clone();
        return Some(entry);
    }
    // Unchanged JSON requests are still measured so the totals show how many
    // requests were forwarded without a saving.
    let text = std::str::from_utf8(body).ok()?;
    let estimate = tokens::estimate_with(text, divisor);
    let mut entry = StatsEntry::new(
        crate::stats::Source::Proxy,
        path,
        estimate,
        estimate,
        body.len(),
        body.len(),
    );
    entry.divisor = divisor;
    entry.provider = identity.provider.clone();
    entry.model = identity.model.clone();
    Some(entry)
}

fn looks_like_json(headers: &[(String, String)]) -> bool {
    match header_value(headers, "content-type") {
        Some(value) => {
            let value = value.to_ascii_lowercase();
            value.contains("application/json") || value.contains("+json")
        }
        // Some clients omit Content-Type. Trying to parse is still safe: a
        // non-JSON body simply fails to parse and is forwarded unchanged.
        None => true,
    }
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(field, _)| field.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

#[allow(clippy::too_many_arguments)]
fn forward(
    request: Request,
    config: &ProxyConfig,
    agent: &ureq::Agent,
    method: &str,
    url: &str,
    path: &str,
    headers: &[(String, String)],
    body: Vec<u8>,
    compression: Option<BodyCompression>,
    identity: RequestIdentity,
    divisor: usize,
) {
    let (upstream_base, forwarded_url) = header_value(headers, "host")
        .and_then(|host| resolve_host_target(&config.host_routes, host, url))
        .unwrap_or_else(|| resolve_target(&config.upstream, &config.routes, url));
    let target = join_upstream(upstream_base, &forwarded_url);
    let stats_entry = measured_entry(
        config,
        method,
        path,
        headers,
        &body,
        compression.as_ref(),
        &identity,
        divisor,
    );
    let Ok(parsed_method) = Method::from_bytes(method.as_bytes()) else {
        respond_json(
            request,
            400,
            error_json("tokpress: unsupported HTTP method"),
        );
        return;
    };

    let request_connection_tokens = connection_tokens(headers);
    let mut builder = ureq::http::Request::builder()
        .method(parsed_method)
        .uri(target);
    for (field, value) in headers {
        if skip_request_header(field, &request_connection_tokens) {
            continue;
        }
        let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(field.as_bytes()),
            HeaderValue::from_bytes(value.as_bytes()),
        ) else {
            continue;
        };
        builder = builder.header(name, value);
    }

    let upstream_request = match builder.body(body) {
        Ok(request) => request,
        Err(_) => {
            respond_json(
                request,
                400,
                error_json("tokpress: could not forward request"),
            );
            return;
        }
    };

    let upstream = match agent.run(upstream_request) {
        Ok(response) => response,
        Err(error) => {
            let reason = upstream_error_label(&error);
            record_stats(config, stats_entry, None);
            config.log(&format!(
                "{method} {path} upstream request failed ({reason})"
            ));
            respond_json(
                request,
                502,
                error_json("tokpress: upstream request failed"),
            );
            return;
        }
    };

    let (parts, upstream_body) = upstream.into_parts();
    let status = parts.status.as_u16();
    let reason = parts.status.canonical_reason().unwrap_or("Unknown");

    // Tap the response for provider-reported usage only when someone will see
    // the result and the request is a generation endpoint. The tap never
    // changes the bytes and never buffers an SSE stream.
    let mut usage_tap = if stats_entry.is_some()
        && (config.stats || config.stats_store.is_some())
        && is_usage_endpoint(path)
    {
        ResponseTap::for_content_type(header_map_value(&parts.headers, "content-type"))
    } else {
        ResponseTap::off()
    };

    // Write the response through `into_writer` instead of `Request::respond`.
    // tiny_http's high-level response writer buffers its output (a `BufWriter`
    // plus a chunked encoder) and only flushes when the whole body is done,
    // which would defeat SSE streaming. Writing the message ourselves lets us
    // flush after every upstream read.
    let http_version = (request.http_version().0, request.http_version().1);
    let keep_alive = client_wants_keep_alive(http_version, headers);
    let writer = request.into_writer();
    let result = write_response(
        writer,
        method,
        status,
        reason,
        &parts.headers,
        upstream_body,
        http_version,
        keep_alive,
        &mut usage_tap,
    );
    let usage = usage_tap.finish();
    // Measurement must never break a request, so failures are ignored.
    record_stats(config, stats_entry, usage);

    if config.stats {
        if let Some(compression) = &compression {
            let saved = compression.before_tokens - compression.after_tokens;
            config.log(&format!(
                "{method} {path} tool output {before} -> {after} tokens ({saved} fewer, {count} field(s), {pruned} pruned result(s), {deduped} deduped read(s), {protected} cache-protected message(s)), bytes {before_bytes} -> {after_bytes}, upstream {status}{usage}",
                before = compression.before_tokens,
                after = compression.after_tokens,
                count = compression.tool_outputs,
                pruned = compression.pruned_results,
                deduped = compression.deduped_reads,
                protected = compression.protected_messages,
                before_bytes = compression.before_bytes,
                after_bytes = compression.after_bytes,
                usage = usage_note(usage),
            ));
        } else {
            config.log(&format!(
                "{method} {path} forwarded unchanged, upstream {status}{}",
                usage_note(usage)
            ));
        }
    }

    if let Err(error) = result {
        // The client going away mid-stream is normal; record a short, safe line.
        config.log(&format!("{method} {path} response ended early ({error})"));
    }
}

/// Record one measurement with any usage learned from the response.
fn record_stats(config: &ProxyConfig, entry: Option<StatsEntry>, usage: Option<TokenUsage>) {
    if let (Some(store), Some(entry)) = (&config.stats_store, entry) {
        // Measurement must never break a request.
        let _ = store.record(&entry.with_usage(usage));
    }
}

/// A short, secret-free suffix for the stats log line.
fn usage_note(usage: Option<TokenUsage>) -> String {
    match usage {
        Some(usage) => format!(
            ", provider usage input {} output {} cached {}",
            usage.input_tokens, usage.output_tokens, usage.cached_input_tokens
        ),
        None => String::new(),
    }
}

fn header_map_value<'a>(headers: &'a ureq::http::HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn client_wants_keep_alive(http_version: (u8, u8), headers: &[(String, String)]) -> bool {
    match header_value(headers, "connection").map(|value| value.to_ascii_lowercase()) {
        Some(value) if value.contains("close") => false,
        Some(value) if value.contains("keep-alive") => true,
        _ => http_version >= (1, 1),
    }
}

#[allow(clippy::too_many_arguments)]
fn write_response(
    mut writer: Box<dyn Write + Send>,
    method: &str,
    status: u16,
    reason: &str,
    headers: &ureq::http::HeaderMap,
    body: ureq::Body,
    http_version: (u8, u8),
    mut keep_alive: bool,
    usage_tap: &mut ResponseTap,
) -> io::Result<()> {
    let no_body = method.eq_ignore_ascii_case("HEAD")
        || (100..200).contains(&status)
        || status == 204
        || status == 304;
    let length = body
        .content_length()
        .and_then(|length| usize::try_from(length).ok());
    let http_1_1 = http_version >= (1, 1);
    let chunked = !no_body && length.is_none() && http_1_1 && keep_alive;
    if !no_body && length.is_none() && !chunked {
        // Without a length or chunking the only delimiter is EOF, so the
        // connection cannot be reused afterwards.
        keep_alive = false;
    }

    let tokens = header_map_connection_tokens(headers);
    write!(writer, "HTTP/1.1 {status} {reason}\r\n")?;
    for (name, value) in headers.iter() {
        if skip_response_header(name.as_str(), &tokens) {
            continue;
        }
        let Ok(value) = value.to_str() else {
            continue;
        };
        write!(writer, "{}: {value}\r\n", name.as_str())?;
    }
    if no_body {
        // A HEAD response or a 304 may still describe the entity length.
        if let Some(length) = length {
            write!(writer, "Content-Length: {length}\r\n")?;
        }
    } else if chunked {
        writer.write_all(b"Transfer-Encoding: chunked\r\n")?;
    } else if let Some(length) = length {
        write!(writer, "Content-Length: {length}\r\n")?;
    }
    write!(
        writer,
        "Connection: {}\r\n\r\n",
        if keep_alive { "keep-alive" } else { "close" }
    )?;
    writer.flush()?;

    if no_body {
        return Ok(());
    }

    let mut reader = body.into_reader();
    if chunked {
        copy_stream(&mut writer, &mut reader, true, usage_tap)?;
        Ok(())
    } else if let Some(length) = length {
        let copied = copy_stream(
            &mut writer,
            &mut reader.take(length as u64),
            false,
            usage_tap,
        )?;
        if copied != length as u64 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "upstream body shorter than Content-Length",
            ));
        }
        Ok(())
    } else {
        copy_stream(&mut writer, &mut reader, false, usage_tap)?;
        Ok(())
    }
}

/// Copy upstream bytes to the client, flushing after every read so streaming
/// responses (SSE) reach the client immediately instead of at the end.
fn copy_stream(
    writer: &mut dyn Write,
    reader: &mut dyn Read,
    chunked: bool,
    usage_tap: &mut ResponseTap,
) -> io::Result<u64> {
    let mut buffer = [0u8; 8192];
    let mut total = 0u64;
    loop {
        let read = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        // Inspect before writing: if the client disconnects mid-stream, usage
        // that already arrived is still counted.
        usage_tap.feed(&buffer[..read]);
        if chunked {
            write!(writer, "{read:x}\r\n")?;
            writer.write_all(&buffer[..read])?;
            writer.write_all(b"\r\n")?;
        } else {
            writer.write_all(&buffer[..read])?;
        }
        writer.flush()?;
        total += read as u64;
    }
    if chunked {
        writer.write_all(b"0\r\n\r\n")?;
    }
    writer.flush()?;
    Ok(total)
}

fn header_map_connection_tokens(headers: &ureq::http::HeaderMap) -> Vec<String> {
    headers
        .get_all("connection")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(|token| token.trim().to_ascii_lowercase())
        .filter(|token| !token.is_empty())
        .collect()
}

fn join_upstream(base: &str, path_and_query: &str) -> String {
    let base = base.trim_end_matches('/');
    if path_and_query.starts_with('/') {
        format!("{base}{path_and_query}")
    } else {
        format!("{base}/{path_and_query}")
    }
}

fn connection_tokens(headers: &[(String, String)]) -> Vec<String> {
    headers
        .iter()
        .filter(|(field, _)| field.eq_ignore_ascii_case("connection"))
        .flat_map(|(_, value)| value.split(','))
        .map(|token| token.trim().to_ascii_lowercase())
        .filter(|token| !token.is_empty())
        .collect()
}

fn is_hop_by_hop(field: &str) -> bool {
    [
        "connection",
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "proxy-connection",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
    ]
    .iter()
    .any(|name| field.eq_ignore_ascii_case(name))
}

fn skip_request_header(field: &str, connection_tokens: &[String]) -> bool {
    is_hop_by_hop(field)
        || field.eq_ignore_ascii_case("host")
        || field.eq_ignore_ascii_case("content-length")
        || field.eq_ignore_ascii_case("expect")
        || connection_tokens
            .iter()
            .any(|token| token.eq_ignore_ascii_case(field))
}

fn skip_response_header(field: &str, connection_tokens: &[String]) -> bool {
    is_hop_by_hop(field)
        || field.eq_ignore_ascii_case("content-length")
        || connection_tokens
            .iter()
            .any(|token| token.eq_ignore_ascii_case(field))
}

fn upstream_error_label(error: &ureq::Error) -> &'static str {
    match error {
        ureq::Error::Timeout(_) => "timeout",
        ureq::Error::HostNotFound => "host not found",
        ureq::Error::ConnectionFailed => "connection failed",
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => "TLS failure",
        ureq::Error::BadUri(_) | ureq::Error::Http(_) => "invalid request",
        ureq::Error::Protocol(_) => "protocol error",
        ureq::Error::Io(error) => match error.kind() {
            io::ErrorKind::ConnectionRefused => "connection refused",
            io::ErrorKind::TimedOut => "timeout",
            io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset => "connection closed",
            _ => "I/O error",
        },
        _ => "request failed",
    }
}

enum BodyError {
    TooLarge,
    Io,
}

fn read_body(request: &mut Request, max_body_bytes: usize) -> Result<Vec<u8>, BodyError> {
    if let Some(length) = request.body_length() {
        if length > max_body_bytes {
            return Err(BodyError::TooLarge);
        }
    }
    let mut body = Vec::new();
    let mut limited = request
        .as_reader()
        .take((max_body_bytes as u64).saturating_add(1));
    limited.read_to_end(&mut body).map_err(|_| BodyError::Io)?;
    if body.len() > max_body_bytes {
        return Err(BodyError::TooLarge);
    }
    Ok(body)
}

/// Drain a request body we are not going to use, so keep-alive stays sane.
fn drop_discarded_body(request: &mut Request) {
    let mut sink = Vec::new();
    let _ = request.as_reader().take(64 * 1024).read_to_end(&mut sink);
}

fn error_json(message: &str) -> Vec<u8> {
    serde_json::json!({
        "error": {
            "message": message,
            "type": "tokpress_proxy_error"
        }
    })
    .to_string()
    .into_bytes()
}

fn json_content_type() -> Header {
    // Both inputs are static ASCII, so this cannot fail.
    Header::from_bytes("Content-Type", "application/json").expect("static header is valid")
}

fn respond_json(request: Request, status: u16, body: Vec<u8>) {
    let response = Response::from_data(body)
        .with_status_code(StatusCode(status))
        .with_header(json_content_type());
    let _ = request.respond(response);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handler_counter_survives_a_panicking_handler() {
        let active = Arc::new(ActiveHandlers::default());
        let poisoner = active.clone();
        let _ = thread::spawn(move || {
            let _guard = poisoner.count.lock().expect("lock");
            panic!("simulated handler panic while holding the counter");
        })
        .join();
        assert!(active.count.is_poisoned());
        // The proxy keeps counting and can still drain on shutdown.
        let guard = active.enter();
        assert_eq!(active.current(), 1);
        drop(guard);
        assert_eq!(active.current(), 0);
        active.wait_idle();
    }

    #[test]
    fn joins_upstream_paths_without_double_slashes() {
        assert_eq!(
            join_upstream("https://api.openai.com/", "/v1/models"),
            "https://api.openai.com/v1/models"
        );
        assert_eq!(
            join_upstream("http://127.0.0.1:9000", "v1/chat/completions?x=1"),
            "http://127.0.0.1:9000/v1/chat/completions?x=1"
        );
    }

    #[test]
    fn strips_hop_by_hop_and_connection_nominated_headers() {
        let tokens = vec!["x-hop".to_string()];
        assert!(skip_request_header("Connection", &tokens));
        assert!(skip_request_header("Host", &tokens));
        assert!(skip_request_header("Content-Length", &tokens));
        assert!(skip_request_header("X-Hop", &tokens));
        assert!(!skip_request_header("Authorization", &tokens));
        assert!(!skip_response_header("Content-Type", &tokens));
        assert!(skip_response_header("Transfer-Encoding", &tokens));
    }

    #[test]
    fn detects_json_content_types() {
        let json = vec![(
            "Content-Type".to_string(),
            "application/json; charset=utf-8".to_string(),
        )];
        let problem = vec![(
            "content-type".to_string(),
            "application/problem+json".to_string(),
        )];
        let text = vec![("content-type".to_string(), "text/plain".to_string())];
        assert!(looks_like_json(&json));
        assert!(looks_like_json(&problem));
        assert!(!looks_like_json(&text));
        assert!(looks_like_json(&[]));
    }
}
