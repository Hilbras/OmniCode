//! Credential store: API keys in `<home>/credentials.json` (mode 0600).
//!
//! Resolution order for provider keys: configured environment variables first
//! (each may hold a comma/newline separated list), then the local credential
//! store (single string or ordered string array). Keys never leave the egress
//! layer except through resolved provider configs.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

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

    fn read_values(&self) -> Map<String, Value> {
        let Ok(text) = std::fs::read_to_string(&self.path) else {
            return Map::new();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn write_values(&self, map: &Map<String, Value>) -> Result<(), EgressError> {
        if let Some(parent) = self.path.parent() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                std::fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(parent)
                    .map_err(|e| EgressError::Http(format!("credentials dir: {e}")))?;
            }
            #[cfg(not(unix))]
            std::fs::create_dir_all(parent)
                .map_err(|e| EgressError::Http(format!("credentials dir: {e}")))?;
        }
        let text = serde_json::to_vec_pretty(map)
            .map_err(|e| EgressError::Http(format!("credentials encode: {e}")))?;
        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temp = parent.join(format!(
            ".credentials.json.tmp-{}-{nanos}",
            std::process::id()
        ));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let write = (|| -> std::io::Result<()> {
            use std::io::Write as _;
            let mut file = options.open(&temp)?;
            file.write_all(&text)?;
            file.sync_data()?;
            drop(file);
            std::fs::rename(&temp, &self.path)?;
            Ok(())
        })();
        if let Err(error) = write {
            let _ = std::fs::remove_file(&temp);
            return Err(EgressError::Http(format!("credentials write: {error}")));
        }
        Ok(())
    }

    /// Fetch the first stored key for a provider id.
    pub fn get(&self, provider_id: &str) -> Option<String> {
        self.get_keys(provider_id).into_iter().next()
    }

    /// Fetch all stored keys for a provider id in stored order.
    pub fn get_keys(&self, provider_id: &str) -> Vec<String> {
        let map = self.read_values();
        match map.get(provider_id) {
            Some(Value::String(value)) => nonblank(value)
                .map(|key| vec![key.to_string()])
                .unwrap_or_default(),
            Some(Value::Array(values)) => {
                let mut out: Vec<String> = Vec::new();
                for value in values {
                    if let Some(key) = value.as_str().and_then(nonblank)
                        && !out.iter().any(|existing| existing == key)
                    {
                        out.push(key.to_string());
                    }
                }
                out
            }
            _ => Vec::new(),
        }
    }

    /// Store (or replace) the single key for a provider id.
    pub fn set(&self, provider_id: &str, key: &str) -> Result<(), EgressError> {
        match nonblank(key) {
            Some(key) => self.set_keys(provider_id, &[key.to_string()]),
            None => self.remove(provider_id),
        }
    }

    /// Store (or replace) an ordered pool of keys for a provider id.
    pub fn set_keys(&self, provider_id: &str, keys: &[String]) -> Result<(), EgressError> {
        let cleaned = dedupe_keys(keys.iter().filter_map(|k| nonblank(k)));
        let mut map = self.read_values();
        match cleaned.len() {
            0 => {
                map.remove(provider_id);
            }
            1 => {
                map.insert(provider_id.to_string(), Value::String(cleaned[0].clone()));
            }
            _ => {
                map.insert(
                    provider_id.to_string(),
                    Value::Array(cleaned.into_iter().map(Value::String).collect()),
                );
            }
        }
        self.write_values(&map)
    }

    /// Remove every stored key for a provider id.
    pub fn remove(&self, provider_id: &str) -> Result<(), EgressError> {
        let mut map = self.read_values();
        map.remove(provider_id);
        self.write_values(&map)
    }
}

fn nonblank(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn dedupe_keys<'a>(keys: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for key in keys {
        if !out.iter().any(|existing| existing == key) {
            out.push(key.to_string());
        }
    }
    out
}

/// Resolve every provider key in preference order: each listed env variable
/// (values may hold a comma/newline separated list), then the local store.
pub fn resolve_api_keys(
    provider_id: &str,
    api_key_envs: &[String],
    home: Option<&Path>,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for env_name in api_key_envs {
        let env_name = env_name.trim();
        if env_name.is_empty() {
            continue;
        }
        let Ok(raw) = std::env::var(env_name) else {
            continue;
        };
        for part in raw.split([',', '\n']) {
            if let Some(key) = nonblank(part)
                && !out.iter().any(|existing| existing == key)
            {
                out.push(key.to_string());
            }
        }
    }
    if let Some(home) = home {
        for key in CredentialStore::new(home).get_keys(provider_id) {
            if !out.contains(&key) {
                out.push(key);
            }
        }
    }
    out
}

/// Resolve the first provider API key: env var first, then the credential store.
pub fn resolve_api_key(
    provider_id: &str,
    api_key_env: Option<&str>,
    home: Option<&Path>,
) -> Option<String> {
    let envs: Vec<String> = api_key_env
        .map(|env| vec![env.to_string()])
        .unwrap_or_default();
    resolve_api_keys(provider_id, &envs, home)
        .into_iter()
        .next()
}

/// Redact every known key value from a message before logging/returning it.
pub fn redact_keys(text: &str, keys: &[String]) -> String {
    let mut out = text.to_string();
    for key in keys {
        let trimmed = key.trim();
        if trimmed.len() >= 4 && out.contains(trimmed) {
            out = out.replace(trimmed, "[redacted]");
        }
    }
    out
}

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

    #[test]
    fn stores_ordered_key_arrays_and_reads_legacy_strings() {
        let dir = tempfile::tempdir().unwrap();
        let store = CredentialStore::new(dir.path());
        store
            .set_keys("p", &[" k1 ".into(), "k2".into(), "k1".into(), "".into()])
            .unwrap();
        assert_eq!(store.get_keys("p"), vec!["k1", "k2"]);
        assert_eq!(store.get("p").as_deref(), Some("k1"));
        // Legacy single-string shape remains readable.
        std::fs::write(store.path(), r#"{"legacy":"sk-old"}"#).unwrap();
        assert_eq!(store.get_keys("legacy"), vec!["sk-old"]);
        assert!(store.get_keys("missing").is_empty());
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
    fn env_var_wins_over_store_and_env_lists_expand() {
        let dir = tempfile::tempdir().unwrap();
        let store = CredentialStore::new(dir.path());
        store
            .set_keys("p", &["from-store-1".into(), "from-store-2".into()])
            .unwrap();
        // SAFETY: unique env var names in this test process.
        unsafe {
            std::env::set_var("OMNICODE_TEST_PROVIDER_KEY", "from-env");
            std::env::set_var("OMNICODE_TEST_PROVIDER_KEYS", "env-1, env-2\nenv-1");
        }
        let key = resolve_api_key("p", Some("OMNICODE_TEST_PROVIDER_KEY"), Some(dir.path()));
        assert_eq!(key.as_deref(), Some("from-env"));
        let key = resolve_api_key("p", Some("OMNICODE_TEST_UNSET_KEY"), Some(dir.path()));
        assert_eq!(key.as_deref(), Some("from-store-1"));
        let keys = resolve_api_keys(
            "p",
            &[
                "OMNICODE_TEST_PROVIDER_KEYS".into(),
                "OMNICODE_TEST_PROVIDER_KEYS".into(),
            ],
            Some(dir.path()),
        );
        assert_eq!(keys, vec!["env-1", "env-2", "from-store-1", "from-store-2"]);
    }

    #[test]
    fn redaction_removes_every_key_occurrence() {
        let text = "failed key sk-secret-1 and sk-secret-2";
        let redacted = redact_keys(text, &["sk-secret-1".into(), "sk-secret-2".into()]);
        assert_eq!(redacted, "failed key [redacted] and [redacted]");
        assert!(!redacted.contains("sk-secret"));
    }
}
