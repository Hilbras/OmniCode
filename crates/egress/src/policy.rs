//! Egress policy: scheme, credential-in-URL, and private-network checks.
//!
//! Every hop (initial URL and each redirect target) is validated. Loopback and
//! private targets are refused unless `allow_private_network` is set (tests,
//! local dev endpoints). Redirects are followed manually by the client so each
//! hop goes through the same check.

use std::net::IpAddr;

use reqwest::Url;
use reqwest::header::HeaderMap;
use tokio::net::lookup_host;

/// Egress error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EgressError {
    #[error("invalid url: {0}")]
    InvalidUrl(String),
    #[error("url scheme must be https (or http for local/dev): {0}")]
    BadScheme(String),
    #[error("url must not embed credentials: {0}")]
    CredentialsInUrl(String),
    #[error("url has no host: {0}")]
    NoHost(String),
    #[error("private network target {0} is not allowed")]
    PrivateNetwork(String),
    #[error("host {0} could not be resolved")]
    Unresolved(String),
    #[error("too many redirects ({0})")]
    TooManyRedirects(usize),
    #[error("response body exceeds limit of {limit} bytes")]
    BodyTooLarge { limit: usize },
    #[error("stream stalled: no progress for {timeout_ms} ms")]
    StreamStalled { timeout_ms: u64 },
    #[error("http error: {0}")]
    Http(String),
    #[error("request failed: {0}")]
    Request(String),
    #[error("host {0} is not allowed by the egress broker allowlist")]
    HostNotAllowed(String),
    #[error("broker error: {0}")]
    Broker(String),
}

/// Egress policy knobs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EgressPolicy {
    /// Allow loopback/private targets and plain `http` (tests, local dev endpoints).
    pub allow_private_network: bool,
    /// Maximum response body bytes read into memory.
    pub max_response_bytes: usize,
    /// Maximum redirects followed.
    pub max_redirects: usize,
}

impl Default for EgressPolicy {
    fn default() -> Self {
        Self {
            allow_private_network: false,
            max_response_bytes: 8 * 1024 * 1024,
            max_redirects: 5,
        }
    }
}

impl EgressPolicy {
    /// Strict default: https only, no private networks.
    pub fn strict() -> Self {
        Self::default()
    }

    /// Local/dev policy: allows private targets and http (still blocks bad schemes).
    pub fn local() -> Self {
        Self {
            allow_private_network: true,
            ..Self::default()
        }
    }

    /// Validate one URL (initial or redirect hop).
    pub async fn check_url(&self, url: &Url) -> Result<(), EgressError> {
        if !url.username().is_empty() || url.password().is_some() {
            return Err(EgressError::CredentialsInUrl(url.to_string()));
        }
        let scheme = url.scheme();
        let is_https = scheme == "https";
        if !is_https && !(self.allow_private_network && scheme == "http") {
            return Err(EgressError::BadScheme(url.to_string()));
        }
        let Some(host) = url.host_str() else {
            return Err(EgressError::NoHost(url.to_string()));
        };
        if host.is_empty() {
            return Err(EgressError::NoHost(url.to_string()));
        }
        if self.allow_private_network {
            return Ok(());
        }
        let port = url.port_or_known_default().unwrap_or(443);
        // `host_str()` brackets IPv6 literals ("[::1]"); strip them for parsing.
        let bare = host
            .strip_prefix('[')
            .and_then(|h| h.strip_suffix(']'))
            .unwrap_or(host);
        if let Ok(ip) = bare.parse::<IpAddr>() {
            if is_private_ip(ip) {
                return Err(EgressError::PrivateNetwork(host.to_string()));
            }
            return Ok(());
        }
        if is_localhost_name(bare) {
            return Err(EgressError::PrivateNetwork(host.to_string()));
        }
        let addrs: Vec<IpAddr> = lookup_host((host, port))
            .await
            .map_err(|_| EgressError::Unresolved(host.to_string()))?
            .map(|a| a.ip())
            .collect();
        if addrs.is_empty() {
            return Err(EgressError::Unresolved(host.to_string()));
        }
        for ip in addrs {
            if is_private_ip(ip) {
                return Err(EgressError::PrivateNetwork(format!("{host} -> {ip}")));
            }
        }
        Ok(())
    }

    /// Validate a URL string.
    pub async fn check(&self, raw: &str) -> Result<Url, EgressError> {
        let url = Url::parse(raw).map_err(|e| EgressError::InvalidUrl(format!("{raw}: {e}")))?;
        self.check_url(&url).await?;
        Ok(url)
    }
}

/// Is a resolved IP private/loopback/link-local/CGNAT/unspecified?
/// IPv4-mapped (`::ffff:a.b.c.d`) and IPv4-compatible (`::a.b.c.d`) IPv6
/// forms are evaluated with the IPv4 rules.
pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private_v4(v4);
            }
            let s = v6.segments();
            // IPv4-compatible address (not :: and not ::1).
            if s[0..6] == [0; 6] && (s[6] != 0 || s[7] > 1) {
                let v4 = std::net::Ipv4Addr::new(
                    (s[6] >> 8) as u8,
                    s[6] as u8,
                    (s[7] >> 8) as u8,
                    s[7] as u8,
                );
                return is_private_v4(v4);
            }
            // NAT64 (64:ff9b::/96 and 64:ff9b:1::/48), 6to4 (2002::/16),
            // Teredo (2001::/32), multicast (ff00::/8) and site-local
            // (fec0::/10) can reach internal IPv4/6 targets.
            (s[0] == 0x0064 && s[1] == 0xff9b)
                || s[0] == 0x2002
                || (s[0] == 0x2001 && s[1] == 0x0000)
                || (s[0] & 0xff00) == 0xff00
                || (s[0] & 0xffc0) == 0xfec0
                || v6.is_loopback()
                || v6.is_unspecified()
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
        }
    }
}

fn is_private_v4(v4: std::net::Ipv4Addr) -> bool {
    let first = v4.octets()[0];
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || first == 0
        || first >= 224
        || first == 100 && (64..=127).contains(&v4.octets()[1])
        || first == 169 && v4.octets()[1] == 254
}

fn is_localhost_name(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    h == "localhost" || h == "localhost.localdomain" || h == "0.0.0.0" || h.ends_with(".localhost")
}

/// Header set helper: case-insensitive replace.
pub fn set_header(headers: &mut HeaderMap, name: &str, value: &str) -> Result<(), EgressError> {
    let key = reqwest::header::HeaderName::from_bytes(name.as_bytes())
        .map_err(|e| EgressError::Request(format!("bad header name {name}: {e}")))?;
    let val = reqwest::header::HeaderValue::from_str(value)
        .map_err(|e| EgressError::Request(format!("bad header value for {name}: {e}")))?;
    headers.insert(key, val);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn strict_blocks_insecure_and_private() {
        let p = EgressPolicy::strict();
        assert!(p.check("ftp://example.com").await.is_err());
        assert!(p.check("http://example.com").await.is_err());
        assert!(p.check("https://localhost/x").await.is_err());
        assert!(p.check("https://127.0.0.1/x").await.is_err());
        assert!(p.check("https://[::1]/x").await.is_err());
        assert!(p.check("https://10.0.0.5/x").await.is_err());
        assert!(p.check("https://user:pass@example.com/x").await.is_err());
    }

    #[tokio::test]
    async fn local_allows_http_and_loopback_only() {
        let p = EgressPolicy::local();
        assert!(p.check("http://127.0.0.1:8080/v1").await.is_ok());
        assert!(p.check("http://localhost:9/x").await.is_ok());
        assert!(p.check("ftp://127.0.0.1/x").await.is_err());
    }

    #[tokio::test]
    async fn ipv4_mapped_ipv6_literals_are_private() {
        let p = EgressPolicy::strict();
        assert!(p.check("https://[::ffff:127.0.0.1]/x").await.is_err());
        assert!(p.check("https://[::ffff:10.0.0.1]/x").await.is_err());
        assert!(p.check("https://[::ffff:169.254.169.254]/x").await.is_err());
        assert!(p.check("https://[::1]/x").await.is_err());
        assert!(p.check("https://[2001:4860:4860::8888]/x").await.is_ok());
    }

    #[test]
    fn is_private_ip_table() {
        use std::net::IpAddr;
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert!(is_private_ip(ip("::ffff:127.0.0.1")));
        assert!(is_private_ip(ip("::ffff:10.0.0.1")));
        assert!(is_private_ip(ip("::ffff:169.254.169.254")));
        assert!(is_private_ip(ip("::ffff:7f00:1")));
        assert!(is_private_ip(ip("fc00::1")));
        assert!(is_private_ip(ip("::1")));
        assert!(!is_private_ip(ip("2001:db8::1")));
        assert!(!is_private_ip(ip("2001:4860:4860::8888")));
    }
}
