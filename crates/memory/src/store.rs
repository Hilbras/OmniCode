//! Durable memory store: versioned JSON, single-writer lock, atomic writes,
//! derived index, snapshot reads for read-only openers and JSON export.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::model::{MemoryRecord, MemoryStatus, Sensitivity};
use crate::trust::TrustLevel;
use crate::{MemoryError, limits};

/// One pre-image kept for history before a mutating operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryHistoryEntry {
    pub memory_id: String,
    pub at: i64,
    pub reason: String,
    pub record: MemoryRecord,
}

/// One index row derived from a record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryIndexEntry {
    pub id: String,
    pub scope_key: String,
    pub status: MemoryStatus,
    pub trust: TrustLevel,
    pub sensitivity: Sensitivity,
    pub updated_at: i64,
}

/// Persisted index (`index.json`), rebuildable from the store file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryIndex {
    pub version: u32,
    pub entries: Vec<MemoryIndexEntry>,
}

/// Portable JSON export of all records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryExport {
    pub version: u32,
    pub exported_at: i64,
    pub records: Vec<MemoryRecord>,
}

/// Result of re-checking file evidence across the store.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EvidenceRefreshReport {
    pub checked: usize,
    pub changed: usize,
    pub unverifiable: usize,
    pub updated_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct StoreFile {
    #[serde(default = "default_version")]
    pub(crate) version: u32,
    #[serde(default = "default_next_seq")]
    pub(crate) next_seq: u64,
    #[serde(default)]
    pub(crate) records: Vec<MemoryRecord>,
    #[serde(default)]
    pub(crate) history: Vec<MemoryHistoryEntry>,
}

fn default_version() -> u32 {
    limits::STORE_VERSION
}

fn default_next_seq() -> u64 {
    1
}

impl Default for StoreFile {
    fn default() -> Self {
        Self {
            version: limits::STORE_VERSION,
            next_seq: 1,
            records: Vec::new(),
            history: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LockRecord {
    version: u32,
    pid: u32,
    token: String,
    acquired_at: i64,
}

#[derive(Debug)]
struct LockGuard {
    path: PathBuf,
    token: String,
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        let Ok(text) = fs::read_to_string(&self.path) else {
            return;
        };
        let Ok(record) = serde_json::from_str::<LockRecord>(&text) else {
            return;
        };
        if record.token == self.token {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Single-writer memory store rooted at a directory.
#[derive(Debug)]
pub struct MemoryStore {
    dir: PathBuf,
    data: StoreFile,
    read_only: bool,
    lock: Option<LockGuard>,
    max_content_chars: usize,
}

impl MemoryStore {
    /// Open (or create) a store at `dir`. A second opener becomes read-only:
    /// reads work, writes return [`MemoryError::ReadOnly`].
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, MemoryError> {
        Self::open_with_limit(dir, limits::MAX_CONTENT_CHARS)
    }

    /// Open (or create) a store with an explicit content-length cap.
    pub fn open_with_limit(
        dir: impl AsRef<Path>,
        max_content_chars: usize,
    ) -> Result<Self, MemoryError> {
        let dir = dir.as_ref().to_path_buf();
        let max_content_chars = max_content_chars.max(1);
        let lock = try_acquire_lock(&dir)?;
        let read_only = lock.is_none();
        let data = load_store(&dir)?;
        if !read_only {
            let index = build_index(&data);
            let bytes = serde_json::to_vec_pretty(&index)?;
            atomic_write(&dir, limits::INDEX_FILE, &bytes)?;
        }
        Ok(Self {
            dir,
            data,
            read_only,
            lock,
            max_content_chars,
        })
    }

    /// Open `<home>/memory`.
    pub fn open_home(home: impl AsRef<Path>) -> Result<Self, MemoryError> {
        Self::open(home.as_ref().join(limits::MEMORY_DIR_NAME))
    }

    /// Open `<home>/memory` with an explicit content-length cap.
    pub fn open_home_with_limit(
        home: impl AsRef<Path>,
        max_content_chars: usize,
    ) -> Result<Self, MemoryError> {
        Self::open_with_limit(
            home.as_ref().join(limits::MEMORY_DIR_NAME),
            max_content_chars,
        )
    }

    /// Configured maximum memory content length in characters.
    pub fn max_content_chars(&self) -> usize {
        self.max_content_chars
    }

    /// Resolve `[memory] dir` against a home directory (`~/` expands to HOME;
    /// relative paths resolve under `home`). Empty/absent uses `<home>/memory`.
    pub fn resolve_dir(home: &Path, configured: Option<&str>) -> PathBuf {
        let Some(raw) = configured.map(str::trim).filter(|value| !value.is_empty()) else {
            return home.join(limits::MEMORY_DIR_NAME);
        };
        if raw == "~" {
            return home.to_path_buf();
        }
        if let Some(rest) = raw.strip_prefix("~/") {
            let base = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.to_path_buf());
            return base.join(rest);
        }
        let path = Path::new(raw);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            home.join(path)
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    pub fn is_writable(&self) -> bool {
        !self.read_only
    }

    /// Derived index of the current store state.
    pub fn index(&self) -> Result<MemoryIndex, MemoryError> {
        Ok(build_index(&self.snapshot()?))
    }

    /// Export all records as a portable JSON document.
    pub fn export(&self, now: i64) -> Result<MemoryExport, MemoryError> {
        let mut records = self.snapshot()?.records;
        records.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(MemoryExport {
            version: limits::STORE_VERSION,
            exported_at: now,
            records,
        })
    }

    /// Export all records as pretty-printed JSON.
    pub fn export_json(&self, now: i64) -> Result<String, MemoryError> {
        Ok(serde_json::to_string_pretty(&self.export(now)?)?)
    }

    pub(crate) fn ensure_writable(&self) -> Result<(), MemoryError> {
        if self.read_only {
            return Err(MemoryError::ReadOnly);
        }
        Ok(())
    }

    pub(crate) fn snapshot(&self) -> Result<StoreFile, MemoryError> {
        if self.read_only {
            load_store(&self.dir)
        } else {
            Ok(self.data.clone())
        }
    }

    pub(crate) fn commit(&mut self, next: StoreFile) -> Result<(), MemoryError> {
        self.ensure_writable()?;
        let bytes = serde_json::to_vec_pretty(&next)?;
        atomic_write(&self.dir, limits::STORE_FILE, &bytes)?;
        let index = build_index(&next);
        let index_bytes = serde_json::to_vec_pretty(&index)?;
        atomic_write(&self.dir, limits::INDEX_FILE, &index_bytes)?;
        self.data = next;
        Ok(())
    }

    /// Release the write lock early (also released on drop).
    pub fn close(self) {
        drop(self.lock);
    }
}

fn build_index(file: &StoreFile) -> MemoryIndex {
    let mut entries: Vec<MemoryIndexEntry> = file
        .records
        .iter()
        .map(|record| MemoryIndexEntry {
            id: record.id.clone(),
            scope_key: record.scope_key.clone(),
            status: record.status,
            trust: record.trust,
            sensitivity: record.sensitivity,
            updated_at: record.updated_at,
        })
        .collect();
    entries.sort_by(|a, b| a.id.cmp(&b.id));
    MemoryIndex {
        version: limits::INDEX_VERSION,
        entries,
    }
}

fn load_store(dir: &Path) -> Result<StoreFile, MemoryError> {
    let path = dir.join(limits::STORE_FILE);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(StoreFile::default()),
        Err(error) => return Err(error.into()),
    };
    let file: StoreFile = serde_json::from_str(&text)?;
    if file.version != limits::STORE_VERSION {
        return Err(MemoryError::UnsupportedVersion {
            found: file.version,
            supported: limits::STORE_VERSION,
        });
    }
    Ok(file)
}

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);
static LOCK_SEQ: AtomicU64 = AtomicU64::new(1);

fn atomic_write(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), MemoryError> {
    fs::create_dir_all(dir)?;
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".{name}.tmp-{}-{seq}", process::id()));
    let result = (|| -> Result<(), MemoryError> {
        let mut file = File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&tmp, dir.join(name))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn try_acquire_lock(dir: &Path) -> Result<Option<LockGuard>, MemoryError> {
    fs::create_dir_all(dir)?;
    let path = dir.join(limits::LOCK_FILE);
    for attempt in 0..2 {
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                let token = format!(
                    "{}-{}-{}",
                    process::id(),
                    system_now_ms(),
                    LOCK_SEQ.fetch_add(1, Ordering::Relaxed)
                );
                let record = LockRecord {
                    version: 1,
                    pid: process::id(),
                    token: token.clone(),
                    acquired_at: system_now_ms(),
                };
                let text = serde_json::to_string(&record)?;
                file.write_all(text.as_bytes())?;
                file.sync_all()?;
                return Ok(Some(LockGuard { path, token }));
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                if attempt == 0 && lock_is_stale(&path) {
                    let _ = fs::remove_file(&path);
                    continue;
                }
                return Ok(None);
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(None)
}

fn lock_is_stale(path: &Path) -> bool {
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    let Ok(record) = serde_json::from_str::<LockRecord>(&text) else {
        return false;
    };
    !pid_alive(record.pid)
}

#[cfg(target_os = "linux")]
fn pid_alive(pid: u32) -> bool {
    pid > 0 && Path::new("/proc").join(pid.to_string()).exists()
}

#[cfg(not(target_os = "linux"))]
fn pid_alive(pid: u32) -> bool {
    let _ = pid;
    true
}

fn system_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}
