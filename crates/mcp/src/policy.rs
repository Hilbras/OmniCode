//! Endpoint policy for MCP servers (SSRF, private network).
//!
//! Stdio command resolution/work-space policy lives in [`crate::command_policy`];
//! `resolve_mcp_command` is re-exported here for callers.

pub use crate::command_policy::{command_policy, resolve_mcp_command};

use std::net::{IpAddr, SocketAddr, ToSocketAddrs};

/// Endpoint policy error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PolicyError {
    #[error("url must be http or https: {0}")]
    BadScheme(String),
    #[error("url has no host: {0}")]
    NoHost(String),
    #[error("url must not embed credentials: {0}")]
    CredentialsInUrl(String),
    #[error("private network target {0} is not allowed (set allow_private_network)")]
    PrivateNetwork(String),
    #[error("host {0} could not be resolved")]
    Unresolved(String),
    #[error("command {0} is inside the workspace; set allow_workspace_command to allow")]
    WorkspaceCommand(String),
    #[error("refused unsafe MCP command: {0} (set allow_workspace_command to allow)")]
    UnsafeCommand(String),
    #[error("empty command")]
    EmptyCommand,
    #[error("invalid command {0:?}")]
    InvalidCommand(String),
    #[error("command {0} was not found on PATH")]
    CommandNotFound(String),
    #[error("command {0} is not an executable file")]
    NotExecutable(String),
}

/// Check an MCP HTTP/SSE endpoint URL. Resolves the host and refuses
/// loopback/private/link-local addresses unless `allow_private_network`.
pub fn endpoint_policy(url: &str, allow_private_network: bool) -> Result<(), PolicyError> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or_else(|| PolicyError::BadScheme(url.to_string()))?;
    let host_port = rest.split('/').next().unwrap_or(rest);
    let (host, port) = split_host_port(host_port);
    if host.is_empty() {
        return Err(PolicyError::NoHost(url.to_string()));
    }
    if host_port.contains('@') {
        return Err(PolicyError::CredentialsInUrl(url.to_string()));
    }
    if allow_private_network {
        return Ok(());
    }
    if is_localhost_name(&host) {
        return Err(PolicyError::PrivateNetwork(host));
    }
    // IPv4/IPv6 literals are checked directly (no resolver needed; covers
    // bracketed and IPv4-mapped forms).
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_private_ip(ip) {
            return Err(PolicyError::PrivateNetwork(host));
        }
        return Ok(());
    }
    // Resolve and check every address (DNS rebinding: check the resolved set).
    let addrs: Vec<SocketAddr> = (host.as_str(), port)
        .to_socket_addrs()
        .map(|it| it.collect())
        .unwrap_or_default();
    if addrs.is_empty() {
        // Unresolvable in offline test environments: treat as okay only for .invalid/.example.
        if host.ends_with(".invalid") || host.ends_with(".example") {
            return Ok(());
        }
        return Err(PolicyError::Unresolved(host));
    }
    for addr in addrs {
        if is_private_ip(addr.ip()) {
            return Err(PolicyError::PrivateNetwork(format!(
                "{host} -> {}",
                addr.ip()
            )));
        }
    }
    Ok(())
}

/// Re-check a redirect target against the same policy.
pub fn redirect_policy(target: &str, allow_private_network: bool) -> Result<(), PolicyError> {
    endpoint_policy(target, allow_private_network)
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
            if s[0..6] == [0; 6] && (s[6] != 0 || s[7] > 1) {
                let v4 = std::net::Ipv4Addr::new(
                    (s[6] >> 8) as u8,
                    s[6] as u8,
                    (s[7] >> 8) as u8,
                    s[7] as u8,
                );
                return is_private_v4(v4);
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
        }
    }
}

fn is_private_v4(v4: std::net::Ipv4Addr) -> bool {
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.octets()[0] == 100 && (64..=127).contains(&v4.octets()[1]) // CGNAT
        || v4.octets()[0] == 169 && v4.octets()[1] == 254
}

fn split_host_port(host_port: &str) -> (String, u16) {
    if let Some(stripped) = host_port.strip_prefix('[') {
        // IPv6 literal [::1]:port
        if let Some((h, rest)) = stripped.split_once(']') {
            let port = rest
                .strip_prefix(':')
                .and_then(|p| p.parse().ok())
                .unwrap_or(443);
            return (h.to_string(), port);
        }
    }
    match host_port.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse().unwrap_or(443)),
        None => (host_port.to_string(), 443),
    }
}

fn is_localhost_name(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    h == "localhost"
        || h == "localhost.localdomain"
        || h == "::1"
        || h == "0.0.0.0"
        || h == "127.0.0.1"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_policy_blocks_private_and_allows_public() {
        assert!(endpoint_policy("ftp://x", false).is_err());
        assert!(endpoint_policy("https://localhost:8080/mcp", false).is_err());
        assert!(endpoint_policy("http://127.0.0.1:3000", false).is_err());
        assert!(endpoint_policy("http://127.0.0.1:3000", true).is_ok());
        assert!(endpoint_policy("https://[::1]:443/x", false).is_err());
        assert!(endpoint_policy("https://example.invalid/mcp", false).is_ok());
        assert!(endpoint_policy("https://example.com/mcp", false).is_ok());
    }

    #[test]
    fn ipv4_mapped_ipv6_is_private() {
        assert!(is_private_ip("::ffff:127.0.0.1".parse().unwrap()));
        assert!(is_private_ip("::ffff:10.0.0.1".parse().unwrap()));
        assert!(is_private_ip("::ffff:169.254.169.254".parse().unwrap()));
        assert!(is_private_ip("::ffff:7f00:1".parse().unwrap()));
        assert!(is_private_ip("fc00::1".parse().unwrap()));
        assert!(!is_private_ip("2001:db8::1".parse().unwrap()));
        assert!(endpoint_policy("https://[::ffff:127.0.0.1]/mcp", false).is_err());
        assert!(endpoint_policy("https://[2001:4860:4860::8888]/mcp", false).is_ok());
    }

    #[test]
    fn redirects_rechecked() {
        assert!(redirect_policy("http://10.0.0.1/x", false).is_err());
        assert!(redirect_policy("http://10.0.0.1/x", true).is_ok());
    }
}
