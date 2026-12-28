//! Startup crash recovery (spec 0050b): resume sessions with an unreleased
//! write-ahead execution claim using a bounded durable continuation.

use omnicode_agent::CancelToken;
use omnicode_session::claims::{
    MAX_RECOVERY_ATTEMPTS, OUTCOME_FAILURE, OUTCOME_RECOVERED, RecoveryClaimOutcome, new_claim_id,
};
use omnicode_session::inbox::{DeliveryBoundary, InboxDraft, new_inbox_item_id};
use serde_json::json;

use crate::errors::{SdkError, SdkResult};
use crate::events::SdkEvent;
use crate::execution::ClaimGuard;
use crate::harness::Harness;
use crate::runtime::{PromptInteractions, TurnControl};
use crate::runtime_turn::{TurnInput, execute_prompt_turn};
use crate::session::{SessionHandle, Turn};

/// Durable continuation instruction appended for a recovery attempt.
pub fn continuation_instruction(attempt: u32) -> String {
    format!(
        "A previous execution was interrupted before it finished (recovery attempt {attempt} of {MAX_RECOVERY_ATTEMPTS}). Continue the task from the durable session state and do not repeat tool side effects that already completed."
    )
}

/// Outcome of one claimed-session recovery attempt.
#[derive(Debug, Clone, PartialEq)]
pub enum RecoveryStatus {
    /// The continuation turn ran (a provider is configured).
    Resumed,
    /// The continuation instruction is durably recorded; no provider was
    /// configured to execute it yet.
    ContinuationRecorded,
    /// The claim exhausted `MAX_RECOVERY_ATTEMPTS` and was released.
    Exhausted,
    /// Recovery could not deliver or execute the continuation.
    Failed(String),
}

/// Report for one claimed session.
#[derive(Debug, Clone)]
pub struct RecoveryReport {
    pub session_id: String,
    pub status: RecoveryStatus,
    pub claim_id: Option<String>,
    pub attempt: u32,
    pub orphans: usize,
    pub instruction_event: Option<SdkEvent>,
    pub continuation_event: Option<SdkEvent>,
    pub turn: Option<Turn>,
}

impl Harness {
    /// Startup recovery: scan every session for an active write-ahead claim,
    /// claim a bounded recovery attempt, reconcile orphan tool calls at drain
    /// start, commit instruction deltas and deliver a durable synthetic
    /// continuation through the inbox, then resume the turn when a provider is
    /// configured.
    ///
    /// Recovery is not exactly-once: provider requests and ambiguous tool
    /// effects from the crashed process may be repeated; orphan tool calls are
    /// always failed, never replayed.
    pub fn recover_claimed(&self) -> SdkResult<Vec<RecoveryReport>> {
        let sessions = self.list_sessions()?;
        let mut reports = Vec::new();
        for meta in sessions {
            let claim = {
                let store = self
                    .store
                    .lock()
                    .map_err(|e| SdkError::internal(e.to_string()))?;
                store.active_claim(&meta.id).map_err(SdkError::from)?
            };
            let Some(claim) = claim else {
                continue;
            };
            let replacement_id = new_claim_id();
            let outcome = {
                let store = self
                    .store
                    .lock()
                    .map_err(|e| SdkError::internal(e.to_string()))?;
                store
                    .claim_recovery(&meta.id, &replacement_id)
                    .map_err(SdkError::from)?
            };
            let new_claim = match outcome {
                RecoveryClaimOutcome::NoClaim => continue,
                RecoveryClaimOutcome::Exhausted(old) => {
                    reports.push(RecoveryReport {
                        session_id: meta.id.clone(),
                        status: RecoveryStatus::Exhausted,
                        claim_id: Some(old.claim_id),
                        attempt: old.attempt,
                        orphans: 0,
                        instruction_event: None,
                        continuation_event: None,
                        turn: None,
                    });
                    continue;
                }
                RecoveryClaimOutcome::Claimed(new_claim) => new_claim,
            };
            debug_assert_eq!(
                new_claim.recovery_of.as_deref(),
                Some(claim.claim_id.as_str())
            );
            let handle = self.get_session(&meta.id)?;
            let orphans = crate::orphan::reconcile_orphans(&handle)?;
            let text = continuation_instruction(new_claim.attempt);
            let item_id = new_inbox_item_id();
            let draft = InboxDraft::synthetic(item_id.clone(), text.clone())
                .with_payload(json!({
                    "source": "recovery",
                    "claim_id": new_claim.claim_id,
                    "attempt": new_claim.attempt,
                    "orphans": orphans.len(),
                }))
                .with_resume(true);
            handle.inbox_admit(draft)?;
            let report = self.finish_recovery(handle, new_claim, item_id, text, orphans.len())?;
            reports.push(report);
        }
        Ok(reports)
    }

    fn finish_recovery(
        &self,
        handle: SessionHandle,
        claim: omnicode_session::ExecutionClaim,
        item_id: String,
        text: String,
        orphans: usize,
    ) -> SdkResult<RecoveryReport> {
        let mut boundary = handle.deliver_inbox(DeliveryBoundary::Idle)?;
        let mut prompt_event = delivered_visible(&boundary.delivery.items, &item_id);
        if prompt_event.is_none() {
            let extra = handle.deliver_inbox(DeliveryBoundary::Step)?;
            if boundary.instruction_event.is_none() {
                boundary.instruction_event = extra.instruction_event;
            }
            prompt_event = delivered_visible(&extra.delivery.items, &item_id);
            if prompt_event.is_some() {
                boundary.delivery.items.extend(extra.delivery.items);
            }
        }
        let Some(prompt_event) = prompt_event else {
            let _ = ClaimGuard::adopt(&handle, claim.claim_id.clone()).release(OUTCOME_FAILURE);
            return Ok(RecoveryReport {
                session_id: handle.id(),
                status: RecoveryStatus::Failed(
                    "recovery continuation item was not deliverable".into(),
                ),
                claim_id: Some(claim.claim_id),
                attempt: claim.attempt,
                orphans,
                instruction_event: boundary.instruction_event,
                continuation_event: None,
                turn: None,
            });
        };
        let config = omnicode_config::read_file(&handle.home().join("config.toml"))
            .map_err(|e| SdkError::config(e.to_string()))?
            .unwrap_or_default();
        if crate::runtime::runtime_configured(&config, handle.home()) {
            let interactions = PromptInteractions {
                approval: std::sync::Arc::new(crate::approvals::deny_all),
                question: None,
            };
            let cancel = CancelToken::new();
            let claim_guard = ClaimGuard::adopt(&handle, claim.claim_id.clone());
            let input = TurnInput {
                delivered_before: Vec::new(),
                prompt_event: prompt_event.clone(),
                hidden_prompt: true,
            };
            let control = TurnControl {
                model_override: None,
                interactions,
                plan_mode: false,
                cancel,
            };
            let status = match execute_prompt_turn(
                &handle,
                &config,
                &handle.options.cwd,
                &text,
                control,
                input,
                claim_guard,
            ) {
                Ok(turn) => RecoveryReport {
                    session_id: handle.id(),
                    status: RecoveryStatus::Resumed,
                    claim_id: Some(claim.claim_id),
                    attempt: claim.attempt,
                    orphans,
                    instruction_event: boundary.instruction_event,
                    continuation_event: Some(prompt_event),
                    turn: Some(turn),
                },
                Err(err) => RecoveryReport {
                    session_id: handle.id(),
                    status: RecoveryStatus::Failed(err.message),
                    claim_id: Some(claim.claim_id),
                    attempt: claim.attempt,
                    orphans,
                    instruction_event: boundary.instruction_event,
                    continuation_event: Some(prompt_event),
                    turn: None,
                },
            };
            Ok(status)
        } else {
            let _ = ClaimGuard::adopt(&handle, claim.claim_id.clone()).release(OUTCOME_RECOVERED);
            Ok(RecoveryReport {
                session_id: handle.id(),
                status: RecoveryStatus::ContinuationRecorded,
                claim_id: Some(claim.claim_id),
                attempt: claim.attempt,
                orphans,
                instruction_event: boundary.instruction_event,
                continuation_event: Some(prompt_event),
                turn: None,
            })
        }
    }
}

fn delivered_visible(
    items: &[omnicode_session::inbox::DeliveredItem],
    item_id: &str,
) -> Option<SdkEvent> {
    items
        .iter()
        .find(|item| item.item.item_id == item_id)
        .and_then(|item| item.visible_event.as_ref())
        .map(SdkEvent::from)
}
