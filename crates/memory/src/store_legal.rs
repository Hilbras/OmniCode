//! Legal-hold-aware lifecycle mutations, usage/expiry and evidence refresh.

use std::path::Path;

use crate::MemoryError;
use crate::model::{MemoryRecord, MemoryStatus, Retention};
use crate::store::{EvidenceRefreshReport, MemoryStore};
use crate::store_ops::{ensure_no_hold, push_history};
use crate::trust;

impl MemoryStore {
    /// Forget a memory: invalidate it and keep the pre-image (blocked by legal hold).
    pub fn forget(
        &mut self,
        id: &str,
        reason: &str,
        now: i64,
    ) -> Result<MemoryRecord, MemoryError> {
        let history_reason = format!("forget: {reason}");
        self.apply_mutation(id, now, Some(history_reason), move |record| {
            ensure_no_hold(record, "forget")?;
            if record.status == MemoryStatus::Invalidated {
                return Ok(false);
            }
            record.status = MemoryStatus::Invalidated;
            record.updated_at = now;
            Ok(true)
        })
    }

    /// Permanently delete a record after storing its pre-image (blocked by legal hold).
    pub fn delete(
        &mut self,
        id: &str,
        reason: &str,
        now: i64,
    ) -> Result<MemoryRecord, MemoryError> {
        self.ensure_writable()?;
        let mut next = self.snapshot()?;
        let index = next
            .records
            .iter()
            .position(|record| record.id == id)
            .ok_or_else(|| MemoryError::NotFound(id.to_string()))?;
        let pre = next.records[index].clone();
        ensure_no_hold(&pre, "delete")?;
        push_history(
            &mut next.history,
            pre.clone(),
            now,
            format!("delete: {reason}"),
        );
        next.records.remove(index);
        self.commit(next)?;
        Ok(pre)
    }

    /// Mark `id` superseded by an existing successor (blocked by legal hold).
    pub fn supersede(
        &mut self,
        id: &str,
        successor_id: &str,
        now: i64,
    ) -> Result<MemoryRecord, MemoryError> {
        self.ensure_writable()?;
        if id == successor_id {
            return Err(MemoryError::InvalidRecord(
                "a memory cannot supersede itself".into(),
            ));
        }
        if !self
            .snapshot()?
            .records
            .iter()
            .any(|record| record.id == successor_id)
        {
            return Err(MemoryError::NotFound(successor_id.to_string()));
        }
        let history_reason = format!("supersede: {successor_id}");
        let successor = successor_id.to_string();
        self.apply_mutation(id, now, Some(history_reason), move |record| {
            ensure_no_hold(record, "supersede")?;
            if record.status == MemoryStatus::Superseded
                && record.superseded_by.as_deref() == Some(successor.as_str())
            {
                return Ok(false);
            }
            record.status = MemoryStatus::Superseded;
            record.superseded_by = Some(successor);
            record.updated_at = now;
            Ok(true)
        })
    }

    /// Set or release a legal hold. Holds block destructive mutations, not reads.
    pub fn set_legal_hold(
        &mut self,
        id: &str,
        hold: bool,
        now: i64,
    ) -> Result<MemoryRecord, MemoryError> {
        let reason = format!("legal hold: {}", if hold { "set" } else { "released" });
        self.apply_mutation(id, now, Some(reason), move |record| {
            if record.legal_hold == hold {
                return Ok(false);
            }
            record.legal_hold = hold;
            record.updated_at = now;
            Ok(true)
        })
    }

    /// Record usage time for an active memory (no-op otherwise).
    pub fn mark_used(&mut self, id: &str, now: i64) -> Result<MemoryRecord, MemoryError> {
        self.apply_mutation(id, now, None, move |record| {
            if record.status != MemoryStatus::Active {
                return Ok(false);
            }
            record.last_used_at = Some(now);
            Ok(true)
        })
    }

    /// Mark active records whose expiry passed as `expired`, returning their ids.
    pub fn expire_due(&mut self, now: i64) -> Result<Vec<String>, MemoryError> {
        self.ensure_writable()?;
        let mut next = self.snapshot()?;
        let candidates: Vec<usize> = next
            .records
            .iter()
            .enumerate()
            .filter(|(_, record)| {
                record.status == MemoryStatus::Active
                    && !record.legal_hold
                    && record.retention != Retention::Pinned
                    && record.is_expired(now)
            })
            .map(|(index, _)| index)
            .collect();
        let mut ids = Vec::with_capacity(candidates.len());
        for index in candidates {
            let pre = next.records[index].clone();
            push_history(&mut next.history, pre, now, "expire".into());
            next.records[index].status = MemoryStatus::Expired;
            next.records[index].updated_at = now;
            ids.push(next.records[index].id.clone());
        }
        if !ids.is_empty() {
            self.commit(next)?;
        }
        Ok(ids)
    }

    /// Re-check file evidence for every record: matching hashes promote to
    /// `verified`; changed files demote to `unverified` and mark `(stale)`.
    pub fn refresh_evidence(
        &mut self,
        root: &Path,
        now: i64,
    ) -> Result<EvidenceRefreshReport, MemoryError> {
        self.ensure_writable()?;
        let mut next = self.snapshot()?;
        let mut report = EvidenceRefreshReport::default();
        let existing = next.records.clone();
        for (index, record) in existing.iter().enumerate() {
            let check = trust::check_evidence(record, root);
            report.checked += check.checked;
            report.unverifiable += check.unverifiable.len();
            let mut updated = record.clone();
            if trust::apply_evidence_check(&mut updated, &check, now) {
                next.records[index] = updated;
                report.changed += 1;
                report.updated_ids.push(record.id.clone());
            }
        }
        if report.changed > 0 {
            self.commit(next)?;
        }
        Ok(report)
    }
}
