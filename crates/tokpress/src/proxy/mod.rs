//! Design layer 1 applied to LLM HTTP traffic (milestones M2 and M3).
//!
//! `tokpress serve` runs a local HTTP proxy. Requests are forwarded to a
//! configurable upstream with headers (including API keys) untouched. For
//! OpenAI-compatible chat/responses, Anthropic-compatible messages and native
//! Google Gemini `generateContent` requests, tool result text is run through the
//! same conservative compressors as `tokpress trim` before it goes upstream.
//! Streaming responses are passed through chunk by chunk.
//!
//! Safety rules:
//!
//! * If a body cannot be parsed or no tool output shrinks, the original bytes
//!   are forwarded unchanged.
//! * Request and response bodies, headers and credentials are never logged.
//! * An upstream failure produces a clear `502` instead of a broken request.

mod anthropic;
mod body;
mod cache;
mod gemini;
mod openai;
mod prune;
mod server;
mod usage;

pub use cache::CacheConfig;
pub use prune::PruneConfig;
pub use server::{Proxy, ProxyError};

use std::sync::Arc;

use crate::stats::StatsStore;

/// A named multi-provider route served by the single local listener.
///
/// The route name becomes a path prefix (`/openrouter/v1/...`) and the
/// upstream is the base URL for that provider. Configured routes override the
/// built-in defaults with the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// Short provider name, also used as the local path prefix.
    pub name: String,
    /// Upstream base URL for this provider.
    pub upstream: String,
}

impl Route {
    /// Create a route for `name` pointing at `upstream`.
    pub fn new(name: impl Into<String>, upstream: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            upstream: upstream.into(),
        }
    }
}

/// Resolve the upstream and forwarded path for one request.
///
/// A configured route such as `openrouter` matches `/openrouter/...` and the
/// prefix is removed before forwarding, so
/// `/openrouter/v1/chat/completions` becomes
/// `https://openrouter.ai/api/v1/chat/completions`. Requests without a route
/// prefix keep using the default `upstream` untouched. The query string is
/// preserved.
pub fn resolve_target<'a>(upstream: &'a str, routes: &'a [Route], url: &str) -> (&'a str, String) {
    let (upstream, forwarded, _) = resolve_target_named(upstream, routes, url);
    (upstream, forwarded)
}

/// Like [`resolve_target`], but also returns the matched route name.
///
/// The name is a short, secret-free provider label (for example `openrouter`);
/// it is used for per-provider estimator profiles and stats grouping.
pub fn resolve_target_named<'a>(
    upstream: &'a str,
    routes: &'a [Route],
    url: &str,
) -> (&'a str, String, Option<&'a str>) {
    let split = url.find(['?', '#']).unwrap_or(url.len());
    let (path, query) = url.split_at(split);
    let mut best: Option<(&'a str, &str, String)> = None;
    for route in routes {
        if route.name.is_empty()
            || route.name.contains('/')
            || route.name.starts_with('.')
            || route.name.contains(char::is_whitespace)
        {
            continue;
        }
        let prefix = format!("/{}", route.name);
        let rest = if path == prefix {
            Some("/")
        } else {
            path.strip_prefix(&prefix)
                .filter(|rest| rest.starts_with('/'))
        };
        let Some(rest) = rest else {
            continue;
        };
        let longer = best
            .as_ref()
            .is_none_or(|(_, _, current)| prefix.len() > current.len());
        if longer {
            best = Some((&route.upstream, &route.name, rest.to_string()));
        }
    }
    match best {
        Some((route_upstream, name, rest)) => {
            (route_upstream, format!("{rest}{query}"), Some(name))
        }
        None => (upstream, url.to_string(), None),
    }
}

/// Built-in provider routes. A request path such as `/openrouter/v1/models`
/// is forwarded to that provider with the prefix removed; `/v1/...` keeps
/// using the default `--upstream`.
pub fn default_routes() -> Vec<Route> {
    [
        ("openai", "https://api.openai.com"),
        ("anthropic", "https://api.anthropic.com"),
        ("openrouter", "https://openrouter.ai/api"),
        ("gemini", "https://generativelanguage.googleapis.com"),
        ("groq", "https://api.groq.com/openai"),
        ("deepseek", "https://api.deepseek.com"),
        ("together", "https://api.together.xyz"),
    ]
    .into_iter()
    .map(|(name, upstream)| Route::new(name, upstream))
    .collect()
}

/// Resolve a request by its original `Host` header instead of its path.
///
/// This is what transparent mode uses: the client still sends
/// `Host: api.openai.com` and the normal `/v1/...` path, so path-prefix routes
/// cannot distinguish providers. A host route maps that exact host name to an
/// upstream base URL while keeping the path untouched. The port suffix is
/// ignored during matching, and names are compared case-insensitively.
pub fn resolve_host_target<'a>(
    host_routes: &'a [Route],
    host: &str,
    url: &str,
) -> Option<(&'a str, String)> {
    resolve_host_target_named(host_routes, host, url)
        .map(|(upstream, forwarded, _)| (upstream, forwarded))
}

/// Like [`resolve_host_target`], but also returns the matched host route name.
pub fn resolve_host_target_named<'a>(
    host_routes: &'a [Route],
    host: &str,
    url: &str,
) -> Option<(&'a str, String, Option<&'a str>)> {
    let host = normalize_route_host(host)?;
    host_routes
        .iter()
        .find(|route| normalize_route_host(&route.name).as_deref() == Some(host.as_str()))
        .map(|route| {
            (
                route.upstream.as_str(),
                url.to_string(),
                Some(route.name.as_str()),
            )
        })
}

fn normalize_route_host(raw: &str) -> Option<String> {
    let mut host = raw.trim().to_ascii_lowercase();
    if let Some((name, port)) = host.rsplit_once(':') {
        if !name.is_empty() && !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) {
            host = name.to_string();
        }
    }
    let host = host.trim_end_matches('.').to_string();
    (!host.is_empty()).then_some(host)
}

/// A log sink. Lines passed here never contain headers, bodies or credentials.
/// Default cap on simultaneously handled requests (`ProxyConfig::max_concurrent_requests`).
pub const DEFAULT_MAX_CONCURRENT_REQUESTS: usize = 256;

pub type Logger = Arc<dyn Fn(&str) + Send + Sync>;

/// Configuration for the local proxy.
#[derive(Clone)]
pub struct ProxyConfig {
    /// Address to listen on, e.g. `127.0.0.1:8787` (port `0` picks one).
    pub listen: String,
    /// Upstream base URL, e.g. `https://api.openai.com`. Request paths are
    /// appended verbatim, so `/v1/chat/completions` becomes
    /// `<upstream>/v1/chat/completions`.
    pub upstream: String,
    /// Named provider routes served by the same listener. Requests to
    /// `/<name>/...` are forwarded to that route with the prefix removed.
    pub routes: Vec<Route>,
    /// Routes keyed by the original `Host` header, used by transparent mode.
    /// Each route name is a host name and the upstream receives the path
    /// unchanged. Host routes take precedence over path-prefix routes.
    /// Empty outside transparent mode.
    pub host_routes: Vec<Route>,
    /// Apply layer-1 compression to tool results in supported request bodies.
    pub compress: bool,
    /// Optional layer-2 conversation pruning and repeated-read deduplication.
    pub prune: PruneConfig,
    /// Layer-3 cache-friendly prefix protection (stable prompt prefixes and
    /// Anthropic `cache_control` markers).
    pub cache: CacheConfig,
    /// Largest accepted request body in bytes. Larger requests get a `413`.
    pub max_body_bytes: usize,
    /// Largest number of requests handled at the same time. Further requests
    /// get an immediate `503` with `Retry-After` instead of spawning unbounded
    /// threads. `0` means unlimited.
    pub max_concurrent_requests: usize,
    /// ASCII characters per estimated token used for compression safety checks
    /// and measurement (default: 4). See `tokpress calibrate`.
    pub chars_per_token: usize,
    /// Per-provider/model divisor overrides (`provider/model`, `provider/*`,
    /// `*/model`). The most specific match wins over `chars_per_token`.
    pub profiles: std::collections::BTreeMap<String, usize>,
    /// Log a safe, secret-free measurement line per request.
    pub stats: bool,
    /// Optional cumulative-savings store. When set, every measured request is
    /// appended as one small JSON line. Recording failures never break a
    /// request.
    pub stats_store: Option<StatsStore>,
    /// Optional log sink; defaults to stderr.
    pub logger: Option<Logger>,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            listen: "127.0.0.1:8787".to_string(),
            upstream: "https://api.openai.com".to_string(),
            routes: default_routes(),
            host_routes: Vec::new(),
            compress: true,
            prune: PruneConfig::default(),
            cache: CacheConfig::default(),
            max_body_bytes: 16 * 1024 * 1024,
            max_concurrent_requests: DEFAULT_MAX_CONCURRENT_REQUESTS,
            chars_per_token: crate::tokens::DEFAULT_CHARS_PER_TOKEN,
            profiles: std::collections::BTreeMap::new(),
            stats: false,
            stats_store: None,
            logger: None,
        }
    }
}

impl ProxyConfig {
    /// Create a configuration for `upstream` with all other defaults.
    pub fn new(upstream: impl Into<String>) -> Self {
        Self {
            upstream: upstream.into(),
            ..Self::default()
        }
    }

    /// Divisor for one request, using the most specific configured profile.
    pub fn divisor_for(&self, provider: Option<&str>, model: Option<&str>) -> usize {
        crate::tokens::resolve_profile_divisor(
            &self.profiles,
            self.chars_per_token,
            provider,
            model,
        )
    }

    /// Emit one safe log line.
    ///
    /// Callers must only pass method/path/status/counts, never headers or
    /// bodies. Keeping the formatting in one place makes that auditable.
    pub fn log(&self, message: &str) {
        let line = format!("tokpress: {message}");
        match &self.logger {
            Some(logger) => logger(&line),
            None => eprintln!("{line}"),
        }
    }
}

/// Format a URL for display without credentials, query string or fragment.
///
/// API keys sometimes travel in query parameters or userinfo; those must never
/// reach a terminal or log file.
pub fn display_url(raw: &str) -> String {
    let raw = raw.trim();
    let (scheme, rest) = match raw.split_once("://") {
        Some((scheme, rest)) => (Some(scheme), rest),
        None => (None, raw),
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let mut tail = &rest[authority_end..];
    if let Some(cut) = tail.find(['?', '#']) {
        tail = &tail[..cut];
    }
    let authority = match authority.rsplit_once('@') {
        Some((_userinfo, host)) => format!("***@{host}"),
        None => authority.to_string(),
    };
    match scheme {
        Some(scheme) => format!("{scheme}://{authority}{tail}"),
        None => format!("{authority}{tail}"),
    }
}

/// Validate and normalise an upstream base URL.
pub(crate) fn normalized_upstream(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("upstream URL is empty".to_string());
    }
    let uri: ureq::http::Uri = trimmed
        .parse()
        .map_err(|_| "upstream URL is not a valid http(s) URL".to_string())?;
    match uri.scheme_str() {
        Some("http") | Some("https") => {}
        _ => return Err("upstream URL must start with http:// or https://".to_string()),
    }
    if uri.authority().is_none() {
        return Err("upstream URL is missing a host".to_string());
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_url_hides_credentials_and_query() {
        assert_eq!(
            display_url("https://user:sk-secret@api.example.com/v1?key=sk-secret"),
            "https://***@api.example.com/v1"
        );
        assert_eq!(
            display_url("https://api.openai.com?api_key=sk-secret"),
            "https://api.openai.com"
        );
        assert_eq!(
            display_url("http://127.0.0.1:8080/v1/chat"),
            "http://127.0.0.1:8080/v1/chat"
        );
    }

    #[test]
    fn upstream_validation_requires_http_and_host() {
        assert_eq!(
            normalized_upstream("https://api.openai.com/").unwrap(),
            "https://api.openai.com"
        );
        assert!(normalized_upstream("ftp://example.com").is_err());
        assert!(normalized_upstream("https://").is_err());
        assert!(normalized_upstream("").is_err());
    }

    #[test]
    fn provider_routes_rewrite_the_prefix_and_keep_the_query() {
        let routes = default_routes();
        assert_eq!(
            resolve_target("https://api.openai.com", &routes, "/v1/chat/completions"),
            ("https://api.openai.com", "/v1/chat/completions".to_string())
        );
        assert_eq!(
            resolve_target(
                "https://api.openai.com",
                &routes,
                "/openrouter/v1/chat/completions?stream=true"
            ),
            (
                "https://openrouter.ai/api",
                "/v1/chat/completions?stream=true".to_string()
            )
        );
        assert_eq!(
            resolve_target("https://api.openai.com", &routes, "/anthropic/v1/messages"),
            ("https://api.anthropic.com", "/v1/messages".to_string())
        );
        assert_eq!(
            resolve_target("https://api.openai.com", &routes, "/gemini/v1beta/models"),
            (
                "https://generativelanguage.googleapis.com",
                "/v1beta/models".to_string()
            )
        );
    }

    #[test]
    fn route_matching_requires_a_whole_path_prefix() {
        let routes = vec![
            Route::new("api", "https://short.example"),
            Route::new("api-proxy", "https://long.example"),
        ];
        assert_eq!(
            resolve_target("https://default.example", &routes, "/api-proxy/v1/models"),
            ("https://long.example", "/v1/models".to_string())
        );
        assert_eq!(
            resolve_target("https://default.example", &routes, "/api/v1/models"),
            ("https://short.example", "/v1/models".to_string())
        );
        // A path that merely shares the name prefix is left alone.
        assert_eq!(
            resolve_target("https://default.example", &routes, "/apix/v1/models"),
            ("https://default.example", "/apix/v1/models".to_string())
        );
    }

    #[test]
    fn unsafe_route_names_are_ignored() {
        let routes = vec![
            Route::new("", "https://empty.example"),
            Route::new("bad/name", "https://slash.example"),
            Route::new(".hidden", "https://dot.example"),
            Route::new("has space", "https://space.example"),
        ];
        for path in [
            "/v1/models",
            "//v1/models",
            "/bad/name/v1/models",
            "/.hidden/v1/models",
            "/has space/v1/models",
        ] {
            assert_eq!(
                resolve_target("https://default.example", &routes, path),
                ("https://default.example", path.to_string()),
                "{path} should not match an unsafe route name"
            );
        }
    }

    #[test]
    fn host_routes_match_case_port_and_trailing_dot() {
        let routes = vec![
            Route::new("api.openai.com", "https://upstream.example/openai"),
            Route::new("api.anthropic.com", "https://upstream.example/anthropic"),
        ];
        assert_eq!(
            resolve_host_target(&routes, "API.OpenAI.com:443", "/v1/chat/completions"),
            Some((
                "https://upstream.example/openai",
                "/v1/chat/completions".to_string()
            ))
        );
        assert_eq!(
            resolve_host_target(&routes, "api.anthropic.com.", "/v1/messages"),
            Some((
                "https://upstream.example/anthropic",
                "/v1/messages".to_string()
            ))
        );
        assert_eq!(
            resolve_host_target(&routes, "unlisted.example", "/v1/models"),
            None
        );
        assert_eq!(resolve_host_target(&routes, "", "/v1/models"), None);
    }
}
