//! Broker unit-style integration tests: first decision wins, timeout/deny
//! fallback, question dismissal and answer parsing.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use omnicode_daemon::service::{Broker, RespondError, parse_answers};
use omnicode_daemon::{ClientIdentity, Grant};
use omnicode_sdk::approvals::{
    ApprovalDecision, ApprovalRequest, ApprovalResponse, QuestionAnswer, QuestionRequest,
};
use serde_json::{Value, json};
use tokio::sync::mpsc::error::TryRecvError;

fn approval_request() -> ApprovalRequest {
    ApprovalRequest {
        tool_call_id: "call-1".into(),
        tool_name: "Bash".into(),
        action: "run command".into(),
        args: json!({ "command": "echo hi" }),
        session_id: Some("s-1".into()),
        turn_id: None,
    }
}

/// Poll a connection's control path; every broadcast must be valid JSON.
fn next_frame(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<std::sync::Arc<str>>,
    ms: u64,
) -> Option<Value> {
    let deadline = Instant::now() + Duration::from_millis(ms);
    loop {
        match rx.try_recv() {
            Ok(text) => return Some(serde_json::from_str(&text).expect("frame is JSON")),
            Err(TryRecvError::Disconnected) => return None,
            Err(TryRecvError::Empty) => {}
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn approval_without_clients_denies_and_round_trip_first_wins() {
    let broker = Broker::new(2000);
    let denied = broker.approval("s-1", approval_request());
    assert_eq!(denied.decision, ApprovalDecision::Deny);
    assert!(denied.reason.unwrap_or_default().contains("no interactive"));

    // A read-only connection does not count as interactive.
    let (read_tx, _read_rx) = tokio::sync::mpsc::unbounded_channel();
    broker.register(Grant::Read, ClientIdentity::default(), read_tx);
    let denied = broker.approval("s-1", approval_request());
    assert_eq!(denied.decision, ApprovalDecision::Deny);

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let by = ClientIdentity {
        client_id: "web-1".into(),
        ..ClientIdentity::default()
    };
    broker.register(Grant::Interactive, by.clone(), tx);
    let worker = {
        let broker = broker.clone();
        std::thread::spawn(move || broker.approval("s-1", approval_request()))
    };
    let request = next_frame(&mut rx, 1000).expect("approval_request frame");
    assert_eq!(request["type"], "approval_request");
    let id = request["request"]["id"].as_str().expect("id").to_string();
    assert_eq!(broker.pending_approvals().len(), 1);

    let view = broker
        .respond_approval(&id, ApprovalResponse::allow_session(), &by)
        .expect("first response wins");
    assert_eq!(view.session_id, "s-1");
    let response = worker.join().expect("worker");
    assert_eq!(response.decision, ApprovalDecision::AllowSession);
    assert!(matches!(
        broker.respond_approval(&id, ApprovalResponse::deny("late"), &by),
        Err(RespondError::Conflict)
    ));
    assert!(broker.pending_approvals().is_empty());
    let resolved = next_frame(&mut rx, 1000).expect("approval_resolved frame");
    assert_eq!(resolved["type"], "approval_resolved");
    assert_eq!(resolved["decision"], "allow_session");
    assert_eq!(resolved["decided_by"]["client_id"], "web-1");
    assert!(matches!(
        broker.respond_approval("missing", ApprovalResponse::allow(), &by),
        Err(RespondError::NotFound)
    ));
}

#[test]
fn approval_timeout_denies_and_broadcasts_resolution() {
    let broker = Broker::new(30);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    broker.register(Grant::Interactive, ClientIdentity::default(), tx);
    let worker = {
        let broker = broker.clone();
        std::thread::spawn(move || broker.approval("s-1", approval_request()))
    };
    let request = next_frame(&mut rx, 1000).expect("approval_request frame");
    let id = request["request"]["id"].as_str().expect("id").to_string();
    let response = worker.join().expect("worker");
    assert_eq!(response.decision, ApprovalDecision::Deny);
    assert!(response.reason.unwrap_or_default().contains("timed out"));
    assert!(broker.pending_approvals().is_empty());
    let resolved = next_frame(&mut rx, 1000).expect("approval_resolved frame");
    assert_eq!(resolved["type"], "approval_resolved");
    assert_eq!(resolved["decision"], "deny");
    assert_eq!(resolved["timed_out"], true);
    assert!(matches!(
        broker.respond_approval(&id, ApprovalResponse::allow(), &ClientIdentity::default()),
        Err(RespondError::Conflict)
    ));
}

#[test]
fn question_round_trip_dismissal_and_no_client_fallback() {
    let broker = Broker::new(2000);
    let request = QuestionRequest {
        tool_call_id: "call-q".into(),
        questions: Vec::new(),
    };
    assert_eq!(
        broker.question("s-1", request.clone()),
        QuestionAnswer::Unsupported
    );
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let by = ClientIdentity {
        client_id: "desktop".into(),
        ..ClientIdentity::default()
    };
    broker.register(Grant::Interactive, by.clone(), tx);

    let worker = {
        let broker = broker.clone();
        let request = request.clone();
        std::thread::spawn(move || broker.question("s-1", request))
    };
    let frame = next_frame(&mut rx, 1000).expect("question_request frame");
    assert_eq!(frame["type"], "question_request");
    let id = frame["request"]["id"].as_str().expect("id").to_string();
    assert_eq!(broker.pending_questions().len(), 1);
    let mut answers = BTreeMap::new();
    answers.insert("Which?".to_string(), "A".to_string());
    broker
        .respond_question(&id, QuestionAnswer::Answered(answers.clone()), &by)
        .expect("first answer wins");
    assert_eq!(
        worker.join().expect("worker"),
        QuestionAnswer::Answered(answers)
    );
    assert!(matches!(
        broker.respond_question(&id, QuestionAnswer::Dismissed, &by),
        Err(RespondError::Conflict)
    ));
    let resolved = next_frame(&mut rx, 1000).expect("question_resolved frame");
    assert_eq!(resolved["type"], "question_resolved");
    assert_eq!(resolved["answers"]["Which?"], "A");

    let worker = {
        let broker = broker.clone();
        std::thread::spawn(move || broker.question("s-1", request))
    };
    let frame = next_frame(&mut rx, 1000).expect("second question_request");
    let id = frame["request"]["id"].as_str().expect("id").to_string();
    broker
        .respond_question(&id, QuestionAnswer::Dismissed, &by)
        .expect("dismiss");
    assert_eq!(worker.join().expect("worker"), QuestionAnswer::Dismissed);
    let resolved = next_frame(&mut rx, 1000).expect("question_resolved frame");
    assert_eq!(resolved["dismissed"], true);
    assert_eq!(resolved["answers"], Value::Null);
}

#[test]
fn cancel_session_denies_pending_requests_for_that_session_only() {
    let broker = Broker::new(2000);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    broker.register(Grant::Interactive, ClientIdentity::default(), tx);
    let worker = {
        let broker = broker.clone();
        std::thread::spawn(move || broker.approval("s-delete", approval_request()))
    };
    let request = next_frame(&mut rx, 1000).expect("approval_request");
    assert_eq!(request["request"]["session_id"], "s-delete");
    broker.cancel_session("s-delete");
    let response = worker.join().expect("worker");
    assert_eq!(response.decision, ApprovalDecision::Deny);
    assert!(response.reason.unwrap_or_default().contains("deleted"));
    assert!(broker.pending_approvals().is_empty());
    let resolved = next_frame(&mut rx, 1000).expect("approval_resolved");
    assert_eq!(resolved["reason"], "session deleted");
}

#[test]
fn answers_parser_requires_string_values() {
    let parsed = parse_answers(&json!({ "Q": "A" })).expect("valid");
    assert_eq!(parsed.get("Q").map(String::as_str), Some("A"));
    assert!(parse_answers(&json!(["A"])).is_err());
    assert!(parse_answers(&json!({ "Q": 1 })).is_err());
}
