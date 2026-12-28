//! Session-scoped file-read cache (spec 0021a).
//!
//! Tracks the on-disk snapshot (`mtime`, size, BLAKE3 hash) of every file the
//! agent successfully read or wrote. Write/Edit require a prior read for
//! existing files and reject a file that changed on disk since that read.
//! The cache is shared through the SDK session handle (and cloned into
//! `ToolContext`/`AgentConfig`), never persisted across process restarts: a
//! reopened session fails closed and requires a fresh Read.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

pub const FILE_NOT_READ: &str = "FILE_NOT_READ";
pub const FILE_CHANGED_SINCE_READ: &str = "FILE_CHANGED_SINCE_READ";
pub const FILE_READ_EVICTED: &str = "FILE_READ_EVICTED";

/// Snapshot of one file at read/write time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStamp {
    /// Modification time in nanoseconds since the Unix epoch.
    pub mtime_ns: u64,
    pub size: u64,
    /// BLAKE3 hex digest of the raw file bytes.
    pub hash: String,
}

impl FileStamp {
    /// Compute the current on-disk stamp for `path` (None when not a file).
    pub fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        let mtime_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        Some(Self {
            mtime_ns,
            size: bytes.len() as u64,
            hash: blake3::hash(&bytes).to_hex().to_string(),
        })
    }

    /// Build a stamp from metadata captured before a read plus the bytes read.
    pub fn from_parts(mtime_ns: u64, bytes: &[u8]) -> Self {
        Self {
            mtime_ns,
            size: bytes.len() as u64,
            hash: blake3::hash(bytes).to_hex().to_string(),
        }
    }
}

#[derive(Default)]
struct Inner {
    stamps: HashMap<PathBuf, FileStamp>,
    evicted: HashSet<PathBuf>,
}

/// Per-session read cache with read-before-write and stale-file checks.
#[derive(Default)]
pub struct FileReadCache {
    inner: Mutex<Inner>,
}

impl FileReadCache {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Record a successful read/write with the snapshot the agent actually saw.
    pub fn record_snapshot(&self, path: &Path, stamp: FileStamp) {
        let key = canonical_key(path);
        let mut inner = self.lock();
        inner.stamps.insert(key.clone(), stamp);
        inner.evicted.remove(&key);
    }

    /// Record the current on-disk snapshot of `path` (no-op if it is not a file).
    pub fn record(&self, path: &Path) {
        if let Some(stamp) = FileStamp::of(path) {
            self.record_snapshot(path, stamp);
        }
    }

    /// Mark a read whose result left the context: the next write must re-read.
    pub fn disarm(&self, path: &Path) {
        let key = canonical_key(path);
        self.lock().evicted.insert(key);
    }

    /// Verify that `path` may be written. Missing/non-file paths are exempt
    /// (new-file creation). `require_read` rejects existing files never read.
    pub fn verify(&self, path: &Path, require_read: bool) -> Result<(), String> {
        let key = canonical_key(path);
        let display = path.display();
        let recorded = {
            let inner = self.lock();
            if inner.evicted.contains(&key) {
                return Err(format!(
                    "{FILE_READ_EVICTED}: {display} was read earlier but that result is no longer \
                     in your context. Read it again before writing."
                ));
            }
            match inner.stamps.get(&key) {
                Some(stamp) => stamp.clone(),
                None => {
                    if require_read && path.is_file() {
                        return Err(format!(
                            "{FILE_NOT_READ}: {display} exists but was not read. \
                             Read it before overwriting."
                        ));
                    }
                    return Ok(());
                }
            }
        };
        if !path.is_file() {
            return Ok(());
        }
        let current = match FileStamp::of(path) {
            Some(stamp) => stamp,
            None => return Ok(()),
        };
        if current == recorded {
            Ok(())
        } else {
            Err(format!(
                "{FILE_CHANGED_SINCE_READ}: {display} changed on disk after it was read. \
                 Read it again before writing."
            ))
        }
    }

    /// Serializable snapshot of recorded stamps (replay-safe seeding).
    pub fn export(&self) -> BTreeMap<String, FileStamp> {
        self.lock()
            .stamps
            .iter()
            .filter_map(|(p, s)| p.to_str().map(|k| (k.to_string(), s.clone())))
            .collect()
    }

    /// Restore stamps from [`FileReadCache::export`] (replay-safe seeding).
    pub fn import(&self, entries: BTreeMap<String, FileStamp>) {
        let mut inner = self.lock();
        for (path, stamp) in entries {
            inner.stamps.insert(PathBuf::from(path), stamp);
        }
    }
}

fn canonical_key(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| {
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir().unwrap_or_default().join(path)
        };
        crate::path_policy::normalize_lexical(&absolute)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_verifies_detects_stale_and_eviction() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "one").unwrap();
        let cache = FileReadCache::new();
        assert!(
            cache
                .verify(&path, true)
                .unwrap_err()
                .contains(FILE_NOT_READ)
        );
        assert!(cache.verify(&dir.path().join("new.txt"), true).is_ok());
        cache.record(&path);
        cache.verify(&path, true).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        std::fs::write(&path, "changed!").unwrap();
        assert!(
            cache
                .verify(&path, true)
                .unwrap_err()
                .contains(FILE_CHANGED_SINCE_READ)
        );
        cache.record(&path);
        cache.disarm(&path);
        assert!(
            cache
                .verify(&path, true)
                .unwrap_err()
                .contains(FILE_READ_EVICTED)
        );
        cache.record(&path);
        let exported = cache.export();
        let restored = FileReadCache::new();
        restored.import(exported);
        restored.verify(&path, true).unwrap();
    }
}
