//! Revert staging (spec 0023d): compute the plan/turn boundary, undo count
//! and file-restore turn, and record durable revert markers. File snapshot,
//! restore and diff execution lives in the SDK history layer.

use omnicode_protocol::EventRecord;
use serde::{Deserialize, Serialize};
use serde_json::json;

use omnicode_kernel::Result as KernelResult;

use crate::{MAIN_AGENT, SessionStore};

/// How the revert target was chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RevertBoundary {
    /// Last approved plan boundary (successful `ExitPlanMode` / plan exit note).
    Plan,
    /// Explicit turn number.
    Turn,
}

impl RevertBoundary {
    pub fn as_str(self) -> &'static str {
        match self {
            RevertBoundary::Plan => "plan",
            RevertBoundary::Turn => "turn",
        }
    }
}

/// Pure revert plan computed from the durable event log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevertPlan {
    /// Number of prompt turns currently in the session.
    pub current_turn: u64,
    /// Turn boundary kept after the revert.
    pub target_turn: u64,
    pub boundary: RevertBoundary,
    /// Number of `session_undone` markers to append.
    pub undo_count: u64,
    /// Whether file restore is requested.
    pub files: bool,
    /// History turn to restore (first undone turn), when `files` and work exists.
    pub restore_turn: Option<u64>,
}

/// Typed revert planning errors.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RevertError {
    #[error("no plan boundary found in the session; pass an explicit turn to revert")]
    NoBoundary,
    #[error("cannot revert to turn {requested}: the session only has {current} turn(s)")]
    InvalidTarget { requested: u64, current: u64 },
}

/// Plan a revert from durable events.
///
/// With an explicit `requested_turn`, the boundary is that turn (must not
/// exceed the current prompt count). Without one, the last plan boundary wins:
/// a successful `ExitPlanMode` tool result or a `note {plan_exited: true}`.
pub fn plan_revert_stage(
    records: &[EventRecord],
    requested_turn: Option<u64>,
    files: bool,
) -> std::result::Result<RevertPlan, RevertError> {
    let mut current_turn = 0u64;
    let mut plan_turn: Option<u64> = None;
    for record in records {
        match record.kind.as_str() {
            "prompt_submitted" => {
                current_turn += 1;
            }
            "tool_result" => {
                let name = record.payload.get("name").and_then(|v| v.as_str());
                let is_error = record
                    .payload
                    .get("is_error")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if name == Some("ExitPlanMode") && !is_error {
                    plan_turn = Some(current_turn);
                }
            }
            "note" if record.payload.get("plan_exited").and_then(|v| v.as_bool()) == Some(true) => {
                plan_turn = Some(current_turn);
            }
            _ => {}
        }
    }
    let (target_turn, boundary) = match requested_turn {
        Some(requested) => {
            if requested > current_turn {
                return Err(RevertError::InvalidTarget {
                    requested,
                    current: current_turn,
                });
            }
            (requested, RevertBoundary::Turn)
        }
        None => match plan_turn {
            Some(turn) => (turn, RevertBoundary::Plan),
            None => return Err(RevertError::NoBoundary),
        },
    };
    let undo_count = current_turn.saturating_sub(target_turn);
    let restore_turn = if files && undo_count > 0 {
        Some(target_turn + 1)
    } else {
        None
    };
    Ok(RevertPlan {
        current_turn,
        target_turn,
        boundary,
        undo_count,
        files,
        restore_turn,
    })
}

impl SessionStore {
    /// Append `undo_count` `session_undone` markers plus one durable
    /// `note {kind: "session_reverted"}` summary event.
    pub fn record_revert_markers(
        &self,
        session_id: &str,
        plan: &RevertPlan,
        restored: &[String],
        deleted: &[String],
    ) -> KernelResult<Vec<EventRecord>> {
        let mut events = Vec::new();
        for index in 0..plan.undo_count {
            let record = self.append_event(
                session_id,
                MAIN_AGENT,
                "session_undone",
                json!({
                    "revert": true,
                    "target_turn": plan.target_turn,
                    "boundary": plan.boundary.as_str(),
                    "remaining": plan.undo_count - index - 1,
                }),
            )?;
            events.push(record);
        }
        let note = self.append_event(
            session_id,
            MAIN_AGENT,
            "note",
            json!({
                "kind": "session_reverted",
                "target_turn": plan.target_turn,
                "current_turn": plan.current_turn,
                "boundary": plan.boundary.as_str(),
                "undo_count": plan.undo_count,
                "files": plan.files,
                "restored": restored,
                "deleted": deleted,
            }),
        )?;
        events.push(note);
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(seq: u64, kind: &str, payload: serde_json::Value) -> EventRecord {
        let mut record = EventRecord::new("s-1", "main", kind, seq as i64, payload);
        record.seq = seq;
        record
    }

    #[test]
    fn plan_boundary_uses_last_successful_exit_plan_mode() {
        let records = vec![
            record(1, "prompt_submitted", json!({"text": "plan"})),
            record(
                2,
                "tool_result",
                json!({"name": "ExitPlanMode", "is_error": true}),
            ),
            record(
                3,
                "tool_result",
                json!({"name": "ExitPlanMode", "is_error": false}),
            ),
            record(4, "prompt_submitted", json!({"text": "implement"})),
        ];
        let plan = plan_revert_stage(&records, None, true).unwrap();
        assert_eq!(plan.current_turn, 2);
        assert_eq!(plan.target_turn, 1);
        assert_eq!(plan.boundary, RevertBoundary::Plan);
        assert_eq!(plan.undo_count, 1);
        assert_eq!(plan.restore_turn, Some(2));
        let no_files = plan_revert_stage(&records, None, false).unwrap();
        assert_eq!(no_files.restore_turn, None);
        assert!(!no_files.files);
    }

    #[test]
    fn explicit_turn_and_errors() {
        let records = vec![
            record(1, "prompt_submitted", json!({"text": "one"})),
            record(2, "prompt_submitted", json!({"text": "two"})),
        ];
        assert_eq!(
            plan_revert_stage(&records, None, true).unwrap_err(),
            RevertError::NoBoundary
        );
        let plan = plan_revert_stage(&records, Some(1), true).unwrap();
        assert_eq!(plan.boundary, RevertBoundary::Turn);
        assert_eq!(plan.undo_count, 1);
        assert_eq!(plan.restore_turn, Some(2));
        assert!(matches!(
            plan_revert_stage(&records, Some(3), true),
            Err(RevertError::InvalidTarget { .. })
        ));
        let noop = plan_revert_stage(&records, Some(2), true).unwrap();
        assert_eq!(noop.undo_count, 0);
        assert_eq!(noop.restore_turn, None);
    }
}
