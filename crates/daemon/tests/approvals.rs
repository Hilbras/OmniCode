//! Approval/question broker integration: routes to connected interactive WS
//! clients, first decision wins, fallback deny/unsupported, answers recorded.

mod common;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use common::ws::WsClient;
use common::{
    HttpRequest, TestDaemon, assert_error, assert_ok, create_session, send, start_daemon,
};
use omnicode_daemon::service::ask_question_recorded;
use omnicode_sdk::approvals::{
    ApprovalDecision, ApprovalRequest, QuestionAnswer, QuestionItem, QuestionOption,
    QuestionRequest,
};
use serde_json::{Value, json};

const WAIT: Duration = Duration::from_secs(2);

fn approval_request(session_id: &str) -> ApprovalRequest {
    ApprovalRequest {
        tool_call_id: "call-1".into(),
        tool_name: "Bash".into(),
        action: "run command — echo hi".into(),
        args: json!({ "command": "echo hi" }),
        session_id: Some(session_id.to_string()),
        turn_id: None,
    }
}

fn question_request() -> QuestionRequest {
    QuestionRequest {
        tool_call_id: "call-q".into(),
        questions: vec![QuestionItem {
            question: "Pick?".into(),
            header: "Choice".into(),
            body: String::new(),
            options: vec![QuestionOption {
                label: "A".into(),
                description: "First".into(),
            }],
            multi_select: false,
            other_label: String::new(),
            other_description: String::new(),
        }],
    }
}

async fn connect(daemon: &TestDaemon, client_id: &str) -> WsClient {
    let ticket = WsClient::ticket(daemon, daemon.token(), Some(client_id)).await;
    let mut ws = WsClient::connect_ticket(daemon, &ticket)
        .await
        .expect("upgrade");
    ws.ready().await;
    ws
}

#[tokio::test]
async fn approval_round_trip_over_ws_first_decision_wins() {
    let td = start_daemon().await;
    let token = td.token();
    let id = create_session(&td, token, "Approvals").await;
    let mut ws_a = connect(&td, "web-a").await;
    let mut ws_b = connect(&td, "web-b").await;

    let broker = td.daemon.state().sessions.broker().clone();
    let sid = id.clone();
    let worker = std::thread::spawn(move || broker.approval(&sid, approval_request(&sid)));

    let request_a = ws_a
        .recv_type("approval_request", WAIT)
        .await
        .expect("approval_request on a");
    let request_b = ws_b
        .recv_type("approval_request", WAIT)
        .await
        .expect("approval_request on b");
    let approval_id = request_a["request"]["id"]
        .as_str()
        .expect("approval id")
        .to_string();
    assert_eq!(request_b["request"]["id"], approval_id.as_str());
    assert_eq!(request_a["request"]["session_id"], id.as_str());
    assert_eq!(request_a["request"]["tool_name"], "Bash");
    assert_eq!(request_a["request"]["action"], "run command — echo hi");
    assert_eq!(request_a["request"]["args"]["command"], "echo hi");
    assert!(request_a["request"]["expires_at_ms"].as_u64().unwrap() > 0);

    let pending = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/approvals").bearer(token),
        )
        .await,
        200,
    );
    assert_eq!(pending["approvals"][0]["id"], approval_id.as_str());

    // A decides allow_session; both clients receive approval_resolved.
    ws_a.send_json(&json!({
        "type": "approval_decision",
        "id": approval_id,
        "decision": "allow_session",
        "reason": "ok",
    }))
    .await;
    let resolved_a = ws_a
        .recv_type("approval_resolved", WAIT)
        .await
        .expect("resolved a");
    let resolved_b = ws_b
        .recv_type("approval_resolved", WAIT)
        .await
        .expect("resolved b");
    assert_eq!(resolved_a["decision"], "allow_session");
    assert_eq!(resolved_a["reason"], "ok");
    assert_eq!(resolved_a["decided_by"]["client_id"], "web-a");
    assert_eq!(resolved_b["id"], approval_id.as_str());
    let response = worker.join().expect("worker");
    assert_eq!(response.decision, ApprovalDecision::AllowSession);
    assert_eq!(response.reason.as_deref(), Some("ok"));

    // Second decision (HTTP) loses with 409 conflict; pending list is empty.
    let late = send(
        &td,
        HttpRequest::new("POST", &format!("/api/v1/approvals/{approval_id}"))
            .bearer(token)
            .header("content-type", "application/json")
            .raw_body(serde_json::to_vec(&json!({ "decision": "allow" })).unwrap()),
    )
    .await;
    assert_error(&late, 409, "conflict");
    let pending = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/approvals").bearer(token),
        )
        .await,
        200,
    );
    assert_eq!(pending["approvals"].as_array().unwrap().len(), 0);

    // HTTP deny path also resolves the waiting handler.
    let broker = td.daemon.state().sessions.broker().clone();
    let sid = id.clone();
    let worker = std::thread::spawn(move || broker.approval(&sid, approval_request(&sid)));
    let request = ws_a
        .recv_type("approval_request", WAIT)
        .await
        .expect("second approval_request");
    let second_id = request["request"]["id"].as_str().expect("id").to_string();
    let denied = send(
        &td,
        HttpRequest::new("POST", &format!("/api/v1/approvals/{second_id}"))
            .bearer(token)
            .header("content-type", "application/json")
            .raw_body(serde_json::to_vec(&json!({ "decision": "deny", "reason": "no" })).unwrap()),
    )
    .await;
    assert_eq!(assert_ok(&denied, 200)["resolved"], true);
    let response = worker.join().expect("worker");
    assert_eq!(response.decision, ApprovalDecision::Deny);
    assert_eq!(response.reason.as_deref(), Some("no"));
    let resolved = ws_b
        .recv_type("approval_resolved", WAIT)
        .await
        .expect("resolved");
    assert_eq!(resolved["decision"], "deny");

    // Invalid decision values are rejected with the envelope.
    let invalid = send(
        &td,
        HttpRequest::new("POST", "/api/v1/approvals/nope")
            .bearer(token)
            .header("content-type", "application/json")
            .raw_body(serde_json::to_vec(&json!({ "decision": "maybe" })).unwrap()),
    )
    .await;
    assert_error(&invalid, 400, "invalid_request");
    let missing = send(
        &td,
        HttpRequest::new("POST", "/api/v1/approvals/appr-missing")
            .bearer(token)
            .header("content-type", "application/json")
            .raw_body(serde_json::to_vec(&json!({ "decision": "allow" })).unwrap()),
    )
    .await;
    assert_error(&missing, 404, "not_found");
}

#[tokio::test]
async fn approval_without_interactive_clients_denies_immediately() {
    let td = start_daemon().await;
    let token = td.token();
    let id = create_session(&td, token, "NoClients").await;
    let broker = td.daemon.state().sessions.broker().clone();
    let started = Instant::now();
    let response = broker.approval(&id, approval_request(&id));
    assert_eq!(response.decision, ApprovalDecision::Deny);
    assert!(
        response
            .reason
            .unwrap_or_default()
            .contains("no interactive client"),
        "fallback deny reason"
    );
    assert!(started.elapsed() < Duration::from_millis(500));

    // A read-only WS connection does not count as interactive either.
    let (exchange_response, cookie) = common::exchange(&td, token, Some("read")).await;
    assert_ok(&exchange_response, 200);
    let ticket_response = send(
        &td,
        HttpRequest::new("POST", "/api/v1/ws/ticket").cookie(&cookie),
    )
    .await;
    let ticket = assert_ok(&ticket_response, 200)["ticket"]
        .as_str()
        .expect("ticket")
        .to_string();
    let mut read_ws = WsClient::connect_ticket(&td, &ticket)
        .await
        .expect("upgrade");
    read_ws.ready().await;
    let broker = td.daemon.state().sessions.broker().clone();
    let response = broker.approval(&id, approval_request(&id));
    assert_eq!(response.decision, ApprovalDecision::Deny);
    assert!(
        response
            .reason
            .unwrap_or_default()
            .contains("no interactive")
    );
}

#[tokio::test]
async fn question_round_trip_records_answers_and_dismissal() {
    let td = start_daemon().await;
    let token = td.token();
    let id = create_session(&td, token, "Questions").await;

    // No interactive client → Unsupported and no recorded answer.
    let runtime = td.daemon.state().sessions.runtime(&id).expect("runtime");
    let broker = td.daemon.state().sessions.broker().clone();
    let unsupported = ask_question_recorded(&broker, &runtime.handle, &id, question_request());
    assert_eq!(unsupported, QuestionAnswer::Unsupported);

    let mut ws = connect(&td, "desktop").await;
    let broker = td.daemon.state().sessions.broker().clone();
    let handle = runtime.handle.clone();
    let sid = id.clone();
    let worker = std::thread::spawn(move || {
        ask_question_recorded(&broker, &handle, &sid, question_request())
    });
    let request = ws
        .recv_type("question_request", WAIT)
        .await
        .expect("question_request");
    assert_eq!(request["request"]["session_id"], id.as_str());
    assert_eq!(request["request"]["questions"][0]["question"], "Pick?");
    let question_id = request["request"]["id"].as_str().expect("id").to_string();
    let pending = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/questions").bearer(token),
        )
        .await,
        200,
    );
    assert_eq!(pending["questions"][0]["id"], question_id.as_str());

    ws.send_json(&json!({
        "type": "question_answer",
        "id": question_id,
        "answers": { "Pick?": "A" },
    }))
    .await;
    let resolved = ws
        .recv_type("question_resolved", WAIT)
        .await
        .expect("question_resolved");
    assert_eq!(resolved["dismissed"], false);
    assert_eq!(resolved["answers"]["Pick?"], "A");
    assert_eq!(resolved["decided_by"]["client_id"], "desktop");
    let mut expected = BTreeMap::new();
    expected.insert("Pick?".to_string(), "A".to_string());
    assert_eq!(
        worker.join().expect("worker"),
        QuestionAnswer::Answered(expected)
    );

    // Answer was recorded as a durable note event.
    let events = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", &format!("/api/v1/sessions/{id}/events?kinds=note"))
                .bearer(token),
        )
        .await,
        200,
    );
    let recorded = events["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["payload"]["question_answered"].is_object())
        .expect("question_answered note");
    assert_eq!(
        recorded["payload"]["question_answered"]["answers"]["Pick?"],
        "A"
    );
    assert_eq!(recorded["payload"]["question_answered"]["dismissed"], false);

    // Late HTTP answer loses with 409 conflict.
    let late = send(
        &td,
        HttpRequest::new("POST", &format!("/api/v1/questions/{question_id}"))
            .bearer(token)
            .header("content-type", "application/json")
            .raw_body(serde_json::to_vec(&json!({ "dismissed": true })).unwrap()),
    )
    .await;
    assert_error(&late, 409, "conflict");

    // Dismissal via HTTP.
    let runtime = td.daemon.state().sessions.runtime(&id).expect("runtime");
    let broker = td.daemon.state().sessions.broker().clone();
    let handle = runtime.handle.clone();
    let sid = id.clone();
    let worker = std::thread::spawn(move || {
        ask_question_recorded(&broker, &handle, &sid, question_request())
    });
    let request = ws
        .recv_type("question_request", WAIT)
        .await
        .expect("second question_request");
    let second_id = request["request"]["id"].as_str().expect("id").to_string();
    let dismissed = send(
        &td,
        HttpRequest::new("POST", &format!("/api/v1/questions/{second_id}"))
            .bearer(token)
            .header("content-type", "application/json")
            .raw_body(serde_json::to_vec(&json!({ "dismissed": true })).unwrap()),
    )
    .await;
    assert_eq!(assert_ok(&dismissed, 200)["resolved"], true);
    assert_eq!(worker.join().expect("worker"), QuestionAnswer::Dismissed);
    let resolved = ws
        .recv_type("question_resolved", WAIT)
        .await
        .expect("question_resolved dismissed");
    assert_eq!(resolved["dismissed"], true);
    assert_eq!(resolved["answers"], Value::Null);

    let bad_body = send(
        &td,
        HttpRequest::new("POST", "/api/v1/questions/q-missing")
            .bearer(token)
            .header("content-type", "application/json")
            .raw_body(serde_json::to_vec(&json!({})).unwrap()),
    )
    .await;
    assert_error(&bad_body, 400, "invalid_request");
}
