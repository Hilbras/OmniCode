//! WebSocket approval/question decision frame handlers.

use omnicode_sdk::approvals::{ApprovalDecision, ApprovalResponse, QuestionAnswer};
use serde_json::Value;
use tokio::sync::mpsc;

use crate::auth::{AuthContext, Grant};
use crate::routes::ws::{error_frame, send_queued};
use crate::service::parse_answers;
use crate::state::DaemonState;

pub(crate) fn handle_approval_decision(
    state: &DaemonState,
    auth: &AuthContext,
    tx: &mpsc::Sender<Value>,
    frame: &Value,
) -> bool {
    if !auth.grant.at_least(Grant::Interactive) {
        return send_queued(
            tx,
            error_frame(
                "forbidden_grant",
                "approval decisions require the 'interactive' grant",
            ),
        );
    }
    let Some(id) = frame
        .get("id")
        .or_else(|| frame.get("approval_id"))
        .and_then(Value::as_str)
    else {
        return send_queued(
            tx,
            error_frame("invalid_request", "approval decision requires 'id'"),
        );
    };
    let Some(decision) = frame.get("decision").and_then(Value::as_str) else {
        return send_queued(
            tx,
            error_frame("invalid_request", "approval decision requires 'decision'"),
        );
    };
    let decision = match decision {
        "allow" => ApprovalDecision::Allow,
        "allow_session" => ApprovalDecision::AllowSession,
        "deny" => ApprovalDecision::Deny,
        other => {
            return send_queued(
                tx,
                error_frame(
                    "invalid_request",
                    &format!("unknown approval decision '{other}'"),
                ),
            );
        }
    };
    let response = ApprovalResponse {
        decision,
        reason: frame
            .get("reason")
            .and_then(Value::as_str)
            .map(str::to_string),
    };
    match state
        .sessions
        .broker()
        .respond_approval(id, response, &auth.identity)
    {
        Ok(_) => true,
        Err(error) => {
            let mapped = error.into_api("approval");
            send_queued(tx, error_frame(mapped.code.as_str(), &mapped.message))
        }
    }
}

pub(crate) fn handle_question_answer(
    state: &DaemonState,
    auth: &AuthContext,
    tx: &mpsc::Sender<Value>,
    frame: &Value,
) -> bool {
    if !auth.grant.at_least(Grant::Interactive) {
        return send_queued(
            tx,
            error_frame(
                "forbidden_grant",
                "question answers require the 'interactive' grant",
            ),
        );
    }
    let Some(id) = frame.get("id").and_then(Value::as_str) else {
        return send_queued(
            tx,
            error_frame("invalid_request", "question answer requires 'id'"),
        );
    };
    let answer = if frame.get("dismissed").and_then(Value::as_bool) == Some(true) {
        QuestionAnswer::Dismissed
    } else if let Some(answers) = frame.get("answers") {
        match parse_answers(answers) {
            Ok(map) => QuestionAnswer::Answered(map),
            Err(message) => return send_queued(tx, error_frame("invalid_request", &message)),
        }
    } else {
        return send_queued(
            tx,
            error_frame(
                "invalid_request",
                "question answer requires 'answers' or 'dismissed: true'",
            ),
        );
    };
    match state
        .sessions
        .broker()
        .respond_question(id, answer, &auth.identity)
    {
        Ok(_) => true,
        Err(error) => {
            let mapped = error.into_api("question");
            send_queued(tx, error_frame(mapped.code.as_str(), &mapped.message))
        }
    }
}
