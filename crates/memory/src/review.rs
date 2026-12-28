//! Deterministic write-approval / review queue (spec 0022b/0022c): pending
//! drafts wait in `<memory dir>/review-queue.json` until approved or rejected.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::consolidate::normalize_for_fingerprint;
use crate::model::{MemoryDraft, MemoryRecord};
use crate::store::MemoryStore;
use crate::{MemoryError, limits};

/// One draft waiting for approval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewItem {
    pub id: String,
    pub draft: MemoryDraft,
    pub reason: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ReviewFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default = "default_next_seq")]
    next_seq: u64,
    #[serde(default)]
    items: Vec<ReviewItem>,
}

fn default_version() -> u32 {
    limits::REVIEW_VERSION
}

fn default_next_seq() -> u64 {
    1
}

impl Default for ReviewFile {
    fn default() -> Self {
        Self {
            version: limits::REVIEW_VERSION,
            next_seq: 1,
            items: Vec::new(),
        }
    }
}

/// Pending-write queue rooted at a memory store directory.
#[derive(Debug, Clone)]
pub struct ReviewQueue {
    dir: PathBuf,
}

impl ReviewQueue {
    pub fn for_store(store: &MemoryStore) -> Self {
        Self {
            dir: store.dir().to_path_buf(),
        }
    }

    pub fn in_dir(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path(&self) -> PathBuf {
        self.dir.join(limits::REVIEW_FILE)
    }

    fn load(&self) -> Result<ReviewFile, MemoryError> {
        let text = match fs::read_to_string(self.path()) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(ReviewFile::default()),
            Err(error) => return Err(error.into()),
        };
        let file: ReviewFile = serde_json::from_str(&text)?;
        if file.version != limits::REVIEW_VERSION {
            return Err(MemoryError::UnsupportedVersion {
                found: file.version,
                supported: limits::REVIEW_VERSION,
            });
        }
        Ok(file)
    }

    fn save(&self, file: &ReviewFile) -> Result<(), MemoryError> {
        fs::create_dir_all(&self.dir)?;
        let bytes = serde_json::to_vec_pretty(file)?;
        let path = self.path();
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = self
            .dir
            .join(format!(".review.tmp-{}-{seq}", process::id()));
        let result = (|| -> Result<(), MemoryError> {
            let mut handle = File::create(&tmp)?;
            handle.write_all(&bytes)?;
            handle.sync_all()?;
            fs::rename(&tmp, &path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }

    /// Queue a draft. Identical pending content in the same scope returns the
    /// existing item with `created = false` (deterministic dedupe).
    pub fn enqueue(
        &self,
        mut draft: MemoryDraft,
        reason: impl Into<String>,
        now: i64,
    ) -> Result<(ReviewItem, bool), MemoryError> {
        draft.content = MemoryRecord::normalize_content(&draft.content)?;
        draft.tags = MemoryRecord::normalize_tags(&draft.tags)?;
        MemoryRecord::validate_evidence(&draft.evidence)?;
        let scope_key = draft.scope.key()?;
        let normalized = normalize_for_fingerprint(&draft.content);
        let mut file = self.load()?;
        if let Some(existing) = file.items.iter().find(|item| {
            item.draft
                .scope
                .key()
                .ok()
                .as_deref()
                .is_some_and(|key| key == scope_key)
                && normalize_for_fingerprint(&item.draft.content) == normalized
        }) {
            return Ok((existing.clone(), false));
        }
        if file.items.len() >= limits::MAX_REVIEW_ITEMS {
            return Err(MemoryError::InvalidRecord(format!(
                "review queue is full (max {})",
                limits::MAX_REVIEW_ITEMS
            )));
        }
        let seq = file.next_seq;
        file.next_seq = seq
            .checked_add(1)
            .ok_or_else(|| MemoryError::Corrupt("review sequence overflow".into()))?;
        let id = derive_review_id(seq, now, &draft.content);
        let item = ReviewItem {
            id,
            draft,
            reason: reason.into(),
            created_at: now,
        };
        file.items.push(item.clone());
        self.save(&file)?;
        Ok((item, true))
    }

    /// Pending items ordered by creation time then id.
    pub fn pending(&self) -> Result<Vec<ReviewItem>, MemoryError> {
        let mut items = self.load()?.items;
        items.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(items)
    }

    /// Approve an item: create the memory record and remove it from the queue.
    pub fn approve(
        &self,
        store: &mut MemoryStore,
        id: &str,
        now: i64,
    ) -> Result<MemoryRecord, MemoryError> {
        let mut file = self.load()?;
        let index = file
            .items
            .iter()
            .position(|item| item.id == id)
            .ok_or_else(|| MemoryError::ReviewNotFound(id.to_string()))?;
        let draft = file.items[index].draft.clone();
        let record = store.create(draft, now)?;
        file.items.remove(index);
        self.save(&file)?;
        Ok(record)
    }

    /// Reject/remove one pending item.
    pub fn reject(&self, id: &str) -> Result<(), MemoryError> {
        let mut file = self.load()?;
        let index = file
            .items
            .iter()
            .position(|item| item.id == id)
            .ok_or_else(|| MemoryError::ReviewNotFound(id.to_string()))?;
        file.items.remove(index);
        self.save(&file)?;
        Ok(())
    }
}

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn derive_review_id(seq: u64, now: i64, content: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"review:");
    hasher.update(&seq.to_le_bytes());
    hasher.update(&now.to_le_bytes());
    hasher.update(content.as_bytes());
    let digest = hasher.finalize().to_hex();
    format!("rev_{}", &digest.as_str()[..8])
}
