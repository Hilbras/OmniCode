//! Terminal frames over `/ws` (spec 0054b R13): attach with a ticket, binary
//! input/output, controller-only input, ticket reuse and detach.

mod common;

use std::time::{Duration, Instant};

use common::ws::WsClient;
use common::{
    TestDaemon, assert_error, assert_ok, client_request, post_client_json, send, start_daemon,
};
use serde_json::{Value, json};

const WAIT: Duration = Duration::from_secs(10);

fn encode(kind: u8, id: &str, tail: &[u8]) -> Vec<u8> {
    let mut out = vec![kind, id.len() as u8];
    out.extend_from_slice(id.as_bytes());
    out.extend_from_slice(tail);
    out
}

fn input(id: &str, text: &str) -> Vec<u8> {
    encode(0x10, id, text.as_bytes())
}

fn decode_output(frame: &[u8]) -> Option<(String, u64, Vec<u8>)> {
    if frame.len() < 2 || frame[0] != 0x01 {
        return None;
    }
    let len = frame[1] as usize;
    let id = String::from_utf8(frame[2..2 + len].to_vec()).ok()?;
    let seq = u64::from_be_bytes(frame[2 + len..10 + len].try_into().ok()?);
    Some((id, seq, frame[10 + len..].to_vec()))
}

async fn spawn(td: &TestDaemon, body: Value) -> String {
    let created = assert_ok(
        &post_client_json(td, "/api/v1/terminals", td.token(), "web", &body).await,
        200,
    );
    created["id"].as_str().expect("id").to_string()
}

async fn ticket(td: &TestDaemon, id: &str, role: &str) -> String {
    let body = assert_ok(
        &post_client_json(
            td,
            &format!("/api/v1/terminals/{id}/tickets"),
            td.token(),
            "web",
            &json!({ "role": role }),
        )
        .await,
        200,
    );
    body["ticket"].as_str().expect("ticket").to_string()
}

async fn connect(td: &TestDaemon, client_id: &str) -> WsClient {
    let ticket = WsClient::ticket(td, td.token(), Some(client_id)).await;
    let mut ws = WsClient::connect_ticket(td, &ticket)
        .await
        .expect("upgrade");
    ws.ready().await;
    ws
}

async fn read_until_output(ws: &mut WsClient, needle: &str) -> Vec<u8> {
    let deadline = Instant::now() + WAIT;
    let mut collected = Vec::new();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(
            !remaining.is_zero(),
            "timed out waiting for {needle:?}: {collected:?}"
        );
        let Some(frame) = ws.recv_binary(remaining).await else {
            continue;
        };
        if let Some((_, _, data)) = decode_output(&frame) {
            collected.extend_from_slice(&data);
            if String::from_utf8_lossy(&collected).contains(needle) {
                return collected;
            }
        }
    }
}

#[tokio::test]
async fn ws_attach_echoes_binary_output_and_replays_from_offset() {
    let td = start_daemon().await;
    let id = spawn(
        &td,
        json!({
            "command": "/bin/sh",
            "args": ["-c", "read line; printf 'echo:%s\\n' \"$line\"; sleep 0.5"],
        }),
    )
    .await;
    let mut ws = connect(&td, "web").await;
    let attach = ticket(&td, &id, "controller").await;
    ws.send_json(&json!({
        "type": "terminal_attach",
        "terminal_id": id,
        "ticket": attach,
        "offset": 0,
    }))
    .await;
    let attached = ws
        .recv_type("terminal_attached", WAIT)
        .await
        .expect("attached");
    assert_eq!(attached["terminal_id"], id.as_str());
    assert_eq!(attached["role"], "controller");
    assert_eq!(attached["snapshot"]["id"], id.as_str());

    ws.send_binary(&input(&id, "hi\n")).await;
    let collected = read_until_output(&mut ws, "echo:hi").await;
    assert!(String::from_utf8_lossy(&collected).contains("echo:hi"));

    // A second connection attaches as observer and replays the tail from 0.
    let mut observer = connect(&td, "other").await;
    let observer_ticket = ticket(&td, &id, "observer").await;
    observer
        .send_json(&json!({
            "type": "terminal_attach",
            "terminal_id": id,
            "ticket": observer_ticket,
            "offset": 0,
        }))
        .await;
    let attached = observer
        .recv_type("terminal_attached", WAIT)
        .await
        .expect("observer attached");
    assert_eq!(attached["role"], "observer");
    // The replayed bytes arrive as one binary frame with seq 0.
    let replay = observer.recv_binary(WAIT).await.expect("replay frame");
    let (replayed_id, seq, data) = decode_output(&replay).expect("output frame");
    assert_eq!(replayed_id, id);
    assert_eq!(seq, 0);
    assert!(String::from_utf8_lossy(&data).contains("echo:hi"));

    // An observer cannot send input: an error frame comes back, not a write.
    observer.send_binary(&input(&id, "nope\n")).await;
    let error = observer
        .recv_type("error", WAIT)
        .await
        .expect("error frame");
    assert_eq!(error["code"], "forbidden_grant");

    // Detach replies terminal_detached and stops forwarding.
    ws.send_json(&json!({ "type": "terminal_detach", "terminal_id": id }))
        .await;
    let detached = ws
        .recv_type("terminal_detached", WAIT)
        .await
        .expect("detached");
    assert_eq!(detached["terminal_id"], id.as_str());
}

#[tokio::test]
async fn ws_ticket_reuse_and_unknown_terminals_are_rejected() {
    let td = start_daemon().await;
    let id = spawn(
        &td,
        json!({ "command": "/bin/sh", "args": ["-c", "sleep 20"] }),
    )
    .await;
    let mut ws = connect(&td, "web").await;
    let attach = ticket(&td, &id, "controller").await;
    ws.send_json(&json!({
        "type": "terminal_attach",
        "terminal_id": id,
        "ticket": attach.clone(),
    }))
    .await;
    let _ = ws
        .recv_type("terminal_attached", WAIT)
        .await
        .expect("attached");

    // Reusing the ticket on another connection is rejected with an error frame.
    let mut second = connect(&td, "second").await;
    second
        .send_json(&json!({
            "type": "terminal_attach",
            "terminal_id": id,
            "ticket": attach,
        }))
        .await;
    let error = second.recv_type("error", WAIT).await.expect("error frame");
    assert_eq!(error["code"], "unauthorized");

    // A ticket issued for one terminal cannot attach another (term-999):
    // the mismatch is refused before any terminal lookup.
    let bogus_ticket = ticket(&td, &id, "observer").await;
    second
        .send_json(&json!({
            "type": "terminal_attach",
            "terminal_id": "term-999",
            "ticket": bogus_ticket,
        }))
        .await;
    let error = second.recv_type("error", WAIT).await.expect("error frame");
    assert_eq!(error["code"], "invalid_request");

    // Binary input to an unattached terminal is refused (not the controller).
    second.send_binary(&input("term-999", "x")).await;
    let error = second.recv_type("error", WAIT).await.expect("error frame");
    assert_eq!(error["code"], "forbidden_grant");

    // A malformed binary frame is an invalid_request error, connection stays open.
    second.send_binary(&[0x7f, 0x01]).await;
    let error = second.recv_type("error", WAIT).await.expect("error frame");
    assert_eq!(error["code"], "invalid_request");
    let pong = {
        second.send_json(&json!({ "type": "ping", "id": 1 })).await;
        second.recv_type("pong", WAIT).await.expect("pong")
    };
    assert_eq!(pong["id"], 1);

    // Unknown keys in the new frames are rejected with a path.
    second
        .send_json(
            &json!({ "type": "terminal_attach", "terminal_id": id, "ticket": "x", "bogus": 1 }),
        )
        .await;
    let error = second.recv_type("error", WAIT).await.expect("error frame");
    assert_eq!(error["path"], "/bogus");
    let _ = assert_error;
    let _ = client_request;
    let _ = send;
}
