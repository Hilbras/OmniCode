//! Real provider turn through the daemon (spec 0056 R6–R7): mock SSE provider
//! + SDK/agent loop + kernel + HTTP/WS + late replay + multi-turn history.

mod common;

use common::provider::{MockProvider, text_step};
use common::turn::{
    WAIT, connect_ws, create_session, entries, event_kinds, start_daemon_with_provider,
};
use common::ws::WsClient;
use common::{HttpRequest, assert_ok, post_client_json, send};
use serde_json::json;

#[tokio::test]
async fn real_provider_turn_streams_persists_exports_and_replays() {
    let provider = MockProvider::start(vec![
        text_step("CHK_FULL_TURN"),
        text_step("CHK_SECOND_TURN"),
    ]);
    let (td, work) = start_daemon_with_provider(&provider, "yolo", false).await;
    let id = create_session(&td, &work, "Full turn").await;
    let mut ws = connect_ws(&td, &id).await;

    let path = format!("/api/v1/sessions/{id}/prompt");
    let first = post_client_json(
        &td,
        &path,
        td.token(),
        "web",
        &json!({ "text": "CHK_PROMPT_ONE", "wait": true }),
    )
    .await;
    let data = assert_ok(&first, 200);
    assert_eq!(data["turn"]["session_id"], id);
    let turn_events = data["turn"]["events"].as_array().expect("turn events");
    assert!(
        turn_events.iter().any(|event| {
            event["kind"] == "assistant_message" && event["payload"]["text"] == "CHK_FULL_TURN"
        }),
        "{data}"
    );

    // Live WebSocket stream received the real turn events.
    let mut saw_prompt = false;
    loop {
        let frame = ws
            .recv_json(WAIT)
            .await
            .unwrap_or_else(|| panic!("live ws timed out (saw_prompt={saw_prompt})"));
        if frame["type"] == "event" {
            let kind = frame["event"]["kind"].as_str().unwrap_or("");
            if kind == "prompt_submitted" {
                saw_prompt = true;
            }
            if kind == "assistant_message" {
                assert_eq!(frame["event"]["payload"]["text"], "CHK_FULL_TURN");
                break;
            }
        }
    }
    assert!(saw_prompt, "live ws missed prompt_submitted");

    // The provider actually saw the prompt and tool schema.
    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    let first_request = requests[0].to_string();
    assert!(first_request.contains("CHK_PROMPT_ONE"), "{first_request}");
    assert!(first_request.contains("\"tools\""), "{first_request}");

    // Paged transcript and raw events contain both sides of the turn.
    let messages = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", &format!("/api/v1/sessions/{id}/messages")).bearer(td.token()),
        )
        .await,
        200,
    );
    let rows = entries(&messages);
    assert!(
        rows.iter()
            .any(|entry| entry["role"] == "user" && entry["text"] == "CHK_PROMPT_ONE"),
        "{messages}"
    );
    assert!(
        rows.iter()
            .any(|entry| entry["role"] == "assistant" && entry["text"] == "CHK_FULL_TURN"),
        "{messages}"
    );
    let events = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", &format!("/api/v1/sessions/{id}/events")).bearer(td.token()),
        )
        .await,
        200,
    );
    let kinds = event_kinds(&events["events"]);
    assert!(
        kinds.iter().any(|kind| kind == "prompt_submitted"),
        "{kinds:?}"
    );
    assert!(
        kinds.iter().any(|kind| kind == "assistant_message"),
        "{kinds:?}"
    );

    let exported = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", &format!("/api/v1/sessions/{id}/export")).bearer(td.token()),
        )
        .await,
        200,
    );
    assert!(exported["document"].to_string().contains(&id), "{exported}");
    let runtime = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", &format!("/api/v1/sessions/{id}/runtime")).bearer(td.token()),
        )
        .await,
        200,
    );
    assert_eq!(runtime["prompt_running"], false);

    // A late subscriber replays the durable assistant event from seq 0.
    let ticket = WsClient::ticket(&td, td.token(), Some("late")).await;
    let mut late = WsClient::connect_ticket(&td, &ticket)
        .await
        .expect("late ws upgrade");
    late.ready().await;
    let replay = late.subscribe(&id, 0).await;
    assert!(
        replay.iter().any(|event| {
            event["kind"] == "assistant_message" && event["payload"]["text"] == "CHK_FULL_TURN"
        }),
        "{replay:?}"
    );

    // Second turn: provider request history includes turn 1, transcript has both.
    let second = post_client_json(
        &td,
        &path,
        td.token(),
        "web",
        &json!({ "text": "CHK_PROMPT_TWO", "wait": true }),
    )
    .await;
    assert_ok(&second, 200);
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    let second_request = requests[1].to_string();
    assert!(
        second_request.contains("CHK_PROMPT_ONE"),
        "{second_request}"
    );
    assert!(second_request.contains("CHK_FULL_TURN"), "{second_request}");
    assert!(
        second_request.contains("CHK_PROMPT_TWO"),
        "{second_request}"
    );
    let messages = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", &format!("/api/v1/sessions/{id}/messages")).bearer(td.token()),
        )
        .await,
        200,
    );
    let rows = entries(&messages);
    assert!(
        rows.iter()
            .any(|entry| entry["role"] == "assistant" && entry["text"] == "CHK_SECOND_TURN"),
        "{messages}"
    );
}
