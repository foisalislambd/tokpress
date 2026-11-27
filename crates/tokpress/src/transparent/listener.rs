//! TLS-terminating transparent listener.
//!
//! The listener accepts HTTPS for the allow-listed AI hosts, terminates TLS
//! with the local CA's leaf certificate, and forwards the decrypted HTTP/1.1
//! bytes to the normal tokpress proxy on loopback. The proxy then applies the
//! same compression and streaming logic as `tokpress serve`.
//!
//! Only HTTP/1.1 is advertised through ALPN. Clients that offer `h2` fall back
//! to HTTP/1.1; clients that require HTTP/2 are documented as unsupported.
//!
//! A connection is only accepted when both the TLS server name and the HTTP
//! `Host` header are in the allow-list and are not pinned. Anything else is
//! closed without being forwarded.

use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use rustls::{ServerConfig, ServerConnection, StreamOwned};

use super::ca::{leaf_rustls_material, TlsMaterial};
use super::policy::{normalize_host, HostPolicy};
use crate::proxy::Logger;

const MAX_HEADER_BYTES: usize = 64 * 1024;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const POLL_TIMEOUT: Duration = Duration::from_millis(20);
const BUFFER_BYTES: usize = 16 * 1024;

/// Configuration for [`TransparentListener`].
#[derive(Clone)]
pub struct ListenerConfig {
    /// Address to listen on, e.g. `127.0.0.1:443`.
    pub listen: String,
    /// Local plain-HTTP tokpress proxy to forward decrypted requests to.
    pub proxy_addr: String,
    /// Host allow-list and pinned exclusions.
    pub policy: HostPolicy,
    /// CA and leaf material.
    pub material: TlsMaterial,
    /// Optional safe log sink. Lines never include headers or bodies.
    pub logger: Option<Logger>,
}

/// A bound TLS listener. Clone it to run and shut down from different threads.
#[derive(Clone)]
pub struct TransparentListener {
    listener: Arc<TcpListener>,
    addr: SocketAddr,
    config: Arc<ListenerConfig>,
    tls: Arc<ServerConfig>,
    running: Arc<AtomicBool>,
}

impl TransparentListener {
    /// Bind the TLS listener and validate the certificate material.
    pub fn bind(config: ListenerConfig) -> Result<Self, String> {
        let (chain, key) = leaf_rustls_material(&config.material)?;
        let mut tls = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .map_err(|error| format!("cannot configure TLS: {error}"))?;
        tls.alpn_protocols = vec![b"http/1.1".to_vec()];
        let listener = TcpListener::bind(&config.listen)
            .map_err(|error| format!("cannot bind transparent listener: {error}"))?;
        let addr = listener
            .local_addr()
            .map_err(|error| format!("cannot read transparent listener address: {error}"))?;
        Ok(Self {
            listener: Arc::new(listener),
            addr,
            config: Arc::new(config),
            tls: Arc::new(tls),
            running: Arc::new(AtomicBool::new(true)),
        })
    }

    /// The actual bound address (useful when binding port `0`).
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Serve until [`TransparentListener::shutdown`] is called.
    pub fn run(&self) -> io::Result<()> {
        for incoming in self.listener.incoming() {
            if !self.running.load(Ordering::SeqCst) {
                break;
            }
            let stream = incoming?;
            let config = self.config.clone();
            let tls = self.tls.clone();
            thread::spawn(move || handle(stream, &config, &tls));
        }
        Ok(())
    }

    /// Stop accepting new connections. In-flight connections finish normally.
    pub fn shutdown(&self) {
        self.running.store(false, Ordering::SeqCst);
        // Wake the blocking accept loop.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(250));
    }
}

fn handle(socket: TcpStream, config: &ListenerConfig, tls_config: &Arc<ServerConfig>) {
    let _ = socket.set_read_timeout(Some(POLL_TIMEOUT));
    let _ = socket.set_write_timeout(Some(Duration::from_secs(30)));
    let _ = socket.set_nodelay(true);
    let Ok(connection) = ServerConnection::new(tls_config.clone()) else {
        return;
    };
    let mut tls = StreamOwned::new(connection, socket);
    if !complete_handshake(&mut tls) {
        return;
    }
    let Some(server_name) = tls.conn.server_name().map(str::to_ascii_lowercase) else {
        config.log("transparent: connection without a TLS server name rejected");
        return;
    };
    if !config.policy.should_intercept(&server_name) {
        // Pinned or unlisted names are never decrypted further. The hosts file
        // should already keep them away from this listener.
        config.log(&format!(
            "transparent: skipped {server_name} (pinned or not listed)"
        ));
        return;
    }

    let Some(header) = read_header(&mut tls) else {
        return;
    };
    let Some(host) = request_host(&header).and_then(|host| normalize_host(&host).ok()) else {
        respond(
            &mut tls,
            400,
            "Bad Request",
            "missing or invalid Host header",
        );
        return;
    };
    if !config.policy.should_intercept(&host) {
        respond(
            &mut tls,
            403,
            "Forbidden",
            "host is not in the tokpress transparent allow-list",
        );
        return;
    }

    let mut upstream = match TcpStream::connect(&config.proxy_addr) {
        Ok(upstream) => upstream,
        Err(_) => {
            config.log("transparent: local tokpress proxy is not reachable");
            respond(
                &mut tls,
                502,
                "Bad Gateway",
                "local tokpress proxy is not running",
            );
            return;
        }
    };
    let _ = upstream.set_read_timeout(Some(POLL_TIMEOUT));
    let _ = upstream.set_write_timeout(Some(Duration::from_secs(30)));
    let _ = upstream.set_nodelay(true);
    if upstream.write_all(&header).is_err() {
        return;
    }
    let _ = pipe(&mut tls, &mut upstream);
}

fn complete_handshake(tls: &mut StreamOwned<ServerConnection, TcpStream>) -> bool {
    let deadline = Instant::now() + HANDSHAKE_TIMEOUT;
    while tls.conn.is_handshaking() {
        match tls.conn.complete_io(&mut tls.sock) {
            Ok(_) => {}
            Err(error) if would_block(&error) => {
                if Instant::now() > deadline {
                    return false;
                }
            }
            Err(_) => return false,
        }
    }
    true
}

fn read_header(tls: &mut StreamOwned<ServerConnection, TcpStream>) -> Option<Vec<u8>> {
    let mut header = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if find_header_end(&header).is_some() {
            return Some(header);
        }
        if header.len() > MAX_HEADER_BYTES {
            return None;
        }
        match tls.read(&mut chunk) {
            Ok(0) => return None,
            Ok(read) => header.extend_from_slice(&chunk[..read]),
            Err(error) if would_block(&error) || error.kind() == io::ErrorKind::Interrupted => {
                if Instant::now() > deadline {
                    return None;
                }
            }
            Err(_) => return None,
        }
    }
}

/// The request target host from the first `Host` header, if present.
fn request_host(header: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(header).ok()?;
    let mut lines = text.split("\r\n");
    let request_line = lines.next()?;
    if !request_line.contains(" HTTP/1.") {
        return None;
    }
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("host") {
                let value = value.trim();
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

fn find_header_end(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|window| window == b"\r\n\r\n")
}

fn pipe(
    tls: &mut StreamOwned<ServerConnection, TcpStream>,
    upstream: &mut TcpStream,
) -> io::Result<()> {
    let mut buffer = vec![0u8; BUFFER_BYTES];
    let mut idle = Instant::now();
    let mut client_open = true;
    loop {
        let mut activity = false;
        if client_open {
            match tls.read(&mut buffer) {
                Ok(0) => {
                    client_open = false;
                    let _ = upstream.shutdown(Shutdown::Write);
                }
                Ok(read) => {
                    upstream.write_all(&buffer[..read])?;
                    activity = true;
                }
                Err(error) if would_block(&error) || error.kind() == io::ErrorKind::Interrupted => {
                }
                Err(error) => return Err(error),
            }
        }
        match upstream.read(&mut buffer) {
            Ok(0) => {
                tls.conn.send_close_notify();
                let _ = tls.flush();
                return Ok(());
            }
            Ok(read) => {
                tls.write_all(&buffer[..read])?;
                tls.flush()?;
                activity = true;
            }
            Err(error) if would_block(&error) || error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
        if activity {
            idle = Instant::now();
        }
        if idle.elapsed() > IDLE_TIMEOUT {
            return Ok(());
        }
    }
}

fn respond(
    tls: &mut StreamOwned<ServerConnection, TcpStream>,
    status: u16,
    reason: &str,
    message: &str,
) {
    let body = format!("{{\"error\":\"tokpress: {message}\"}}");
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = tls.write_all(response.as_bytes());
    let _ = tls.flush();
    tls.conn.send_close_notify();
    let _ = tls.flush();
}

fn would_block(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

impl ListenerConfig {
    /// Emit one safe log line.
    fn log(&self, message: &str) {
        if let Some(logger) = &self.logger {
            logger(message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_end_of_headers_only_once() {
        assert_eq!(find_header_end(b"GET / HTTP/1.1\r\n\r\n"), Some(14));
        assert_eq!(find_header_end(b"GET / HTTP/1.1\r\n"), None);
        assert_eq!(find_header_end(b"\r\n\r\n"), Some(0));
    }

    #[test]
    fn parses_case_insensitive_host_headers() {
        let request = b"POST /v1/chat HTTP/1.1\r\nhOsT: API.OpenAI.com:443\r\n\r\n{}";
        assert_eq!(request_host(request).as_deref(), Some("API.OpenAI.com:443"));
        assert_eq!(request_host(b"GET / HTTP/1.1\r\n\r\n"), None);
        assert_eq!(request_host(b"garbage"), None);
    }

    #[test]
    fn rejects_requests_without_an_http_version() {
        assert_eq!(request_host(b"GET /\r\nHost: api.openai.com\r\n\r\n"), None);
    }
}
