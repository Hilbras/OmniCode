//! OmniCode history (spec 0023a): content-addressed file snapshots before and
//! after mutating tool calls, bounded diffs, turn restore, retention pruning,
//! store locking and an optional git-checkpoint backend.
//!
//! Layout:
//! ```text
//! <session_dir>/history/turns.jsonl   append-only turn records (JSON lines)
//! <home>/blobs/<blake3>              shared kernel blob CAS
//! ```
//!
//! The history crate is pure storage/logic; the SDK wires snapshots to tools
//! through the `HistoryPort` seam.

use std::path::Path;

pub mod diff;
pub mod git_checkpoint;
pub mod identity;
pub mod limits;
pub mod recorder;
pub mod restore;
pub mod retention;
pub mod snapshot;

pub use diff::{diff_text, render_file_diff, turn_diff};
pub use git_checkpoint::{GitCheckpoint, GitCheckpointStore};
pub use identity::{
    DirIdentity, StoreIdentity, StoreLock, orphan_prunable, prune_orphan_stores, read_identity,
    record_identity,
};
pub use limits::{
    DEFAULT_RETENTION_TURNS, MAX_DIFF_CHARS, MAX_SNAPSHOT_BYTES, MAX_TURN_FILES, RetentionPolicy,
};
pub use recorder::TurnRecorder;
pub use restore::{
    RestoreArgs, RestoreFileOutcome, RestoreOutcome, RestoreReport, parse_restore_args,
    restore_turn,
};
pub use retention::prune_records;
pub use snapshot::{
    Captured, FileEntry, FileOp, HistoryStatus, HistoryStore, MaintenanceReport, TurnRecord,
    capture_path, normalize_path,
};

/// Typed history errors (no panics on IO, corruption or missing snapshots).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HistoryError {
    #[error("io: {0}")]
    Io(String),
    #[error("json: {0}")]
    Json(String),
    #[error("history store is locked: {0}")]
    Locked(String),
    #[error("turn {turn} is not recorded")]
    MissingTurn { turn: u64 },
    #[error("no restorable file-history turns are recorded")]
    NoTurns,
    #[error("missing snapshot for {path} in turn {turn}")]
    MissingSnapshot { turn: u64, path: String },
    #[error("file drifted since turn {turn}: {path} (expected {expected:?}, found {actual:?})")]
    Drift {
        turn: u64,
        path: String,
        expected: Option<String>,
        actual: Option<String>,
    },
    #[error("snapshot too large: {path} ({size} bytes, limit {limit})")]
    SnapshotTooLarge { path: String, size: u64, limit: u64 },
    #[error("invalid path: {0}")]
    InvalidPath(String),
    #[error("git checkpoint failed: {0}")]
    Git(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
}

impl From<std::io::Error> for HistoryError {
    fn from(error: std::io::Error) -> Self {
        HistoryError::Io(error.to_string())
    }
}

impl From<serde_json::Error> for HistoryError {
    fn from(error: serde_json::Error) -> Self {
        HistoryError::Json(error.to_string())
    }
}

impl From<omnicode_kernel::KernelError> for HistoryError {
    fn from(error: omnicode_kernel::KernelError) -> Self {
        match error {
            omnicode_kernel::KernelError::Io(e) => HistoryError::Io(e.to_string()),
            omnicode_kernel::KernelError::Json(e) => HistoryError::Json(e.to_string()),
            other => HistoryError::Io(other.to_string()),
        }
    }
}

pub type Result<T> = std::result::Result<T, HistoryError>;

/// Canonicalize `path` relative to `cwd` as far as it exists, without
/// requiring the path itself to exist.
pub fn canonicalize_lenient(path: &Path, cwd: &Path) -> std::path::PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    };
    if let Ok(canon) = std::fs::canonicalize(&absolute) {
        return canon;
    }
    let normalized = lexical(&absolute);
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cursor = normalized.as_path();
    while let Some(parent) = cursor.parent() {
        if let Some(name) = cursor.file_name() {
            tail.push(name.to_os_string());
        }
        if let Ok(canon) = std::fs::canonicalize(parent) {
            let mut out = canon;
            for part in tail.iter().rev() {
                out.push(part);
            }
            return lexical(&out);
        }
        cursor = parent;
    }
    normalized
}

fn lexical(path: &Path) -> std::path::PathBuf {
    use std::path::Component;
    let mut out = std::path::PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() && !path.is_absolute() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        std::path::PathBuf::from(".")
    } else {
        out
    }
}
