//! Credential store: API keys in `<home>/credentials.json` (mode 0600).
//!
//! Resolution order for a provider key: the configured environment variable
//! first, then the local credential store. Keys never leave the egress layer.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::policy::EgressError;

/// File-backed credential store rooted at an OmniCode home directory.
#[derive(Debug, Clone)]
pub struct CredentialStore {
    path: PathBuf,
}

impl CredentialStore {
    /// Store at `<home>/credentials.json`.
    pub fn new(home: impl AsRef<Path>) -> Self {
        Self {
            path: home.as_ref().join("credentials.json"),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read_all(&self) -> BTreeMap<String, String> {
        let Ok(text) = std::fs::read_to_string(&self.path) else {
            return BTreeMap::new();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn write_all(&self, map: &BTreeMap<String, String>) -> Result<(), EgressError> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| EgressError::Http(format!("credentials dir: {e}")))?;
        }
        let text = serde_json::to_vec_pretty(map)
            .map_err(|e| EgressError::Http(format!("credentials encode: {e}")))?;
        std::fs::write(&self.path, text)
            .map_err(|e| EgressError::Http(format!("credentials write: {e}")))?;
        restrict_permissions(&self.path);
        Ok(())
    }

    /// Fetch the stored key for a provider id.
    pub fn get(&self, provider_id: &str) -> Option<String> {
        self.read_all()
            .get(provider_id)
            .filter(|k| !k.trim().is_empty())
            .cloned()
    }

    /// Store (or replace) the key for a provider id.
    pub fn set(&self, provider_id: &str, key: &str) -> Result<(), EgressError> {
        let mut map = self.read_all();
        let trimmed = key.trim();
        if trimmed.is_empty() {
            map.remove(provider_id);
        } else {
            map.insert(provider_id.to_string(), trimmed.to_string());
        }
        self.write_all(&map)
    }

    /// Remove the stored key for a provider id.
    pub fn remove(&self, provider_id: &str) -> Result<(), EgressError> {
        let mut map = self.read_all();
        map.remove(provider_id);
        self.write_all(&map)
    }
}

/// Resolve a provider API key: env var first, then the credential store.
pub fn resolve_api_key(
    provider_id: &str,
    api_key_env: Option<&str>,
    home: Option<&Path>,
) -> Option<String> {
    if let Some(env) = api_key_env
        && let Ok(value) = std::env::var(env)
        && !value.trim().is_empty()
    {
        return Some(value.trim().to_string());
    }
    home.and_then(|h| CredentialStore::new(h).get(provider_id))
}

#[cfg(unix)]
fn restrict_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_get_remove_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let store = CredentialStore::new(dir.path());
        assert!(store.get("anthropic").is_none());
        store.set("anthropic", "sk-test-123").unwrap();
        assert_eq!(store.get("anthropic").as_deref(), Some("sk-test-123"));
        store.set("anthropic", "sk-new").unwrap();
        assert_eq!(store.get("anthropic").as_deref(), Some("sk-new"));
        store.remove("anthropic").unwrap();
        assert!(store.get("anthropic").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn credential_file_is_user_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let store = CredentialStore::new(dir.path());
        store.set("p", "k").unwrap();
        let mode = std::fs::metadata(store.path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn env_var_wins_over_store() {
        let dir = tempfile::tempdir().unwrap();
        let store = CredentialStore::new(dir.path());
        store.set("p", "from-store").unwrap();
        // SAFETY: unique env var name in this test process.
        unsafe { std::env::set_var("OMNICODE_TEST_PROVIDER_KEY", "from-env") };
        let key = resolve_api_key("p", Some("OMNICODE_TEST_PROVIDER_KEY"), Some(dir.path()));
        assert_eq!(key.as_deref(), Some("from-env"));
        let key = resolve_api_key("p", Some("OMNICODE_TEST_UNSET_KEY"), Some(dir.path()));
        assert_eq!(key.as_deref(), Some("from-store"));
    }
}
