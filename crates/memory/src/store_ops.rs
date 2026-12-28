//! Memory store operations: create/insert, queries, trust confirmation and
//! content updates.

use crate::model::{MemoryDraft, MemoryRecord, MemoryStatus};
use crate::scope::{ScopeView, scope_key};
use crate::store::{MemoryHistoryEntry, MemoryStore};
use crate::trust::{self, TrustActor, TrustLevel};
use crate::{MemoryError, limits};

impl MemoryStore {
    /// Create a new record with a store-derived id, validating content, scope,
    /// tags and evidence. The initial trust follows provenance only.
    pub fn create(&mut self, draft: MemoryDraft, now: i64) -> Result<MemoryRecord, MemoryError> {
        self.ensure_writable()?;
        let content =
            MemoryRecord::normalize_content_with_limit(&draft.content, self.max_content_chars())?;
        let tags = MemoryRecord::normalize_tags(&draft.tags)?;
        MemoryRecord::validate_evidence(&draft.evidence)?;
        let key = scope_key(&draft.scope)?;
        let mut next = self.snapshot()?;
        let seq = next.next_seq;
        next.next_seq = seq
            .checked_add(1)
            .ok_or_else(|| MemoryError::Corrupt("memory sequence overflow".into()))?;
        let record = MemoryRecord {
            id: derive_id(seq, now, &content),
            content,
            scope: draft.scope,
            scope_key: key,
            trust: trust::initial_trust(draft.provenance),
            sensitivity: draft.sensitivity,
            status: MemoryStatus::Active,
            provenance: draft.provenance,
            evidence: draft.evidence,
            created_at: now,
            updated_at: now,
            last_used_at: None,
            retention: draft.retention,
            legal_hold: false,
            tags,
            superseded_by: None,
            stale: false,
            expires_at: draft.expires_at,
        };
        validate_record(&record, self.max_content_chars())?;
        if next.records.iter().any(|item| item.id == record.id) {
            return Err(MemoryError::AlreadyExists(record.id));
        }
        next.records.push(record.clone());
        self.commit(next)?;
        Ok(record)
    }

    /// Insert a fully formed record (rejecting duplicate ids and trust that
    /// exceeds its provenance's initial level).
    pub fn insert(&mut self, record: MemoryRecord) -> Result<(), MemoryError> {
        self.ensure_writable()?;
        validate_record(&record, self.max_content_chars())?;
        let mut next = self.snapshot()?;
        if next.records.iter().any(|item| item.id == record.id) {
            return Err(MemoryError::AlreadyExists(record.id));
        }
        next.records.push(record);
        self.commit(next)
    }

    /// Fetch any record by id (regardless of scope).
    pub fn get(&self, id: &str) -> Result<Option<MemoryRecord>, MemoryError> {
        Ok(self
            .snapshot()?
            .records
            .into_iter()
            .find(|record| record.id == id))
    }

    /// Fetch a record only if it is visible in `view`.
    pub fn get_visible(
        &self,
        id: &str,
        view: &ScopeView,
    ) -> Result<Option<MemoryRecord>, MemoryError> {
        Ok(self.get(id)?.filter(|record| record.visible_to(view)))
    }

    /// All records ordered by creation time then id.
    pub fn list(&self) -> Result<Vec<MemoryRecord>, MemoryError> {
        let mut records = self.snapshot()?.records;
        records.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(records)
    }

    /// Records visible in `view`, ordered like [`Self::list`].
    pub fn list_visible(&self, view: &ScopeView) -> Result<Vec<MemoryRecord>, MemoryError> {
        Ok(self
            .list()?
            .into_iter()
            .filter(|record| record.visible_to(view))
            .collect())
    }

    /// History pre-images for a memory id, oldest first.
    pub fn history(&self, id: &str) -> Result<Vec<MemoryHistoryEntry>, MemoryError> {
        Ok(self
            .snapshot()?
            .history
            .into_iter()
            .filter(|entry| entry.memory_id == id)
            .collect())
    }

    /// User confirmation: promotes an unverified memory to `trusted`.
    pub fn confirm_by_user(&mut self, id: &str, now: i64) -> Result<MemoryRecord, MemoryError> {
        self.apply_mutation(id, now, None, move |record| {
            Ok(trust::confirm_by_user(record, now))
        })
    }

    /// Alias for [`Self::confirm_by_user`].
    pub fn confirm(&mut self, id: &str, now: i64) -> Result<MemoryRecord, MemoryError> {
        self.confirm_by_user(id, now)
    }

    /// Promote trust through the pinned trust matrix.
    pub fn promote(
        &mut self,
        id: &str,
        to: TrustLevel,
        actor: TrustActor,
        evidence_verified: bool,
        now: i64,
    ) -> Result<MemoryRecord, MemoryError> {
        self.apply_mutation(id, now, None, move |record| {
            trust::promote(record, to, actor, evidence_verified, now)
        })
    }

    /// Update content (blocked by legal hold), keeping a pre-image.
    pub fn update_content(
        &mut self,
        id: &str,
        content: &str,
        now: i64,
    ) -> Result<MemoryRecord, MemoryError> {
        self.ensure_writable()?;
        let normalized =
            MemoryRecord::normalize_content_with_limit(content, self.max_content_chars())?;
        self.apply_mutation(id, now, Some("update".into()), move |record| {
            ensure_no_hold(record, "update")?;
            if record.content == normalized {
                return Ok(false);
            }
            record.content = normalized;
            record.updated_at = now;
            Ok(true)
        })
    }

    pub(crate) fn apply_mutation<F>(
        &mut self,
        id: &str,
        now: i64,
        history_reason: Option<String>,
        mutate: F,
    ) -> Result<MemoryRecord, MemoryError>
    where
        F: FnOnce(&mut MemoryRecord) -> Result<bool, MemoryError>,
    {
        self.ensure_writable()?;
        let mut next = self.snapshot()?;
        let index = next
            .records
            .iter()
            .position(|record| record.id == id)
            .ok_or_else(|| MemoryError::NotFound(id.to_string()))?;
        let pre = next.records[index].clone();
        let changed = mutate(&mut next.records[index])?;
        if !changed {
            return Ok(pre);
        }
        if let Some(reason) = history_reason {
            push_history(&mut next.history, pre, now, reason);
        }
        let result = next.records[index].clone();
        self.commit(next)?;
        Ok(result)
    }
}

pub(crate) fn ensure_no_hold(
    record: &MemoryRecord,
    operation: &'static str,
) -> Result<(), MemoryError> {
    if record.legal_hold {
        return Err(MemoryError::LegalHold {
            id: record.id.clone(),
            operation,
        });
    }
    Ok(())
}

fn validate_record(record: &MemoryRecord, max_content_chars: usize) -> Result<(), MemoryError> {
    if record.id.trim().is_empty() || record.id.len() > limits::MAX_ID_BYTES {
        return Err(MemoryError::InvalidRecord(
            "memory id must be non-empty and bounded".into(),
        ));
    }
    let normalized =
        MemoryRecord::normalize_content_with_limit(&record.content, max_content_chars)?;
    if normalized != record.content {
        return Err(MemoryError::InvalidRecord(
            "memory content must be normalized (trimmed)".into(),
        ));
    }
    let key = scope_key(&record.scope)?;
    if record.scope_key != key {
        return Err(MemoryError::InvalidRecord(format!(
            "scope_key '{}' does not match scope ('{key}')",
            record.scope_key
        )));
    }
    MemoryRecord::normalize_tags(&record.tags)?;
    MemoryRecord::validate_evidence(&record.evidence)?;
    let expected = trust::initial_trust(record.provenance);
    if record.trust != expected {
        return Err(MemoryError::TrustEscalation(format!(
            "new {:?} memory {} must start {}, not {}",
            record.provenance, record.id, expected, record.trust
        )));
    }
    Ok(())
}

pub(crate) fn push_history(
    history: &mut Vec<MemoryHistoryEntry>,
    record: MemoryRecord,
    at: i64,
    reason: String,
) {
    let memory_id = record.id.clone();
    history.push(MemoryHistoryEntry {
        memory_id: memory_id.clone(),
        at,
        reason,
        record,
    });
    let mut seen = 0usize;
    let mut keep = vec![true; history.len()];
    for index in (0..history.len()).rev() {
        if history[index].memory_id == memory_id {
            seen += 1;
            if seen > limits::MAX_HISTORY_PER_RECORD {
                keep[index] = false;
            }
        }
    }
    let mut cursor = 0usize;
    history.retain(|_| {
        let kept = keep[cursor];
        cursor += 1;
        kept
    });
}

fn derive_id(seq: u64, now: i64, content: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(limits::MEMORY_ID_PREFIX.as_bytes());
    hasher.update(&seq.to_le_bytes());
    hasher.update(&now.to_le_bytes());
    hasher.update(content.as_bytes());
    let digest = hasher.finalize().to_hex();
    format!("{}{}", limits::MEMORY_ID_PREFIX, &digest.as_str()[..8])
}
