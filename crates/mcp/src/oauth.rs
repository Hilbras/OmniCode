//! OAuth token storage for remote MCP servers (spec 0030b).
//!
//! The interactive flow lives in [`crate::oauth_flow`]. This module holds the
//! persisted OAuth entries (keyed by canonical server URL), atomic 0600 store
//! IO, token-state helpers and the legacy simple `TokenStore` shim.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

/// Stored token bundle for a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenBundle {
    pub access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// Unix seconds when the access token expires.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_type: Option<String>,
}

/// Legacy simple token store (`oauth/<server>.json`, 0600).
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct TokenStore {
    #[serde(default)]
    pub tokens: BTreeMap<String, TokenBundle>,
}

impl TokenStore {
    pub fn read(path: &Path) -> crate::Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        Ok(serde_json::from_slice(&std::fs::read(path)?)?)
    }

    pub fn write(&self, path: &Path) -> crate::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(self)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    pub fn get(&self, server: &str) -> Option<&TokenBundle> {
        self.tokens.get(server)
    }

    pub fn set(&mut self, server: &str, token: TokenBundle) {
        self.tokens.insert(server.to_string(), token);
    }

    /// Whether the token is expired at `now_unix` (60 s skew).
    pub fn is_expired(token: &TokenBundle, now_unix: i64) -> bool {
        token.expires_at.is_some_and(|e| e <= now_unix + 60)
    }
}

/// Canonical store key for a server URL (fragment removed).
pub fn canonical_server_key(server_url: &str) -> crate::Result<String> {
    let mut url = omnicode_egress::Url::parse(server_url.trim())
        .map_err(|error| crate::McpError::OAuth(format!("invalid server URL: {error}")))?;
    url.set_fragment(None);
    Ok(url.to_string())
}

/// Default OAuth store path: `<home>/oauth/mcp.json` where `<home>` comes
/// from `OMNICODE_HOME` or `$HOME/.omnicode`.
pub fn default_oauth_store_path() -> PathBuf {
    let home = std::env::var_os("OMNICODE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".omnicode"))
        })
        .unwrap_or_else(|| PathBuf::from(".omnicode"));
    home.join("oauth").join("mcp.json")
}

/// One persisted OAuth entry for a remote MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OAuthEntry {
    #[serde(default)]
    pub server_url: String,
    #[serde(default)]
    pub resource: Option<String>,
    #[serde(default)]
    pub issuer: Option<String>,
    #[serde(default)]
    pub authorization_endpoint: Option<String>,
    #[serde(default)]
    pub token_endpoint: String,
    #[serde(default)]
    pub registration_endpoint: Option<String>,
    #[serde(default)]
    pub revocation_endpoint: Option<String>,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: Option<String>,
    #[serde(default)]
    pub redirect_uri: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub token: Option<TokenBundle>,
    #[serde(default)]
    pub updated_at: i64,
}

/// OAuth status surfaced to callers/UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OAuthStatus {
    pub has_tokens: bool,
    pub has_refresh_token: bool,
    pub expired: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
}

/// File-backed OAuth entries keyed by canonical server URL.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OAuthStore {
    #[serde(default = "store_version")]
    pub version: u32,
    #[serde(default)]
    pub entries: BTreeMap<String, OAuthEntry>,
}

fn store_version() -> u32 {
    1
}

impl OAuthStore {
    pub fn read(path: &Path) -> crate::Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(crate::McpError::Io(error)),
        };
        let mut store: Self = serde_json::from_str(&text)?;
        if store.version == 0 {
            store.version = 1;
        }
        Ok(store)
    }

    /// Atomically write the store (mode 0600, directory 0700).
    pub fn write(&self, path: &Path) -> crate::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
            restrict_dir(parent);
        }
        let text = serde_json::to_vec_pretty(self)?;
        let tmp = path.with_file_name(format!(
            ".{}.tmp.{}.{}",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("store"),
            std::process::id(),
            next_sequence()
        ));
        let result = write_private(&tmp, &text).and_then(|()| std::fs::rename(&tmp, path));
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result.map_err(crate::McpError::Io)
    }

    pub fn get(&self, server_url: &str) -> Option<&OAuthEntry> {
        let key = canonical_server_key(server_url).ok()?;
        self.entries.get(&key)
    }

    pub fn set(&mut self, server_url: &str, entry: OAuthEntry) -> crate::Result<()> {
        let key = canonical_server_key(server_url)?;
        self.entries.insert(key, entry);
        Ok(())
    }

    pub fn remove(&mut self, server_url: &str) -> crate::Result<()> {
        let key = canonical_server_key(server_url)?;
        self.entries.remove(&key);
        Ok(())
    }

    /// Token state for one server URL; no token material is included.
    pub fn status(&self, server_url: &str, now_unix: i64) -> OAuthStatus {
        let Some(entry) = self.get(server_url) else {
            return OAuthStatus::default();
        };
        let Some(token) = &entry.token else {
            return OAuthStatus {
                client_id: Some(entry.client_id.clone()).filter(|id| !id.is_empty()),
                ..Default::default()
            };
        };
        let expired = TokenStore::is_expired(token, now_unix);
        OAuthStatus {
            has_tokens: !token.access_token.trim().is_empty(),
            has_refresh_token: token
                .refresh_token
                .as_deref()
                .is_some_and(|token| !token.trim().is_empty()),
            expired,
            expires_at: token.expires_at,
            client_id: Some(entry.client_id.clone()).filter(|id| !id.is_empty()),
        }
    }
}

/// Read OAuth token status for `server_url` from `store_path`.
pub fn oauth_status(
    store_path: &Path,
    server_url: &str,
    now_unix: i64,
) -> crate::Result<OAuthStatus> {
    Ok(OAuthStore::read(store_path)?.status(server_url, now_unix))
}

fn next_sequence() -> u64 {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    SEQ.fetch_add(1, Ordering::Relaxed)
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn restrict_dir(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
}
