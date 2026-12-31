//! WebSocket handshake, ticket single-use, replay/live events, reconnect by
//! seq, multi-client observation and writer rules.

mod common;

use std::time::Duration;

use common::ws::WsClient;
use common::{
    HttpRequest, assert_error, assert_ok, client_request, create_session, exchange,
    post_client_json, send, start_daemon,
};
use serde_json::json;

const WAIT: Duration = Duration::from_secs(2);

#[tokio::test]
async fn ticket_handshake_is_single_use_and_direct_bearer_connects() {
    let td = start_daemon().await;
    // Unauthenticated ticket issue is rejected.
    let denied = post_json_ticket(&td, None).await;
    assert_error(&denied, 401, "unauthorized");

    let ticket = WsClient::ticket(&td, td.token(), Some("web-1")).await;
    assert!(ticket.starts_with("wt-"), "{ticket}");
    let mut client = WsClient::connect_ticket(&td, &ticket)
        .await
        .expect("ticket upgrade");
    client.ready().await;
    client.send_json(&json!({ "type": "ping", "id": 7 })).await;
    let pong = client.recv_type("pong", WAIT).await.expect("pong");
    assert_eq!(pong["id"], 7);

    // Tickets are single use.
    let reused = WsClient::connect_ticket(&td, &ticket)
        .await
        .err()
        .expect("reused ticket must fail");
    assert_eq!(reused.status, 401);
    assert_eq!(reused.json()["error"]["code"], "unauthorized");

    // Direct bearer auth also upgrades without a ticket.
    let mut direct = WsClient::connect_headers(
        &td,
        "/ws",
        &[("authorization", &format!("Bearer {}", td.token()))],
    )
    .await
    .expect("direct auth upgrade");
    direct.ready().await;

    let bad = WsClient::connect_ticket(&td, "wt-deadbeef")
        .await
        .err()
        .expect("unknown ticket must fail");
    assert_eq!(bad.status, 401);
}

async fn post_json_ticket(
    daemon: &common::TestDaemon,
    cookie: Option<&str>,
) -> common::HttpResponse {
    let mut request = HttpRequest::new("POST", "/api/v1/ws/ticket");
    if let Some(cookie) = cookie {
        request = request.cookie(cookie);
    }
    send(daemon, request).await
}

#[tokio::test]
async fn session_lifecycle_over_http_to_ws_and_reconnect_by_seq() {
    let td = start_daemon().await;
    let token = td.token();
    let id = create_session(&td, token, "Streams").await;

    let ticket = WsClient::ticket(&td, token, Some("web-1")).await;
    let mut ws = WsClient::connect_ticket(&td, &ticket)
        .await
        .expect("upgrade");
    ws.ready().await;
    let replay = ws.subscribe(&id, 0).await;
    let replay_kinds: Vec<&str> = replay
        .iter()
        .filter_map(|event| event["kind"].as_str())
        .collect();
    assert!(
        replay_kinds.contains(&"session_created"),
        "{replay_kinds:?}"
    );
    assert_eq!(replay_kinds.last(), Some(&"log_sync"));

    // HTTP prompt is observed live over WS.
    let prompt = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/prompt"),
        token,
        "web-1",
        &json!({ "text": "hello", "wait": true }),
    )
    .await;
    assert_ok(&prompt, 200);
    let event = ws
        .recv_event("prompt_submitted", WAIT)
        .await
        .expect("live event");
    assert_eq!(event["event"]["payload"]["text"], "hello");
    let seq_hello = event["event"]["seq"].as_u64().expect("seq");

    // Unsubscribe stops live delivery.
    ws.send_json(&json!({ "type": "unsubscribe", "session_id": id }))
        .await;
    let unsubscribed = ws
        .recv_type("unsubscribed", WAIT)
        .await
        .expect("unsubscribed");
    assert_eq!(unsubscribed["session_id"], id.as_str());

    // Prompt while disconnected, then reconnect from the last seen seq.
    let prompt2 = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/prompt"),
        token,
        "web-1",
        &json!({ "text": "second", "wait": true }),
    )
    .await;
    assert_ok(&prompt2, 200);
    drop(ws);

    let ticket = WsClient::ticket(&td, token, Some("web-1")).await;
    let mut ws2 = WsClient::connect_ticket(&td, &ticket)
        .await
        .expect("upgrade");
    ws2.ready().await;
    let replay = ws2.subscribe(&id, seq_hello).await;
    let events: Vec<&serde_json::Value> = replay
        .iter()
        .filter(|event| event["kind"] != "log_sync")
        .collect();
    assert_eq!(events.len(), 1, "{replay:?}");
    assert_eq!(events[0]["kind"], "prompt_submitted");
    assert_eq!(events[0]["payload"]["text"], "second");
    assert!(events[0]["seq"].as_u64().unwrap() > seq_hello);

    // A live prompt after reconnect still streams.
    let prompt3 = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/prompt"),
        token,
        "web-1",
        &json!({ "text": "third", "wait": true }),
    )
    .await;
    assert_ok(&prompt3, 200);
    let event = ws2
        .recv_event("prompt_submitted", WAIT)
        .await
        .expect("live event");
    assert_eq!(event["event"]["payload"]["text"], "third");
}

#[tokio::test]
async fn two_clients_observe_and_single_writer_lease_applies() {
    let td = start_daemon().await;
    let token = td.token();
    let id = create_session(&td, token, "Multi").await;

    let ticket_a = WsClient::ticket(&td, token, Some("writer-a")).await;
    let mut ws_a = WsClient::connect_ticket(&td, &ticket_a)
        .await
        .expect("upgrade a");
    ws_a.ready().await;
    ws_a.subscribe(&id, 0).await;
    let ticket_b = WsClient::ticket(&td, token, Some("writer-b")).await;
    let mut ws_b = WsClient::connect_ticket(&td, &ticket_b)
        .await
        .expect("upgrade b");
    ws_b.ready().await;
    ws_b.subscribe(&id, 0).await;

    // A holds the writer lease; B cannot prompt.
    let lease_a = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/lease"),
        token,
        "writer-a",
        &json!({}),
    )
    .await;
    assert_ok(&lease_a, 200);
    let blocked = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/prompt"),
        token,
        "writer-b",
        &json!({ "text": "blocked", "wait": true }),
    )
    .await;
    assert_error(&blocked, 409, "session_busy");

    // A writes; both observers see the event.
    let prompt_a = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/prompt"),
        token,
        "writer-a",
        &json!({ "text": "from-a", "wait": true }),
    )
    .await;
    assert_ok(&prompt_a, 200);
    let event_a = ws_a
        .recv_event("prompt_submitted", WAIT)
        .await
        .expect("a event");
    let event_b = ws_b
        .recv_event("prompt_submitted", WAIT)
        .await
        .expect("b event");
    assert_eq!(event_a["event"]["payload"]["text"], "from-a");
    assert_eq!(event_b["event"]["payload"]["text"], "from-a");
    assert_eq!(event_a["event"]["seq"], event_b["event"]["seq"]);

    // Release; B writes and both observers see it.
    let release = send(
        &td,
        client_request(
            "DELETE",
            &format!("/api/v1/sessions/{id}/lease"),
            token,
            "writer-a",
        ),
    )
    .await;
    assert_ok(&release, 200);
    let prompt_b = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/prompt"),
        token,
        "writer-b",
        &json!({ "text": "from-b", "wait": true }),
    )
    .await;
    assert_ok(&prompt_b, 200);
    let event_a = ws_a
        .recv_event("prompt_submitted", WAIT)
        .await
        .expect("a event");
    let event_b = ws_b
        .recv_event("prompt_submitted", WAIT)
        .await
        .expect("b event");
    assert_eq!(event_a["event"]["payload"]["text"], "from-b");
    assert_eq!(event_b["event"]["payload"]["text"], "from-b");
}

#[tokio::test]
async fn ws_frame_errors_and_read_grant_permissions() {
    let td = start_daemon().await;
    let token = td.token();
    let id = create_session(&td, token, "Frames").await;

    // Read-grant session cookie can open a WS, subscribe, but not decide.
    let (exchange_response, cookie) = exchange(&td, token, Some("read")).await;
    assert_ok(&exchange_response, 200);
    let ticket_response = post_json_ticket(&td, Some(&cookie)).await;
    let ticket = assert_ok(&ticket_response, 200)["ticket"]
        .as_str()
        .expect("ticket")
        .to_string();
    let mut ws = WsClient::connect_ticket(&td, &ticket)
        .await
        .expect("upgrade");
    ws.ready().await;
    ws.subscribe(&id, 0).await;
    ws.send_json(&json!({
        "type": "approval_decision",
        "id": "appr-1",
        "decision": "allow",
    }))
    .await;
    let error = ws
        .recv_type("error", WAIT)
        .await
        .expect("forbidden grant frame");
    assert_eq!(error["code"], "forbidden_grant");

    // Unknown frame types and malformed JSON produce structured error frames.
    ws.send_json(&json!({ "type": "bogus" })).await;
    let error = ws.recv_type("error", WAIT).await.expect("error frame");
    assert_eq!(error["code"], "invalid_request");
    let malformed = encode_text_frame("{not json");
    ws.stream_write(&malformed).await;
    let error = ws.recv_type("error", WAIT).await.expect("json error frame");
    assert_eq!(error["code"], "invalid_json");

    // Unknown session subscribe returns an error frame without closing.
    ws.send_json(&json!({
        "type": "subscribe",
        "session_id": "s-missing",
        "after": 0,
    }))
    .await;
    let error = ws
        .recv_type("error", WAIT)
        .await
        .expect("missing session frame");
    assert_eq!(error["code"], "not_found");
    ws.send_json(&json!({ "type": "ping", "id": "still-open" }))
        .await;
    let pong = ws.recv_type("pong", WAIT).await.expect("pong");
    assert_eq!(pong["id"], "still-open");
}

fn encode_text_frame(text: &str) -> Vec<u8> {
    let payload = text.as_bytes();
    let mut frame = vec![0x81, 0x80 | payload.len() as u8];
    let mask = [1u8, 2, 3, 4];
    frame.extend_from_slice(&mask);
    for (index, byte) in payload.iter().enumerate() {
        frame.push(byte ^ mask[index % 4]);
    }
    frame
}
