//! Trust algebra and evidence verification (spec 0022a, pinned).
//!
//! Levels: `unverified < trusted < verified < system`.
//!
//! - Agent-authored memories start `unverified`; an agent can never raise trust.
//! - A user confirmation raises to `trusted` (never above).
//! - Matching evidence hashes verify a record to `verified`; a changed file
//!   demotes a non-system record to `unverified` and marks it `stale`.
//! - `system` trust is only granted by host/application authority.
//! - Secret memories never reach a provider; only trusted+, active, non-expired,
//!   non-secret memories can be injected.

use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{MemoryEvidence, MemoryRecord, Provenance};
use crate::{MemoryError, limits};

/// Trust ladder: `unverified < trusted < verified < system`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TrustLevel {
    Unverified,
    Trusted,
    Verified,
    System,
}

impl TrustLevel {
    pub fn rank(self) -> u8 {
        match self {
            TrustLevel::Unverified => 0,
            TrustLevel::Trusted => 1,
            TrustLevel::Verified => 2,
            TrustLevel::System => 3,
        }
    }

    pub fn is_trusted_or_higher(self) -> bool {
        self.rank() >= TrustLevel::Trusted.rank()
    }

    pub fn as_str(self) -> &'static str {
        match self {
            TrustLevel::Unverified => "unverified",
            TrustLevel::Trusted => "trusted",
            TrustLevel::Verified => "verified",
            TrustLevel::System => "system",
        }
    }
}

impl std::fmt::Display for TrustLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Who is asking to change trust.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrustActor {
    Agent,
    User,
    /// The host application (or an explicit system authority).
    Host,
}

/// Starting trust derived from provenance alone (never from evidence).
pub fn initial_trust(provenance: Provenance) -> TrustLevel {
    match provenance {
        Provenance::Agent => TrustLevel::Unverified,
        Provenance::User => TrustLevel::Trusted,
        Provenance::System => TrustLevel::System,
    }
}

/// Pinned promotion matrix. `to <= from` is never a promotion (returns false).
///
/// | actor | to trusted | to verified | to system |
/// |-------|------------|-------------|-----------|
/// | Agent | denied     | denied      | denied    |
/// | User  | allowed    | denied      | denied    |
/// | Host  | allowed    | evidence_ok | allowed   |
pub fn may_promote(
    from: TrustLevel,
    to: TrustLevel,
    actor: TrustActor,
    evidence_verified: bool,
) -> bool {
    if to.rank() <= from.rank() {
        return false;
    }
    match actor {
        TrustActor::Agent => false,
        TrustActor::User => to == TrustLevel::Trusted,
        TrustActor::Host => match to {
            TrustLevel::Unverified => false,
            TrustLevel::Trusted => true,
            TrustLevel::Verified => evidence_verified,
            TrustLevel::System => true,
        },
    }
}

/// Apply a trust promotion, rejecting agent attempts and unauthorized lifts.
pub fn promote(
    record: &mut MemoryRecord,
    to: TrustLevel,
    actor: TrustActor,
    evidence_verified: bool,
    now: i64,
) -> Result<bool, MemoryError> {
    if to == record.trust {
        return Ok(false);
    }
    if !may_promote(record.trust, to, actor, evidence_verified) {
        return Err(MemoryError::TrustEscalation(format!(
            "{actor:?} cannot promote {} memory from {} to {}",
            record.id, record.trust, to
        )));
    }
    record.trust = to;
    if to.is_trusted_or_higher() {
        record.stale = false;
    }
    record.updated_at = now;
    Ok(true)
}

/// User confirmation: raises an unverified record to trusted, clears stale.
/// Verified/system records stay at their higher level.
pub fn confirm_by_user(record: &mut MemoryRecord, now: i64) -> bool {
    if record.trust.rank() >= TrustLevel::Trusted.rank() {
        if record.stale {
            record.stale = false;
            record.updated_at = now;
            return true;
        }
        return false;
    }
    record.trust = TrustLevel::Trusted;
    record.stale = false;
    record.updated_at = now;
    true
}

/// Hash bytes with the evidence scheme (`blake3:<64 hex>`).
pub fn hash_bytes(bytes: &[u8]) -> String {
    format!(
        "{}{}",
        limits::EVIDENCE_HASH_PREFIX,
        blake3::hash(bytes).to_hex()
    )
}

/// Hash UTF-8 text with the evidence scheme.
pub fn hash_text(text: &str) -> String {
    hash_bytes(text.as_bytes())
}

/// Build a file-evidence citation from file content bytes.
pub fn evidence_for_file(
    path: impl Into<String>,
    content: &[u8],
    captured_at: i64,
) -> MemoryEvidence {
    MemoryEvidence {
        path: path.into(),
        hash: hash_bytes(content),
        captured_at,
    }
}

/// Build a file-evidence citation from UTF-8 file content.
pub fn evidence_for_text(
    path: impl Into<String>,
    content: &str,
    captured_at: i64,
) -> MemoryEvidence {
    evidence_for_file(path, content.as_bytes(), captured_at)
}

/// Outcome of re-checking a record's file evidence against disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvidenceOutcome {
    /// Record has no verifiable evidence entries (nothing to check).
    NoEvidence,
    /// Every verifiable evidence hash matched.
    Verified,
    /// At least one file exists but its content hash changed.
    Changed(Vec<String>),
    /// Files could not be read (missing/unreadable); treated as unknown.
    Unverifiable(Vec<String>),
}

/// Detailed evidence check result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceCheck {
    pub outcome: EvidenceOutcome,
    /// Number of evidence files read and hashed.
    pub checked: usize,
    /// Paths whose hash changed.
    pub changed: Vec<String>,
    /// Paths that could not be read.
    pub unverifiable: Vec<String>,
}

impl EvidenceCheck {
    pub fn is_changed(&self) -> bool {
        matches!(self.outcome, EvidenceOutcome::Changed(_))
    }
}

fn resolve_path(root: &Path, path: &str) -> PathBuf {
    let candidate = Path::new(path);
    if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        root.join(candidate)
    }
}

/// Re-check all verifiable file evidence of a record against `root`.
/// Entries whose hash does not use the blake3 scheme are ignored.
pub fn check_evidence(record: &MemoryRecord, root: &Path) -> EvidenceCheck {
    let mut checked = 0usize;
    let mut changed = Vec::new();
    let mut unverifiable = Vec::new();
    for item in &record.evidence {
        if !item.hash.starts_with(limits::EVIDENCE_HASH_PREFIX) {
            continue;
        }
        let path = resolve_path(root, &item.path);
        match std::fs::read(&path) {
            Ok(bytes) => {
                checked += 1;
                if hash_bytes(&bytes) != item.hash {
                    changed.push(item.path.clone());
                }
            }
            Err(_) => unverifiable.push(item.path.clone()),
        }
    }
    let outcome = if !changed.is_empty() {
        EvidenceOutcome::Changed(changed.clone())
    } else if checked > 0 {
        EvidenceOutcome::Verified
    } else if !unverifiable.is_empty() {
        EvidenceOutcome::Unverifiable(unverifiable.clone())
    } else {
        EvidenceOutcome::NoEvidence
    };
    EvidenceCheck {
        outcome,
        checked,
        changed,
        unverifiable,
    }
}

/// Apply an evidence check: verified evidence promotes to `verified` (system
/// stays system), changed evidence demotes non-system records to `unverified`
/// and marks them `stale`. Unverifiable files leave trust unchanged.
/// Returns whether the record changed.
pub fn apply_evidence_check(record: &mut MemoryRecord, check: &EvidenceCheck, now: i64) -> bool {
    match &check.outcome {
        EvidenceOutcome::Verified => {
            let target = if record.trust.rank() < TrustLevel::Verified.rank() {
                TrustLevel::Verified
            } else {
                record.trust
            };
            if target != record.trust || record.stale {
                record.trust = target;
                record.stale = false;
                record.updated_at = now;
                true
            } else {
                false
            }
        }
        EvidenceOutcome::Changed(_) => {
            if record.trust == TrustLevel::Unverified && record.stale {
                return false;
            }
            record.trust = TrustLevel::Unverified;
            record.stale = true;
            record.updated_at = now;
            true
        }
        EvidenceOutcome::NoEvidence | EvidenceOutcome::Unverifiable(_) => false,
    }
}

/// Convenience: check and apply evidence state to one record.
pub fn verify_record_evidence(record: &mut MemoryRecord, root: &Path, now: i64) -> EvidenceCheck {
    let check = check_evidence(record, root);
    apply_evidence_check(record, &check, now);
    check
}
