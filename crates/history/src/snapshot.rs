//! Content-addressed file snapshots, turn records and `history/turns.jsonl`
//! storage (spec 0023a).

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use omnicode_kernel::cas::BlobStore;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::limits::RetentionPolicy;
use crate::{HistoryError, Result, canonicalize_lenient, retention};

/// Kind of file change in one turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum FileOp {
    Added,
    Modified,
    Deleted,
}

impl FileOp {
    pub fn as_str(self) -> &'static str {
        match self {
            FileOp::Added => "added",
            FileOp::Modified => "modified",
            FileOp::Deleted => "deleted",
        }
    }
}

/// One changed file in a turn: pre-image and post-image BLAKE3 hashes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileEntry {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_hash: Option<String>,
    pub op: FileOp,
}

impl FileEntry {
    pub fn from_hashes(
        path: String,
        before_hash: Option<String>,
        after_hash: Option<String>,
    ) -> Option<Self> {
        if before_hash == after_hash {
            return None;
        }
        let op = match (before_hash.is_some(), after_hash.is_some()) {
            (false, true) => FileOp::Added,
            (true, false) => FileOp::Deleted,
            _ => FileOp::Modified,
        };
        Some(Self {
            path,
            before_hash,
            after_hash,
            op,
        })
    }
}

/// One `history/turns.jsonl` record: `{turn_seq, files:[...]}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TurnRecord {
    pub turn_seq: u64,
    #[serde(default)]
    pub files: Vec<FileEntry>,
}

/// Store statistics for maintenance/host surfaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, JsonSchema)]
pub struct HistoryStatus {
    pub turns: usize,
    pub files: usize,
    /// Bytes of referenced blobs that exist in the CAS.
    pub bytes: u64,
    pub oldest_turn: Option<u64>,
    pub newest_turn: Option<u64>,
}

/// What a maintenance run changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MaintenanceReport {
    pub pruned_turns: usize,
    pub cleaned_temp_files: usize,
}

/// One captured side of a file at a point in time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Captured {
    Missing,
    Content(String),
    Oversize(u64),
}

impl Captured {
    pub(crate) fn hash(&self) -> Option<&str> {
        match self {
            Captured::Content(hash) => Some(hash),
            Captured::Missing | Captured::Oversize(_) => None,
        }
    }

    pub(crate) fn is_oversize(&self) -> bool {
        matches!(self, Captured::Oversize(_))
    }
}

/// Normalize a raw path to a stable absolute string (canonical if it exists,
/// lenient canonical parent + lexical tail otherwise).
pub fn normalize_path(path: &Path, cwd: &Path) -> String {
    canonicalize_lenient(path, cwd)
        .to_string_lossy()
        .into_owned()
}

/// Snapshot one file into the blob CAS. Missing files are `Captured::Missing`;
/// files over `max_bytes` are `Captured::Oversize` and never stored.
pub fn capture_path(blobs: &BlobStore, path: &Path, max_bytes: u64) -> Result<Captured> {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Captured::Missing);
        }
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_file() {
        return Err(HistoryError::InvalidPath(format!(
            "{} is not a regular file",
            path.display()
        )));
    }
    if metadata.len() > max_bytes {
        return Ok(Captured::Oversize(metadata.len()));
    }
    let bytes = std::fs::read(path)?;
    if bytes.len() as u64 > max_bytes {
        return Ok(Captured::Oversize(bytes.len() as u64));
    }
    let hash = blobs.put(&bytes)?;
    Ok(Captured::Content(hash))
}

/// Per-session file history rooted at `<session>/history/turns.jsonl`, sharing
/// the home's kernel blob CAS at `<home>/blobs`.
#[derive(Debug, Clone)]
pub struct HistoryStore {
    root: PathBuf,
    blobs_root: PathBuf,
}

impl HistoryStore {
    pub fn new(root: impl Into<PathBuf>, blobs_root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            blobs_root: blobs_root.into(),
        }
    }

    /// Store for a session under an OmniCode home directory.
    pub fn for_session(home: &Path, session_id: &str) -> Self {
        Self::new(
            home.join("sessions").join(session_id).join("history"),
            home.join("blobs"),
        )
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn blobs_root(&self) -> &Path {
        &self.blobs_root
    }

    pub fn blobs(&self) -> BlobStore {
        BlobStore::new(&self.blobs_root)
    }

    pub fn turns_path(&self) -> PathBuf {
        self.root.join("turns.jsonl")
    }

    /// Read all turn records in file order. Missing file yields an empty list;
    /// malformed lines are typed errors, never panics.
    pub fn read_turns(&self) -> Result<Vec<TurnRecord>> {
        let path = self.turns_path();
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let mut out = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            out.push(serde_json::from_str::<TurnRecord>(line)?);
        }
        Ok(out)
    }

    /// Append one turn record (filtering empty file lists). Returns `false`
    /// when there was nothing to record.
    pub fn append_turn(&self, record: TurnRecord) -> Result<bool> {
        if record.files.is_empty() {
            return Ok(false);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&self.root)?;
        }
        #[cfg(not(unix))]
        std::fs::create_dir_all(&self.root)?;
        let mut options = std::fs::OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(self.turns_path())?;
        let line = serde_json::to_string(&record)?;
        file.write_all(line.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_data()?;
        Ok(true)
    }

    /// Append a turn and prune oldest records per `policy`.
    pub fn append_turn_with_policy(
        &self,
        record: TurnRecord,
        policy: RetentionPolicy,
    ) -> Result<Option<TurnRecord>> {
        if !self.append_turn(record.clone())? {
            return Ok(None);
        }
        retention::prune_store(self, policy)?;
        Ok(Some(record))
    }

    /// Atomically rewrite the turns file (used by retention/maintenance).
    pub fn rewrite_turns(&self, records: &[TurnRecord]) -> Result<()> {
        std::fs::create_dir_all(&self.root)?;
        let tmp = self.root.join(format!(
            ".tmp-turns-{}-{}",
            std::process::id(),
            omnicode_kernel::now_ms()
        ));
        let mut text = String::new();
        for record in records {
            text.push_str(&serde_json::to_string(record)?);
            text.push('\n');
        }
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, self.turns_path())?;
        Ok(())
    }

    pub fn latest_turn(&self) -> Result<Option<TurnRecord>> {
        Ok(self.read_turns()?.into_iter().last())
    }

    pub fn turn(&self, turn_seq: u64) -> Result<Option<TurnRecord>> {
        Ok(self
            .read_turns()?
            .into_iter()
            .rev()
            .find(|record| record.turn_seq == turn_seq))
    }

    /// Acquire the store maintenance lock (one writer at a time).
    pub fn lock(&self) -> Result<crate::identity::StoreLock> {
        crate::identity::StoreLock::acquire(&self.root)
    }

    pub fn status(&self) -> Result<HistoryStatus> {
        let turns = self.read_turns()?;
        let mut hashes: BTreeSet<String> = BTreeSet::new();
        let mut files = 0usize;
        let mut oldest = None;
        let mut newest = None;
        for record in &turns {
            files += record.files.len();
            oldest = Some(oldest.map_or(record.turn_seq, |v: u64| v.min(record.turn_seq)));
            newest = Some(newest.map_or(record.turn_seq, |v: u64| v.max(record.turn_seq)));
            for file in &record.files {
                if let Some(hash) = &file.before_hash {
                    hashes.insert(hash.clone());
                }
                if let Some(hash) = &file.after_hash {
                    hashes.insert(hash.clone());
                }
            }
        }
        let blobs = self.blobs();
        let mut bytes = 0u64;
        for hash in &hashes {
            if let Ok(metadata) = std::fs::metadata(blobs.path_for(hash)) {
                bytes = bytes.saturating_add(metadata.len());
            }
        }
        Ok(HistoryStatus {
            turns: turns.len(),
            files,
            bytes,
            oldest_turn: oldest,
            newest_turn: newest,
        })
    }

    /// Prune old turns and remove stale temporary files. Acquires the store
    /// lock; fails with `Locked` when another maintenance run is active.
    pub fn maintenance(&self, policy: RetentionPolicy) -> Result<MaintenanceReport> {
        let _lock = self.lock()?;
        let pruned_turns = retention::prune_store(self, policy)?;
        let mut cleaned_temp_files = 0usize;
        if let Ok(entries) = std::fs::read_dir(&self.root) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if name.to_string_lossy().starts_with(".tmp")
                    && std::fs::remove_file(entry.path()).is_ok()
                {
                    cleaned_temp_files += 1;
                }
            }
        }
        Ok(MaintenanceReport {
            pruned_turns,
            cleaned_temp_files,
        })
    }
}
