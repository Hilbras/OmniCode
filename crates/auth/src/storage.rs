//! File-based OAuth token storage (`<home>/credentials/<name>.json`).
//!
//! Files are written atomically (temp file → fsync → rename) with mode 0600;
//! the credentials directory is tightened to 0700. A missing or corrupt file
//! reads as "no token stored" (callers treat that as unauthenticated); other
//! IO failures surface as typed errors.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::AuthError;

/// A persisted OAuth token bundle (snake_case wire format to match the server).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenInfo {
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    /// Unix seconds when `access_token` expires.
    #[serde(default)]
    pub expires_at: i64,
    #[serde(default)]
    pub scope: String,
    #[serde(default = "default_token_type")]
    pub token_type: String,
    #[serde(default)]
    pub expires_in: u64,
}

fn default_token_type() -> String {
    "Bearer".to_string()
}

impl TokenInfo {
    pub fn is_usable(&self) -> bool {
        !self.access_token.trim().is_empty()
    }
}

/// Token store rooted at `<home>/credentials` (or an explicit directory).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenStorage {
    dir: PathBuf,
}

impl TokenStorage {
    pub fn new(home: impl AsRef<Path>) -> Self {
        Self {
            dir: home.as_ref().join("credentials"),
        }
    }

    pub fn with_dir(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn path_for(&self, name: &str) -> Result<PathBuf, AuthError> {
        validate_name(name)?;
        Ok(self.dir.join(format!("{name}.json")))
    }

    pub fn load(&self, name: &str) -> Result<Option<TokenInfo>, AuthError> {
        let path = self.path_for(name)?;
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(AuthError::Storage(format!("{}: {err}", path.display()))),
        };
        // Corrupt or wrong-shape JSON is treated as "no token stored".
        let Ok(token) = serde_json::from_str::<TokenInfo>(&text) else {
            return Ok(None);
        };
        if !token.is_usable() {
            return Ok(None);
        }
        Ok(Some(token))
    }

    pub fn save(&self, name: &str, token: &TokenInfo) -> Result<(), AuthError> {
        let target = self.path_for(name)?;
        ensure_dir(&self.dir)?;
        let text = serde_json::to_vec_pretty(token)
            .map_err(|err| AuthError::Storage(format!("token encode: {err}")))?;
        let tmp = self.dir.join(format!(
            ".{name}.tmp.{}.{}",
            std::process::id(),
            next_sequence()
        ));
        let write_result = write_private(&tmp, &text);
        if let Err(err) = write_result {
            let _ = std::fs::remove_file(&tmp);
            return Err(err);
        }
        if let Err(err) = std::fs::rename(&tmp, &target) {
            let _ = std::fs::remove_file(&tmp);
            return Err(AuthError::Storage(format!("{}: {err}", target.display())));
        }
        Ok(())
    }

    pub fn remove(&self, name: &str) -> Result<(), AuthError> {
        let path = self.path_for(name)?;
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(AuthError::Storage(format!("{}: {err}", path.display()))),
        }
    }

    pub fn list(&self) -> Result<Vec<String>, AuthError> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => {
                return Err(AuthError::Storage(format!("{}: {err}", self.dir.display())));
            }
        };
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().to_string();
                name.strip_suffix(".json").map(str::to_string)
            })
            .filter(|name| !name.starts_with('.'))
            .collect();
        names.sort();
        Ok(names)
    }
}

fn next_sequence() -> u64 {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    SEQ.fetch_add(1, Ordering::Relaxed)
}

/// Reject empty, traversal, hidden and separator-containing token names.
fn validate_name(name: &str) -> Result<(), AuthError> {
    if name.is_empty()
        || name.starts_with('.')
        || name.contains('/')
        || name.contains('\\')
        || name.contains('\0')
    {
        return Err(AuthError::InvalidTokenName(name.to_string()));
    }
    Ok(())
}

fn ensure_dir(dir: &Path) -> Result<(), AuthError> {
    std::fs::create_dir_all(dir)
        .map_err(|err| AuthError::Storage(format!("{}: {err}", dir.display())))?;
    restrict_dir(dir);
    Ok(())
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), AuthError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|err| AuthError::Storage(format!("{}: {err}", path.display())))?;
    file.write_all(bytes)
        .map_err(|err| AuthError::Storage(format!("{}: {err}", path.display())))?;
    file.sync_all()
        .map_err(|err| AuthError::Storage(format!("{}: {err}", path.display())))?;
    restrict_file(path);
    Ok(())
}

#[cfg(unix)]
fn restrict_file(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn restrict_file(_path: &Path) {}

#[cfg(unix)]
fn restrict_dir(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
fn restrict_dir(_dir: &Path) {}
