//! Blocking approval/question waits with first-decision-wins responder paths,
//! timeout fallback and session-deletion cancellation.

use omnicode_sdk::approvals::{ApprovalDecision, ApprovalResponse, QuestionAnswer};
use serde_json::{Value, json};

use crate::auth::ClientIdentity;
use crate::service::broker::{
    ApprovalView, Broker, PendingApproval, PendingQuestion, QuestionView, RespondError,
};

impl Broker {
    /// Resolve a pending approval (first decision wins).
    pub fn respond_approval(
        &self,
        id: &str,
        response: ApprovalResponse,
        by: &ClientIdentity,
    ) -> Result<ApprovalView, RespondError> {
        let pending = self
            .inner
            .approvals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        let Some(pending) = pending else {
            return Err(if self.was_resolved(id) {
                RespondError::Conflict
            } else {
                RespondError::NotFound
            });
        };
        self.remember_resolved(id);
        let decision = match response.decision {
            ApprovalDecision::Allow => "allow",
            ApprovalDecision::AllowSession => "allow_session",
            ApprovalDecision::Deny => "deny",
        };
        self.broadcast_interactive(&json!({
            "type": "approval_resolved",
            "id": id,
            "session_id": pending.view.session_id,
            "decision": decision,
            "reason": response.reason,
            "decided_by": by,
        }));
        let _ = pending.reply.send(response);
        Ok(pending.view)
    }

    /// Resolve a pending question (first answer wins).
    pub fn respond_question(
        &self,
        id: &str,
        answer: QuestionAnswer,
        by: &ClientIdentity,
    ) -> Result<QuestionView, RespondError> {
        if matches!(answer, QuestionAnswer::Unsupported) {
            return Err(RespondError::Conflict);
        }
        let pending = self
            .inner
            .questions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        let Some(pending) = pending else {
            return Err(if self.was_resolved(id) {
                RespondError::Conflict
            } else {
                RespondError::NotFound
            });
        };
        self.remember_resolved(id);
        let (dismissed, answers) = match &answer {
            QuestionAnswer::Answered(map) => (false, json!(map)),
            _ => (true, Value::Null),
        };
        self.broadcast_interactive(&json!({
            "type": "question_resolved",
            "id": id,
            "session_id": pending.view.session_id,
            "dismissed": dismissed,
            "answers": answers,
            "decided_by": by,
        }));
        let _ = pending.reply.send(answer);
        Ok(pending.view)
    }

    /// Fail all pending requests for a deleted session.
    pub fn cancel_session(&self, session_id: &str) {
        let approvals: Vec<(String, PendingApproval)> = {
            let mut map = self
                .inner
                .approvals
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let ids: Vec<String> = map
                .iter()
                .filter(|(_, pending)| pending.view.session_id == session_id)
                .map(|(id, _)| id.clone())
                .collect();
            ids.into_iter()
                .filter_map(|id| map.remove(&id).map(|pending| (id, pending)))
                .collect()
        };
        for (id, pending) in approvals {
            self.remember_resolved(&id);
            let _ = pending
                .reply
                .send(ApprovalResponse::deny("session deleted"));
            self.broadcast_interactive(&json!({
                "type": "approval_resolved",
                "id": id,
                "session_id": session_id,
                "decision": "deny",
                "reason": "session deleted",
            }));
        }
        let questions: Vec<(String, PendingQuestion)> = {
            let mut map = self
                .inner
                .questions
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let ids: Vec<String> = map
                .iter()
                .filter(|(_, pending)| pending.view.session_id == session_id)
                .map(|(id, _)| id.clone())
                .collect();
            ids.into_iter()
                .filter_map(|id| map.remove(&id).map(|pending| (id, pending)))
                .collect()
        };
        for (id, pending) in questions {
            self.remember_resolved(&id);
            let _ = pending.reply.send(QuestionAnswer::Unsupported);
            self.broadcast_interactive(&json!({
                "type": "question_resolved",
                "id": id,
                "session_id": session_id,
                "dismissed": true,
                "answers": Value::Null,
                "reason": "session deleted",
            }));
        }
    }
}
