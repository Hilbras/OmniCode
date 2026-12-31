//! `[daemon]` configuration: local daemon transports, admission limits and
//! exact host/origin allowlists.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const DEFAULT_DAEMON_HOST: &str = "127.0.0.1";
pub const DEFAULT_DAEMON_PORT: u16 = 0;
pub const DEFAULT_MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
pub const DEFAULT_RATE_LIMIT_PER_SECOND: u32 = 50;
pub const DEFAULT_RATE_LIMIT_BURST: u32 = 100;

/// `[daemon]` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct DaemonSection {
    /// Bind host for the loopback HTTP listener (`127.0.0.1` by default).
    pub host: String,
    /// Bind port (`0` = ephemeral).
    pub port: u16,
    /// Unix domain socket path (default `<home>/daemon.sock`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub socket: Option<String>,
    /// Extra exact `Host` header values (with port) accepted by admission.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_hosts: Vec<String>,
    /// Extra exact `Origin` values accepted by admission/CORS.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_origins: Vec<String>,
    /// Maximum request body size in bytes.
    pub max_body_bytes: usize,
    /// Sustained request rate per credential key (0 = disabled).
    pub rate_limit_per_second: u32,
    /// Token-bucket burst size (0 = disabled).
    pub rate_limit_burst: u32,
    /// Enable the `/api/v1/debug/*` routes (off by default; also
    /// `OMNICODE_DAEMON_DEBUG=1`). They expose raw store state, so they are
    /// admin-only even when enabled.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub debug: bool,
}

impl Default for DaemonSection {
    fn default() -> Self {
        Self {
            host: DEFAULT_DAEMON_HOST.to_string(),
            port: DEFAULT_DAEMON_PORT,
            socket: None,
            allowed_hosts: Vec::new(),
            allowed_origins: Vec::new(),
            max_body_bytes: DEFAULT_MAX_BODY_BYTES,
            rate_limit_per_second: DEFAULT_RATE_LIMIT_PER_SECOND,
            rate_limit_burst: DEFAULT_RATE_LIMIT_BURST,
            debug: false,
        }
    }
}

impl DaemonSection {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Incremental layer merge: non-default fields from a higher layer win.
    pub fn merge_from(&mut self, other: &DaemonSection) {
        if other.host != DEFAULT_DAEMON_HOST {
            self.host = other.host.clone();
        }
        if other.port != DEFAULT_DAEMON_PORT {
            self.port = other.port;
        }
        if other.socket.is_some() {
            self.socket = other.socket.clone();
        }
        if !other.allowed_hosts.is_empty() {
            self.allowed_hosts = other.allowed_hosts.clone();
        }
        if !other.allowed_origins.is_empty() {
            self.allowed_origins = other.allowed_origins.clone();
        }
        if other.max_body_bytes != DEFAULT_MAX_BODY_BYTES {
            self.max_body_bytes = other.max_body_bytes;
        }
        if other.rate_limit_per_second != DEFAULT_RATE_LIMIT_PER_SECOND {
            self.rate_limit_per_second = other.rate_limit_per_second;
        }
        if other.rate_limit_burst != DEFAULT_RATE_LIMIT_BURST {
            self.rate_limit_burst = other.rate_limit_burst;
        }
        if other.debug {
            self.debug = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_parse_and_reject_unknown_keys() {
        let defaults = DaemonSection::default();
        assert!(defaults.is_default());
        assert_eq!(defaults.host, "127.0.0.1");
        assert_eq!(defaults.port, 0);
        assert_eq!(defaults.max_body_bytes, DEFAULT_MAX_BODY_BYTES);
        let parsed: DaemonSection = toml::from_str(
            "port = 4040\nmax_body_bytes = 1024\nrate_limit_per_second = 2\nrate_limit_burst = 2\nallowed_origins = [\"http://127.0.0.1:4040\"]\n",
        )
        .unwrap();
        assert_eq!(parsed.port, 4040);
        assert_eq!(parsed.max_body_bytes, 1024);
        assert_eq!(parsed.rate_limit_per_second, 2);
        assert_eq!(parsed.rate_limit_burst, 2);
        assert_eq!(parsed.allowed_origins.len(), 1);
        assert!(!parsed.is_default());
        assert!(toml::from_str::<DaemonSection>("bogus = true\n").is_err());
    }

    #[test]
    fn layer_merge_and_config_roundtrip() {
        let mut base = DaemonSection::default();
        let higher: DaemonSection = toml::from_str("port = 9000\nhost = \"0.0.0.0\"\n").unwrap();
        base.merge_from(&higher);
        assert_eq!(base.port, 9000);
        assert_eq!(base.host, "0.0.0.0");
        let mut cfg = crate::parse_toml("[daemon]\nport = 7777\n").unwrap();
        assert_eq!(cfg.daemon.port, 7777);
        let text = toml::to_string(&cfg).unwrap();
        assert!(text.contains("[daemon]"), "{text}");
        cfg.daemon = DaemonSection::default();
        let text = toml::to_string(&cfg).unwrap();
        assert!(!text.contains("[daemon]"), "{text}");
    }
}
