//! Host policy for optional transparent mode (milestone M10).
//!
//! Transparent mode never touches traffic for an arbitrary host. Only the
//! hosts the user listed are redirected through the local listener, and
//! certificate-pinned apps can be excluded explicitly. Everything else is
//! left alone.

/// AI API hosts covered by `tokpress transparent enable` by default.
///
/// They mirror the built-in provider routes in [`crate::proxy`]. Users can
/// add more hosts with repeated `--host` flags.
pub const DEFAULT_HOSTS: &[&str] = &[
    "api.anthropic.com",
    "api.deepseek.com",
    "api.groq.com",
    "api.openai.com",
    "api.together.xyz",
    "generativelanguage.googleapis.com",
    "openrouter.ai",
];

/// Hosts known to be used by applications that commonly pin certificates.
///
/// These are never intercepted, even if they are also passed with `--host`.
/// The list is deliberately conservative: certificate pinning is a property of
/// the application, not something a proxy can detect reliably, so the README
/// also tells users to use `tokpress wrap` for such tools.
pub const DEFAULT_PINNED: &[&str] = &[
    "api.githubcopilot.com",
    "api2.cursor.sh",
    "api3.cursor.sh",
    "api4.cursor.sh",
    "chat.openai.com",
    "chatgpt.com",
    "copilot-proxy.githubusercontent.com",
    "cursor.sh",
];

/// A normalised host. Lowercase, no port, no trailing dot.
pub type Host = String;

/// Normalise one host name from a command-line flag, the hosts file or an HTTP
/// `Host` header.
///
/// This intentionally accepts only DNS names (not IP literals): redirecting an
/// IP address through a hosts file would capture unrelated traffic. Port
/// suffixes are accepted and removed, so `API.OpenAI.com:443` becomes
/// `api.openai.com`.
pub fn normalize_host(raw: &str) -> Result<Host, String> {
    let mut host = raw.trim().to_ascii_lowercase();
    if host.is_empty() {
        return Err("host name is empty".to_string());
    }
    if host.ends_with('.') {
        host.pop();
    }
    // Strip one optional port. IPv6 literals contain multiple colons and are
    // rejected by the character check below.
    if let Some((name, port)) = host.rsplit_once(':') {
        if !name.is_empty() && !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) {
            host = name.to_string();
        }
    }
    if host.is_empty() || host.len() > 253 {
        return Err(format!("invalid host name `{raw}`"));
    }
    if host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return Err(format!("invalid host name `{raw}`"));
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return Err(format!("invalid host name `{raw}`"));
    }
    if host.split('.').any(|label| {
        label.is_empty() || label.len() > 63 || label.starts_with('-') || label.ends_with('-')
    }) {
        return Err(format!("invalid host name `{raw}`"));
    }
    if host.parse::<std::net::IpAddr>().is_ok() {
        return Err(format!(
            "`{raw}` is an IP address; transparent mode only redirects DNS host names"
        ));
    }
    Ok(host)
}

/// The allow/skip decision for one connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostPolicy {
    hosts: Vec<Host>,
    pinned: Vec<Host>,
}

impl HostPolicy {
    /// Build a policy from user-supplied host lists.
    ///
    /// Duplicate hosts are removed. A host that is both allowed and pinned is
    /// rejected instead of silently doing one or the other: that usually means
    /// a typo in a script, and guessing could intercept an app that pins
    /// certificates.
    pub fn new(hosts: &[String], pinned: &[String]) -> Result<Self, String> {
        let mut allowed = Vec::new();
        for host in hosts {
            let host = normalize_host(host)?;
            if !allowed.contains(&host) {
                allowed.push(host);
            }
        }
        let mut skipped = Vec::new();
        for host in pinned {
            let host = normalize_host(host)?;
            if !skipped.contains(&host) {
                skipped.push(host);
            }
        }
        if allowed.is_empty() {
            return Err("transparent mode needs at least one host".to_string());
        }
        for host in &allowed {
            if skipped.contains(host) {
                return Err(format!(
                    "host `{host}` is both intercepted and pinned/skipped; remove it from one list"
                ));
            }
        }
        allowed.sort();
        skipped.sort();
        Ok(Self {
            hosts: allowed,
            pinned: skipped,
        })
    }

    /// Hosts that are redirected and intercepted, excluding pinned hosts.
    pub fn hosts(&self) -> &[Host] {
        &self.hosts
    }

    /// Hosts that are deliberately left alone because their apps pin
    /// certificates or the user asked to skip them.
    pub fn pinned(&self) -> &[Host] {
        &self.pinned
    }

    /// Whether a host is part of the allow-list.
    pub fn is_allowed(&self, host: &str) -> bool {
        match normalize_host(host) {
            Ok(host) => self.hosts.contains(&host),
            Err(_) => false,
        }
    }

    /// Whether a host is explicitly skipped.
    pub fn is_pinned(&self, host: &str) -> bool {
        match normalize_host(host) {
            Ok(host) => self.pinned.contains(&host),
            Err(_) => false,
        }
    }

    /// The single decision used by the TLS listener: intercept only listed,
    /// non-pinned hosts.
    pub fn should_intercept(&self, host: &str) -> bool {
        self.is_allowed(host) && !self.is_pinned(host)
    }

    /// The https upstream for an intercepted host.
    pub fn upstream_for(&self, host: &str) -> Option<String> {
        let host = normalize_host(host).ok()?;
        self.should_intercept(&host)
            .then(|| format!("https://{host}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn normalises_case_port_and_trailing_dot() {
        assert_eq!(
            normalize_host(" API.OpenAI.com:443 ").unwrap(),
            "api.openai.com"
        );
        assert_eq!(normalize_host("api.openai.com.").unwrap(), "api.openai.com");
        assert_eq!(normalize_host("localhost").unwrap(), "localhost");
    }

    #[test]
    fn rejects_paths_ips_and_malformed_names() {
        for bad in [
            "",
            "https://api.openai.com",
            "api.openai.com/v1",
            "127.0.0.1",
            "::1",
            "bad host",
            "-bad.example",
            "bad-.example",
            "a..b",
            ".hidden.example",
        ] {
            assert!(normalize_host(bad).is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn policy_only_intercepts_listed_non_pinned_hosts() {
        let policy = HostPolicy::new(
            &strings(&["api.openai.com", "api.anthropic.com"]),
            &strings(&["api.anthropic.com"]),
        )
        .unwrap_err();
        assert!(policy.contains("both"));

        let policy = HostPolicy::new(
            &strings(&["api.openai.com", "api.openai.com"]),
            &strings(&["api2.cursor.sh"]),
        )
        .unwrap();
        assert_eq!(policy.hosts(), ["api.openai.com"]);
        assert!(policy.should_intercept("API.OPENAI.COM:443"));
        assert!(!policy.should_intercept("api.anthropic.com"));
        assert!(!policy.should_intercept("unlisted.example"));
        assert!(policy.is_pinned("api2.cursor.sh"));
        assert_eq!(
            policy.upstream_for("api.openai.com").as_deref(),
            Some("https://api.openai.com")
        );
        assert_eq!(policy.upstream_for("api2.cursor.sh"), None);
    }

    #[test]
    fn default_policy_never_intercepts_pinned_hosts() {
        let policy = HostPolicy::new(&strings(DEFAULT_HOSTS), &strings(DEFAULT_PINNED)).unwrap();
        assert!(policy.should_intercept("api.openai.com"));
        assert!(policy.should_intercept("api.anthropic.com"));
        for host in DEFAULT_PINNED {
            assert!(!policy.should_intercept(host), "{host} must be skipped");
        }
    }
}
