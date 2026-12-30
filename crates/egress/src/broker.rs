//! Local egress broker: a per-run, token-authenticated loopback forward proxy
//! that enforces a host allowlist, injects credentials server-side, and pins
//! DNS resolutions (spec 0031c).
//!
//! - Plain HTTP proxy requests (`GET http://host/path`) are validated against
//!   `allowed_hosts`, resolved/pinned once, and forwarded with matching
//!   `BrokerCredential` headers injected (client `Proxy-Authorization` never
//!   reaches upstream).
//! - HTTPS uses `CONNECT host:port`: the proxy enforces the allowlist and DNS
//!   pinning, then tunnels bytes without terminating TLS (credentials are not
//!   injected into encrypted tunnels).
//! - The proxy URL carries a random per-run token (`http://omnicode:<hex>@...`);
//!   all other requests receive `407 Proxy Authentication Required`.

use std::fmt;
use std::time::Duration;

use crate::dns::normalize_host;
use crate::policy::EgressError;

pub const DEFAULT_MAX_BODY_BYTES: usize = 8 * 1024 * 1024;
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub const DEFAULT_IDLE_TIMEOUT: Option<Duration> = Some(Duration::from_secs(300));

/// One server-side credential injection rule (values are never printed).
#[derive(Clone, PartialEq, Eq)]
pub struct BrokerCredential {
    pub host: String,
    pub header: String,
    pub value: String,
}

impl BrokerCredential {
    pub fn new(
        host: impl Into<String>,
        header: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        Self {
            host: host.into(),
            header: header.into(),
            value: value.into(),
        }
    }
}

impl fmt::Debug for BrokerCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BrokerCredential")
            .field("host", &self.host)
            .field("header", &self.header)
            .field("value", &"<redacted>")
            .finish()
    }
}

/// Broker configuration (credentials are redacted in `Debug`).
#[derive(Clone)]
pub struct BrokerConfig {
    /// Allowed destination hosts (exact, case-insensitive, or `*.suffix`).
    pub allowed_hosts: Vec<String>,
    /// Credentials injected for matching hosts on forwarded HTTP requests.
    pub credentials: Vec<BrokerCredential>,
    /// Allow private/loopback upstream resolution (tests/local endpoints).
    pub allow_private_network: bool,
    /// Maximum request body forwarded.
    pub max_body_bytes: usize,
    /// Upstream connect timeout.
    pub connect_timeout: Duration,
    /// Stop an idle detached broker after this long with no connections.
    pub idle_timeout: Option<Duration>,
}

impl fmt::Debug for BrokerConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BrokerConfig")
            .field("allowed_hosts", &self.allowed_hosts)
            .field("credentials", &self.credentials)
            .field("allow_private_network", &self.allow_private_network)
            .field("max_body_bytes", &self.max_body_bytes)
            .field("connect_timeout", &self.connect_timeout)
            .field("idle_timeout", &self.idle_timeout)
            .finish()
    }
}

impl BrokerConfig {
    pub fn new(allowed_hosts: Vec<String>) -> Self {
        Self {
            allowed_hosts,
            credentials: Vec::new(),
            allow_private_network: false,
            max_body_bytes: DEFAULT_MAX_BODY_BYTES,
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
        }
    }

    /// Local/test policy: allows loopback/private upstream targets.
    pub fn local(allowed_hosts: Vec<String>) -> Self {
        Self {
            allow_private_network: true,
            ..Self::new(allowed_hosts)
        }
    }

    pub fn with_credential(mut self, credential: BrokerCredential) -> Self {
        self.credentials.push(credential);
        self
    }

    pub fn with_allow_private_network(mut self, allow: bool) -> Self {
        self.allow_private_network = allow;
        self
    }

    pub fn with_max_body_bytes(mut self, max: usize) -> Self {
        self.max_body_bytes = max;
        self
    }

    pub fn with_connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    pub fn with_idle_timeout(mut self, timeout: Option<Duration>) -> Self {
        self.idle_timeout = timeout;
        self
    }

    /// Test helper: validate without starting a broker.
    pub fn validate_for_test(self) -> Result<(), EgressError> {
        self.validate_and_normalize().map(|_| ())
    }

    /// Validate and normalize the configuration.
    pub(crate) fn validate_and_normalize(mut self) -> Result<Self, EgressError> {
        if self.allowed_hosts.is_empty() {
            return Err(EgressError::Broker(
                "allowed_hosts must contain at least one host".into(),
            ));
        }
        let mut hosts = Vec::new();
        for raw in &self.allowed_hosts {
            let normalized = normalize_host(raw);
            if normalized.is_empty()
                || normalized
                    .chars()
                    .any(|c| c.is_whitespace() || c.is_control() || c == '/' || c == '@')
            {
                return Err(EgressError::Broker(format!(
                    "invalid allowed host in broker config: {raw}"
                )));
            }
            if !hosts.contains(&normalized) {
                hosts.push(normalized);
            }
        }
        self.allowed_hosts = hosts;
        for credential in &mut self.credentials {
            let host = normalize_host(&credential.host);
            if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
                return Err(EgressError::Broker("invalid credential host".into()));
            }
            credential.host = host;
            if !valid_header_name(&credential.header) {
                return Err(EgressError::Broker(format!(
                    "invalid credential header name: {}",
                    credential.header
                )));
            }
            if credential
                .value
                .chars()
                .any(|c| c == '\r' || c == '\n' || c == '\0')
            {
                return Err(EgressError::Broker(
                    "credential value must not contain CR/LF/NUL".into(),
                ));
            }
        }
        if self.max_body_bytes == 0 {
            return Err(EgressError::Broker(
                "max_body_bytes must be positive".into(),
            ));
        }
        Ok(self)
    }
}

pub(crate) fn valid_header_name(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'-' | b'_'
                        | b'.'
                        | b'!'
                        | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'^'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

/// Exact / case-insensitive / `*.suffix` host allowlist match.
pub fn host_allowed(allowed_hosts: &[String], host: &str) -> bool {
    let host = normalize_host(host);
    if host.is_empty() {
        return false;
    }
    allowed_hosts.iter().any(|pattern| {
        let pattern = normalize_host(pattern);
        if pattern == "*" {
            return true;
        }
        if let Some(suffix) = pattern.strip_prefix("*.") {
            return !suffix.is_empty()
                && host.len() > suffix.len() + 1
                && host.ends_with(suffix)
                && host.as_bytes()[host.len() - suffix.len() - 1] == b'.';
        }
        host == pattern
    })
}

/// Exact old refusal copy used when a command cannot be confined to hosts.
/// Mirrors `omnicode_sandbox::host_restriction_denial_message` (leaf crates do
/// not depend on each other).
pub fn host_restriction_denial_copy(allowed_hosts: &[String]) -> String {
    format!(
        "Command not run: the exec policy restricts this command to network host(s) {}, and the \
         runtime cannot yet confine a process's network to specific hosts. Run the command \
         yourself, or remove the `hosts` field from the exec-policy rule if unrestricted network \
         access is acceptable.",
        allowed_hosts.join(", ")
    )
}

/// Environment variables copied into a proxied child command (minimal set;
/// anything secret-bearing is dropped because only this whitelist is kept).
pub const SAFE_CHILD_ENV_KEYS: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TERM",
    "TMPDIR",
    "TMP",
    "TEMP",
    "PWD",
    "TZ",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "LC_MESSAGES",
    "XDG_RUNTIME_DIR",
];

/// Filter base env to the safe whitelist and add proxy variables.
pub fn child_env_with_proxy(
    base: &[(String, String)],
    proxy_env: &[(String, String)],
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (key, value) in base {
        let allowed = SAFE_CHILD_ENV_KEYS.contains(&key.as_str())
            || (key.starts_with("LC_")
                && key[3..]
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_'));
        if !allowed || proxy_env.iter().any(|(pk, _)| pk.eq_ignore_ascii_case(key)) {
            continue;
        }
        out.push((key.clone(), value.clone()));
    }
    out.extend(proxy_env.iter().cloned());
    out
}
