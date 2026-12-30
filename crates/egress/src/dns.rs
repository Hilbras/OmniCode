//! DNS pinning for the local egress broker.
//!
//! A host is resolved once, every resolved address is checked against the
//! private-network policy, and the result is cached for the broker's lifetime
//! so a second resolution (DNS rebinding) cannot move a connection to a
//! different address. The resolver is an injectable abstraction (the default
//! uses the OS resolver; a hickory-dns implementation can plug in without
//! changing broker code).

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::{Arc, Mutex};

use crate::policy::{EgressError, is_private_ip};

/// Hostname → address resolver used by [`DnsPinner`].
pub trait HostResolver: Send + Sync {
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<IpAddr>, EgressError>;
}

/// Default resolver: the operating system resolver via `ToSocketAddrs`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemResolver;

impl HostResolver for SystemResolver {
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<IpAddr>, EgressError> {
        let addrs = (host, port)
            .to_socket_addrs()
            .map_err(|_| EgressError::Unresolved(host.to_string()))?;
        let mut ips = Vec::new();
        for addr in addrs {
            if !ips.contains(&addr.ip()) {
                ips.push(addr.ip());
            }
        }
        if ips.is_empty() {
            Err(EgressError::Unresolved(host.to_string()))
        } else {
            Ok(ips)
        }
    }
}

/// Normalize a host for allowlist and pin-cache keys: trim, strip IPv6
/// brackets, drop a trailing dot and lowercase.
pub fn normalize_host(host: &str) -> String {
    let trimmed = host.trim();
    let bare = trimmed
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(trimmed);
    bare.trim_end_matches('.').to_ascii_lowercase()
}

/// Resolves each host once, rejects private addresses unless allowed, and
/// returns pinned socket addresses.
pub struct DnsPinner {
    allow_private_network: bool,
    resolver: Arc<dyn HostResolver>,
    cache: Mutex<HashMap<String, Vec<IpAddr>>>,
}

impl DnsPinner {
    pub fn new(allow_private_network: bool) -> Self {
        Self::with_resolver(allow_private_network, Arc::new(SystemResolver))
    }

    pub fn with_resolver(allow_private_network: bool, resolver: Arc<dyn HostResolver>) -> Self {
        Self {
            allow_private_network,
            resolver,
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Resolve (or use the cached pin for) `host` and return socket addresses
    /// in resolved order. Literal IP hosts skip DNS and use the same private
    /// address policy.
    pub fn pin(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, EgressError> {
        let normalized = normalize_host(host);
        if normalized.is_empty() {
            return Err(EgressError::NoHost(host.to_string()));
        }
        let ips = if let Ok(ip) = normalized.parse::<IpAddr>() {
            vec![ip]
        } else {
            let cached = self
                .cache
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&normalized)
                .cloned();
            match cached {
                Some(ips) => ips,
                None => {
                    let resolved = self.resolver.resolve(&normalized, port)?;
                    let mut unique: Vec<IpAddr> = Vec::new();
                    for ip in resolved {
                        if !unique.contains(&ip) {
                            unique.push(ip);
                        }
                    }
                    if unique.is_empty() {
                        return Err(EgressError::Unresolved(normalized));
                    }
                    self.cache
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(normalized.clone(), unique.clone());
                    unique
                }
            }
        };
        if !self.allow_private_network {
            for ip in &ips {
                if is_private_ip(*ip) {
                    return Err(EgressError::PrivateNetwork(format!("{normalized} -> {ip}")));
                }
            }
        }
        Ok(ips
            .into_iter()
            .map(|ip| SocketAddr::new(ip, port))
            .collect())
    }

    /// Cached pinned addresses for a host, if already resolved.
    pub fn cached(&self, host: &str) -> Option<Vec<IpAddr>> {
        let normalized = normalize_host(host);
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&normalized)
            .cloned()
    }

    /// Drop all pinned entries (used by tests or an explicit policy change).
    pub fn clear(&self) {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    pub fn allow_private_network(&self) -> bool {
        self.allow_private_network
    }
}
