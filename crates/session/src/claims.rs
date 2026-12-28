//! Write-ahead execution claims (spec 0050b): durable busy-period claims
//! folded from `execution_claimed` / `execution_released` records.

use omnicode_kernel::{KernelError, Result};
use omnicode_protocol::EventRecord;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{MAIN_AGENT, SessionStore};

/// Maximum recovery claims for one interrupted busy period.
pub const MAX_RECOVERY_ATTEMPTS: u32 = 3;

pub const OUTCOME_SUCCESS: &str = "success";
pub const OUTCOME_FAILURE: &str = "failure";
pub const OUTCOME_INTERRUPTED: &str = "interrupted";
pub const OUTCOME_RECOVERED: &str = "recovered";
pub const OUTCOME_RECOVERY_EXHAUSTED: &str = "recovery_exhausted";

/// One active execution claim (a claimed busy period without a release).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionClaim {
    pub claim_id: String,
    pub session_id: String,
    /// 0 for a normal busy period; 1..=MAX_RECOVERY_ATTEMPTS for recovery.
    pub attempt: u32,
    /// Claim this recovery claim replaces, when `attempt > 0`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_of: Option<String>,
    /// Wire sequence of the `execution_claimed` event.
    pub seq: u64,
}

/// Result of attempting to claim a recovery busy period.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryClaimOutcome {
    Claimed(ExecutionClaim),
    /// Bound exhausted; the old claim was released as `recovery_exhausted`.
    Exhausted(ExecutionClaim),
    NoClaim,
}

/// New time-ordered claim identifier.
pub fn new_claim_id() -> String {
    format!("claim-{}", crate::meta::uuid_v7_like())
}

/// Fold the active claim (latest claim not superseded or released).
pub fn active_claim_from_records(
    session_id: &str,
    records: &[EventRecord],
) -> Option<ExecutionClaim> {
    let mut active: Option<ExecutionClaim> = None;
    for record in records {
        match record.kind.as_str() {
            "execution_claimed" => {
                let Some(claim_id) = record.payload.get("claim_id").and_then(|v| v.as_str()) else {
                    continue;
                };
                active = Some(ExecutionClaim {
                    claim_id: claim_id.to_string(),
                    session_id: session_id.to_string(),
                    attempt: record
                        .payload
                        .get("attempt")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0) as u32,
                    recovery_of: record
                        .payload
                        .get("recovery_of")
                        .and_then(|v| v.as_str())
                        .map(str::to_string),
                    seq: record.seq,
                });
            }
            "execution_released" => {
                let Some(claim_id) = record.payload.get("claim_id").and_then(|v| v.as_str()) else {
                    continue;
                };
                if active.as_ref().is_some_and(|c| c.claim_id == claim_id) {
                    active = None;
                }
            }
            _ => {}
        }
    }
    active
}

fn validate_claim_id(claim_id: &str) -> Result<()> {
    let ok = !claim_id.is_empty()
        && claim_id.len() <= 128
        && claim_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && claim_id != "."
        && claim_id != "..";
    if ok {
        Ok(())
    } else {
        Err(KernelError::InvalidState(format!(
            "invalid execution claim id: {claim_id}"
        )))
    }
}

impl SessionStore {
    /// The active claim for `session_id`, if any (main agent log truth).
    pub fn active_claim(&self, session_id: &str) -> Result<Option<ExecutionClaim>> {
        self.open_session(session_id)?;
        let records = self.records(session_id, MAIN_AGENT)?;
        Ok(active_claim_from_records(session_id, &records))
    }

    /// Commit a write-ahead claim at busy-period start.
    pub fn claim_execution(&self, session_id: &str, claim_id: &str) -> Result<EventRecord> {
        validate_claim_id(claim_id)?;
        self.open_session(session_id)?;
        self.append_event(
            session_id,
            MAIN_AGENT,
            "execution_claimed",
            json!({ "claim_id": claim_id }),
        )
    }

    /// Release the active claim when it matches `claim_id`; returns `None` if
    /// there is no matching active claim.
    pub fn release_execution(
        &self,
        session_id: &str,
        claim_id: &str,
        outcome: &str,
    ) -> Result<Option<EventRecord>> {
        validate_claim_id(claim_id)?;
        let Some(active) = self.active_claim(session_id)? else {
            return Ok(None);
        };
        if active.claim_id != claim_id {
            return Ok(None);
        }
        let record = self.append_event(
            session_id,
            MAIN_AGENT,
            "execution_released",
            json!({ "claim_id": claim_id, "outcome": outcome }),
        )?;
        Ok(Some(record))
    }

    /// Claim a recovery busy period for the active claim: supersedes it with a
    /// claim at `attempt + 1`, or releases it as `recovery_exhausted` when the
    /// bound is reached.
    pub fn claim_recovery(
        &self,
        session_id: &str,
        replacement_id: &str,
    ) -> Result<RecoveryClaimOutcome> {
        validate_claim_id(replacement_id)?;
        let Some(active) = self.active_claim(session_id)? else {
            return Ok(RecoveryClaimOutcome::NoClaim);
        };
        if active.attempt >= MAX_RECOVERY_ATTEMPTS {
            self.append_event(
                session_id,
                MAIN_AGENT,
                "execution_released",
                json!({
                    "claim_id": active.claim_id,
                    "outcome": OUTCOME_RECOVERY_EXHAUSTED,
                    "attempts": active.attempt,
                }),
            )?;
            return Ok(RecoveryClaimOutcome::Exhausted(active));
        }
        let attempt = active.attempt + 1;
        let record = self.append_event(
            session_id,
            MAIN_AGENT,
            "execution_claimed",
            json!({
                "claim_id": replacement_id,
                "attempt": attempt,
                "recovery_of": active.claim_id,
            }),
        )?;
        Ok(RecoveryClaimOutcome::Claimed(ExecutionClaim {
            claim_id: replacement_id.to_string(),
            session_id: session_id.to_string(),
            attempt,
            recovery_of: Some(active.claim_id),
            seq: record.seq,
        }))
    }
}
