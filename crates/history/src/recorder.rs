//! Per-turn snapshot recorder: before/after capture and turn record append.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::limits::{MAX_SNAPSHOT_BYTES, MAX_TURN_FILES, RetentionPolicy};
use crate::snapshot::{Captured, FileEntry, HistoryStore, TurnRecord, capture_path};
use crate::{HistoryError, Result, canonicalize_lenient};

struct RecorderState {
    touched: BTreeMap<String, (PathBuf, Captured)>,
}

/// Per-turn snapshot recorder: `before_write` captures a path's pre-image
/// once per turn; `finish` captures final post-images and appends one
/// `TurnRecord` (deduping unchanged files and reusing the blob CAS).
pub struct TurnRecorder {
    store: HistoryStore,
    cwd: PathBuf,
    turn_seq: u64,
    max_bytes: u64,
    policy: RetentionPolicy,
    state: Mutex<RecorderState>,
}

impl TurnRecorder {
    pub fn new(store: HistoryStore, turn_seq: u64, cwd: impl Into<PathBuf>) -> Self {
        Self {
            store,
            cwd: cwd.into(),
            turn_seq,
            max_bytes: MAX_SNAPSHOT_BYTES,
            policy: RetentionPolicy::default(),
            state: Mutex::new(RecorderState {
                touched: BTreeMap::new(),
            }),
        }
    }

    pub fn with_limit(mut self, max_bytes: u64) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    pub fn with_policy(mut self, policy: RetentionPolicy) -> Self {
        self.policy = policy;
        self
    }

    pub fn turn_seq(&self) -> u64 {
        self.turn_seq
    }

    pub fn store(&self) -> &HistoryStore {
        &self.store
    }

    /// Capture the pre-image of `raw` (relative paths resolve against the
    /// recorder cwd). Calling it again for the same path in one turn is a
    /// no-op so the record keeps the turn's initial state.
    pub fn before_write(&self, raw: &str) -> Result<()> {
        if raw.trim().is_empty() {
            return Err(HistoryError::InvalidPath("empty history path".into()));
        }
        let path = canonicalize_lenient(Path::new(raw), &self.cwd);
        let key = path.to_string_lossy().into_owned();
        let mut state = self
            .state
            .lock()
            .map_err(|_| HistoryError::Io("history recorder lock poisoned".into()))?;
        if state.touched.contains_key(&key) {
            return Ok(());
        }
        let blobs = self.store.blobs();
        let captured = capture_path(&blobs, &path, self.max_bytes)?;
        state.touched.insert(key, (path, captured));
        Ok(())
    }

    /// Capture final post-images for every touched path, skip unchanged or
    /// oversize files, append the turn record and return it when non-empty.
    pub fn finish(&self) -> Result<Option<TurnRecord>> {
        let touched = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| HistoryError::Io("history recorder lock poisoned".into()))?;
            std::mem::take(&mut state.touched)
        };
        if touched.is_empty() {
            return Ok(None);
        }
        let blobs = self.store.blobs();
        let mut files = Vec::new();
        for (path_text, (path, before)) in touched {
            let after = capture_path(&blobs, &path, self.max_bytes)?;
            if before.is_oversize() || after.is_oversize() {
                continue;
            }
            let Some(entry) = FileEntry::from_hashes(
                path_text,
                before.hash().map(str::to_string),
                after.hash().map(str::to_string),
            ) else {
                continue;
            };
            files.push(entry);
            if files.len() >= MAX_TURN_FILES {
                break;
            }
        }
        let record = TurnRecord {
            turn_seq: self.turn_seq,
            files,
        };
        if record.files.is_empty() {
            return Ok(None);
        }
        self.store
            .append_turn_with_policy(record.clone(), self.policy)?;
        Ok(Some(record))
    }
}
