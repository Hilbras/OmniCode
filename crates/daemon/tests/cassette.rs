//! Cassette replay (spec 0025c): a scripted HTTP + WebSocket flow runs against
//! a fresh daemon and its redacted transcript must match the committed
//! cassette exactly. `OMNICODE_DAEMON_RECORD=1` re-records instead.

mod common;

use std::time::Duration;

use common::cassette::{self, Cassette, Step};
use common::sim::Sim;
use serde_json::json;

/// Create a session over HTTP, subscribe over WS, replay history, run a
/// prompt, stream its events live, then page over HTTP.
async fn prompt_flow(sim: &mut Sim) {
    let created = sim
        .http(
            "web",
            "POST",
            "/api/v1/sessions",
            Some(json!({ "title": "Cassette" })),
        )
        .await;
    assert!(created["session"]["id"].is_string(), "{created}");
    let id = sim.session(1).to_string();

    sim.ws_connect("web").await;
    sim.ws_send(
        "web",
        json!({ "type": "subscribe", "session_id": id, "after": 0 }),
    )
    .await;
    sim.ws_expect("web", "subscribed").await;
    sim.ws_expect_event("web", "session_created").await;
    sim.ws_expect_event("web", "log_sync").await;

    sim.http(
        "web",
        "POST",
        &format!("/api/v1/sessions/{id}/prompt"),
        Some(json!({ "text": "Say hi.", "wait": true })),
    )
    .await;
    sim.ws_expect_event("web", "prompt_submitted").await;
    sim.ws_drain("web").await;

    sim.http(
        "tui",
        "GET",
        &format!("/api/v1/sessions/{id}/messages"),
        None,
    )
    .await;
    sim.http(
        "tui",
        "GET",
        &format!("/api/v1/sessions/{id}/events?kinds=prompt_submitted"),
        None,
    )
    .await;
    sim.http("tui", "GET", &format!("/api/v1/sessions/{id}"), None)
        .await;
}

#[tokio::test]
async fn prompt_flow_cassette_replays_exactly() {
    let mut sim = Sim::start("prompt-flow").await;
    prompt_flow(&mut sim).await;
    let recorded = sim.finish();
    assert!(recorded.steps.len() >= 8, "{}", cassette::pretty(&recorded));
    let path = cassette::replay_or_record(&recorded)
        .unwrap_or_else(|error| panic!("cassette drift: {error}"));
    assert!(path.ends_with("prompt-flow.json"));
}

#[test]
fn cassette_drift_names_the_first_diverging_step() {
    let committed = std::fs::read_to_string(cassette::fixtures_dir().join("prompt-flow.json"))
        .expect("committed cassette");
    let expected: Cassette = serde_json::from_str(&committed).expect("valid cassette");
    assert!(expected.compare(&expected.clone()).is_ok());

    // A changed HTTP status is drift at that step.
    let mut replayed = expected.clone();
    if let Some(Step::Http { status, .. }) = replayed
        .steps
        .iter_mut()
        .find(|step| matches!(step, Step::Http { .. }))
    {
        *status = 500;
    }
    let error = expected
        .compare(&replayed)
        .expect_err("status drift detected");
    assert!(error.contains("differs"), "{error}");

    // A changed frame field is drift too.
    let mut replayed = expected.clone();
    if let Some(Step::WsRecv { frame, .. }) = replayed
        .steps
        .iter_mut()
        .find(|step| matches!(step, Step::WsRecv { .. }))
    {
        frame["type"] = json!("bogus");
    }
    assert!(expected.compare(&replayed).is_err());

    // Missing and extra steps are reported with their index.
    let mut shorter = expected.clone();
    shorter.steps.pop();
    let error = expected.compare(&shorter).expect_err("missing step");
    assert!(error.contains("missing in replay"), "{error}");
    let mut longer = expected.clone();
    longer.steps.push(longer.steps[0].clone());
    let error = expected.compare(&longer).expect_err("extra step");
    assert!(error.contains("unexpected step"), "{error}");
}

#[test]
fn redactor_hides_tokens_ids_and_clocks() {
    let mut redactor = cassette::Redactor::new("s3cret", std::path::Path::new("/tmp/home-9"));
    assert_eq!(
        redactor.normalize("Bearer s3cret at /tmp/home-9/x"),
        "Bearer <token> at <home>/x"
    );
    assert_eq!(redactor.normalize("wt-0123456789abcdef"), "<ticket>");
    redactor.learn(&json!({ "session": { "id": "s-abc", "title": "t" } }));
    redactor.learn(&json!({ "sessions": [{ "id": "s-abc" }, { "id": "s-def" }] }));
    assert_eq!(redactor.sessions().len(), 2);
    assert_eq!(
        redactor.normalize("/api/v1/sessions/s-def/prompt"),
        "/api/v1/sessions/<session:2>/prompt"
    );
    let redacted = redactor.redact(&json!({
        "id": "s-abc",
        "ts": 17,
        "hash": "abc",
        "nested": { "request_id": "r1", "keep": 5 },
    }));
    assert_eq!(redacted["id"], "<session:1>");
    assert_eq!(redacted["ts"], "<ts>");
    assert_eq!(redacted["hash"], "<hash>");
    assert_eq!(redacted["nested"]["request_id"], "<request_id>");
    assert_eq!(redacted["nested"]["keep"], 5);
}

/// Linux autotuning ceiling for TCP send buffers (`net.ipv4.tcp_wmem` max);
/// the kernel default of 4 MiB when it cannot be read.
fn tcp_wmem_max() -> usize {
    std::fs::read_to_string("/proc/sys/net/ipv4/tcp_wmem")
        .ok()
        .and_then(|text| text.split_whitespace().nth(2)?.parse().ok())
        .unwrap_or(4 * 1024 * 1024)
}

/// A subscriber that stops reading is evicted with `subscriber_overflow` once
/// its bounded queue fills; a fast subscriber on the same session keeps
/// receiving every event. The idle client never reads during the flood, so the
/// daemon's socket write stalls on the kernel send buffer (bounded by
/// `tcp_wmem`) and the queue behind it fills: the flood covers that buffer plus
/// one frame in flight, the four queued ones and a margin.
#[tokio::test]
async fn slow_websocket_subscriber_is_evicted_and_fast_one_keeps_receiving() {
    use common::ws::WsClient;
    use common::{HttpRequest, assert_ok, send, start_with};

    let td = start_with(|options| {
        options.feed_capacity = Some(4);
    })
    .await;
    let token = td.token();
    let response = send(
        &td,
        HttpRequest::new("POST", "/api/v1/sessions")
            .bearer(token)
            .header("x-omnicode-client-id", "web")
            .json_body(&json!({ "title": "Slow" })),
    )
    .await;
    let id = assert_ok(&response, 201)["session"]["id"]
        .as_str()
        .expect("session")
        .to_string();

    // A fixed, moderate window: small enough to stall, large enough that the
    // final drain of the stalled bytes stays quick.
    let ticket = WsClient::ticket(&td, token, Some("idle")).await;
    let mut idle = WsClient::connect_ticket_small_buffer(&td, &ticket, 256 * 1024)
        .await
        .expect("upgrade");
    idle.ready().await;
    idle.send_json(&json!({ "type": "subscribe", "session_id": id, "after": 0 }))
        .await;
    let _ = idle.recv_type("subscribed", Duration::from_secs(2)).await;

    let ticket = WsClient::ticket(&td, token, Some("fast")).await;
    let mut fast = WsClient::connect_ticket(&td, &ticket)
        .await
        .expect("upgrade");
    fast.ready().await;
    fast.send_json(&json!({ "type": "subscribe", "session_id": id, "after": 0 }))
        .await;
    let _ = fast.recv_type("subscribed", Duration::from_secs(2)).await;

    let text_len = 1024 * 1024;
    let flood = 5 + (tcp_wmem_max() + 2 * 1024 * 1024) / text_len + 2;
    let text = "x".repeat(text_len);
    // Drain the fast reader while the idle one stays unread.
    let mut received = 0usize;
    for n in 0..flood {
        let body = json!({ "text": text, "item_id": format!("item-{n}") });
        let response = send(
            &td,
            HttpRequest::new("POST", &format!("/api/v1/sessions/{id}/queue"))
                .bearer(token)
                .header("x-omnicode-client-id", "web")
                .json_body(&body),
        )
        .await;
        assert_ok(&response, 200);
        // Read whatever is already queued for the fast reader.
        while let Some(frame) = fast.recv_json(Duration::from_millis(5)).await {
            if frame["type"] == "event" && frame["event"]["kind"] == "inbox_enqueued" {
                received += 1;
            }
        }
    }
    // Let the fast reader catch up on the rest.
    for _ in 0..flood {
        let Some(frame) = fast.recv_json(Duration::from_secs(2)).await else {
            break;
        };
        if frame["type"] == "event" && frame["event"]["kind"] == "inbox_enqueued" {
            received += 1;
        }
    }
    assert_eq!(received, flood, "fast subscriber received every event");

    // Only now does the idle reader start reading: it drains the frames it
    // had accepted, then meets the eviction error and a closed socket.
    let mut overflow = None;
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while overflow.is_none() && std::time::Instant::now() < deadline {
        if let Some(frame) = idle.recv_json(Duration::from_millis(500)).await
            && frame["type"] == "error"
        {
            overflow = Some(frame);
        }
    }
    let overflow = overflow.expect("idle subscriber is evicted with an error frame");
    assert_eq!(overflow["code"], "subscriber_overflow");
    assert!(
        overflow["message"]
            .as_str()
            .unwrap()
            .contains("exceeded 4 queued events")
    );
    // The connection is closed after the failure surfaces.
    assert!(idle.recv_json(Duration::from_secs(2)).await.is_none());
}
