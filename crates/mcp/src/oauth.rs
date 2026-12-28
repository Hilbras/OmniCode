//! OAuth token store skeleton for remote MCP servers.
//! Full discovery/DCR/PKCE/browser flow lands with the daemon (M2).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Stored token bundle for a server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TokenBundle {
    pub access_token: String,
    pub refresh_token: Option<String>,
    /// Unix seconds when the access token expires.
    pub expires_at: Option<i64>,
    pub scope: Option<String>,
}

/// File-backed token store (`oauth/<server>.json`, 0600).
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
