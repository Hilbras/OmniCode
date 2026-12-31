//! Terminal routes (spec 0054b): persistent PTY echo, rows, replay, resize,
//! single-use attach tickets, controller promotion and grants.

mod common;

use common::{
    HttpRequest, HttpResponse, TestDaemon, assert_error, assert_ok, client_request, exchange,
    post_client_json, send, start_daemon,
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn get_path(td: &TestDaemon, path: &str) -> HttpRequest {
    client_request("GET", path, td.token(), "web")
}

async fn spawn(td: &TestDaemon, body: Value) -> Value {
    assert_ok(
        &post_client_json(td, "/api/v1/terminals", td.token(), "web", &body).await,
        200,
    )
}

async fn ticket(td: &TestDaemon, id: &str, role: &str) -> Value {
    assert_ok(
        &post_client_json(
            td,
            &format!("/api/v1/terminals/{id}/tickets"),
            td.token(),
            "web",
            &json!({ "role": role }),
        )
        .await,
        200,
    )
}

async fn attach(td: &TestDaemon, id: &str, ticket: &str, client: &str) -> HttpResponse {
    send(
        td,
        client_request(
            "POST",
            &format!("/api/v1/terminals/{id}/attach"),
            td.token(),
            "web",
        )
        .header("content-type", "application/json")
        .raw_body(serde_json::to_vec(&json!({ "ticket": ticket, "client": client })).unwrap()),
    )
    .await
}

async fn wait_text(td: &TestDaemon, id: &str, needle: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let snapshot = assert_ok(
            &send(td, get_path(td, &format!("/api/v1/terminals/{id}"))).await,
            200,
        );
        if snapshot["text"].as_str().unwrap_or("").contains(needle) {
            return snapshot;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {needle:?}: {snapshot}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn terminal_routes_echo_resize_rows_replay_and_close() {
    let td = start_daemon().await;
    let created = spawn(
        &td,
        json!({
            "command": "/bin/sh",
            "args": ["-c", "read line; printf 'echo:%s\\n' \"$line\"; sleep 0.5"],
            "rows": 6,
            "cols": 30,
        }),
    )
    .await;
    let id = created["id"].as_str().expect("id").to_string();
    assert!(id.starts_with("term-"), "{id}");
    assert_eq!(created["rows"], 6);
    assert_eq!(created["cols"], 30);
    assert_eq!(created["status"]["state"], "running");

    let listed = assert_ok(&send(&td, get_path(&td, "/api/v1/terminals")).await, 200);
    assert_eq!(listed["terminals"].as_array().map(Vec::len), Some(1));

    let written = assert_ok(
        &post_client_json(
            &td,
            &format!("/api/v1/terminals/{id}/input"),
            td.token(),
            "web",
            &json!({ "text": "hi\n" }),
        )
        .await,
        200,
    );
    assert_eq!(written["written"], 3);
    wait_text(&td, &id, "echo:hi").await;

    let rows = assert_ok(
        &send(
            &td,
            get_path(&td, &format!("/api/v1/terminals/{id}/rows?start=0&count=3")),
        )
        .await,
        200,
    );
    assert_eq!(rows["total"], 6);
    assert_eq!(rows["rows"].as_array().map(Vec::len), Some(3));

    let resized = assert_ok(
        &post_client_json(
            &td,
            &format!("/api/v1/terminals/{id}/resize"),
            td.token(),
            "web",
            &json!({ "rows": 8, "cols": 40 }),
        )
        .await,
        200,
    );
    assert_eq!(resized["rows"], 8);
    assert!(!resized["checkpoint"].as_str().unwrap_or("").is_empty());
    let snapshot = wait_text(&td, &id, "echo:hi").await;
    assert_eq!(
        (snapshot["rows"].as_u64(), snapshot["cols"].as_u64()),
        (Some(8), Some(40))
    );

    let replay = assert_ok(
        &send(
            &td,
            get_path(&td, &format!("/api/v1/terminals/{id}/replay?offset=0")),
        )
        .await,
        200,
    );
    assert!(replay["next_offset"].as_u64().unwrap_or(0) > 0);
    assert!(!replay["data"].as_array().expect("data").is_empty());
    // Reconnect: snapshot + replay from the end offset yields nothing new.
    let end = replay["next_offset"].as_u64().unwrap();
    let empty = assert_ok(
        &send(
            &td,
            get_path(&td, &format!("/api/v1/terminals/{id}/replay?offset={end}")),
        )
        .await,
        200,
    );
    assert_eq!(empty["data"], json!([]));

    let closed = assert_ok(
        &send(
            &td,
            HttpRequest::new("DELETE", &format!("/api/v1/terminals/{id}"))
                .bearer(td.token())
                .header("x-omnicode-client-id", "web"),
        )
        .await,
        200,
    );
    assert_eq!(closed["deleted"], id.as_str());
    assert_error(
        &send(&td, get_path(&td, &format!("/api/v1/terminals/{id}"))).await,
        404,
        "not_found",
    );
    // Closing again is idempotent.
    assert_ok(
        &send(
            &td,
            HttpRequest::new("DELETE", &format!("/api/v1/terminals/{id}"))
                .bearer(td.token())
                .header("x-omnicode-client-id", "web"),
        )
        .await,
        200,
    );

    // Read sessions can read terminals but not create or write.
    let (exchange_response, cookie) = exchange(&td, td.token(), Some("read")).await;
    assert_ok(&exchange_response, 200);
    assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/terminals").cookie(&cookie),
        )
        .await,
        200,
    );
    let denied = send(
        &td,
        HttpRequest::new("POST", "/api/v1/terminals")
            .cookie(&cookie)
            .header("content-type", "application/json")
            .raw_body(b"{\"command\":\"/bin/sh\"}".to_vec()),
    )
    .await;
    assert_error(&denied, 403, "forbidden_grant");
}

#[tokio::test]
async fn tickets_are_single_use_and_promotion_demotes_the_controller() {
    let td = start_daemon().await;
    let created = spawn(
        &td,
        json!({ "command": "/bin/sh", "args": ["-c", "sleep 20"] }),
    )
    .await;
    let id = created["id"].as_str().expect("id").to_string();

    let first = ticket(&td, &id, "controller").await;
    assert_eq!(first["expires_in_ms"], 30_000);
    let ticket_a = first["ticket"].as_str().expect("ticket").to_string();
    let attached = assert_ok(&attach(&td, &id, &ticket_a, "a").await, 200);
    assert_eq!(attached["role"], "controller");
    assert_eq!(attached["snapshot"]["id"], id.as_str());
    // Reusing the ticket is rejected.
    let reused = attach(&td, &id, &ticket_a, "a").await;
    assert_error(&reused, 401, "unauthorized");

    // Second controller request is demoted to observer while a is controller.
    let ticket_b = ticket(&td, &id, "controller").await["ticket"]
        .as_str()
        .unwrap()
        .to_string();
    let attached_b = assert_ok(&attach(&td, &id, &ticket_b, "b").await, 200);
    assert_eq!(attached_b["role"], "observer");

    let ticket_c = ticket(&td, &id, "observer").await["ticket"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ok(&attach(&td, &id, &ticket_c, "c").await, 200);

    // Promote c: c is controller, a stays attached as observer.
    let promoted = assert_ok(
        &post_client_json(
            &td,
            &format!("/api/v1/terminals/{id}/promote"),
            td.token(),
            "web",
            &json!({ "client": "c" }),
        )
        .await,
        200,
    );
    assert_eq!(promoted["role"], "controller");
    assert_eq!(promoted["controller"], "c");
    let observers: Vec<&str> = promoted["observers"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        observers.contains(&"a") && observers.contains(&"b"),
        "{observers:?}"
    );
    let unknown = post_client_json(
        &td,
        &format!("/api/v1/terminals/{id}/promote"),
        td.token(),
        "web",
        &json!({ "client": "nobody" }),
    )
    .await;
    assert_error(&unknown, 404, "not_found");

    let detached = assert_ok(
        &post_client_json(
            &td,
            &format!("/api/v1/terminals/{id}/detach"),
            td.token(),
            "web",
            &json!({ "client": "a" }),
        )
        .await,
        200,
    );
    assert_eq!(detached["detached"], true);

    // A ticket issued for another terminal cannot attach here.
    let other = spawn(
        &td,
        json!({ "command": "/bin/sh", "args": ["-c", "sleep 20"] }),
    )
    .await;
    let other_id = other["id"].as_str().unwrap().to_string();
    let foreign = ticket(&td, &other_id, "observer").await["ticket"]
        .as_str()
        .unwrap()
        .to_string();
    let mismatch = attach(&td, &id, &foreign, "d").await;
    assert_error(&mismatch, 400, "invalid_request");
    assert_error(
        &post_client_json(
            &td,
            "/api/v1/terminals/term-999/tickets",
            td.token(),
            "web",
            &json!({}),
        )
        .await,
        404,
        "not_found",
    );
    let _ = other_id;
}

#[tokio::test]
async fn terminal_input_validation_and_unknown_ids() {
    let td = start_daemon().await;
    let created = spawn(
        &td,
        json!({ "command": "/bin/sh", "args": ["-c", "read line; printf 'b64:%s\\n' \"$line\"; sleep 0.5"] }),
    )
    .await;
    let id = created["id"].as_str().unwrap().to_string();

    let neither = post_client_json(
        &td,
        &format!("/api/v1/terminals/{id}/input"),
        td.token(),
        "web",
        &json!({}),
    )
    .await;
    assert_error(&neither, 400, "invalid_request");
    let both = post_client_json(
        &td,
        &format!("/api/v1/terminals/{id}/input"),
        td.token(),
        "web",
        &json!({ "text": "a", "data_base64": "YQ==" }),
    )
    .await;
    assert_error(&both, 400, "invalid_request");
    // Base64 input ("ok\n").
    let encoded = assert_ok(
        &post_client_json(
            &td,
            &format!("/api/v1/terminals/{id}/input"),
            td.token(),
            "web",
            &json!({ "data_base64": "b2sK" }),
        )
        .await,
        200,
    );
    assert_eq!(encoded["written"], 3);
    wait_text(&td, &id, "b64:ok").await;

    let invalid_size = post_client_json(
        &td,
        &format!("/api/v1/terminals/{id}/resize"),
        td.token(),
        "web",
        &json!({ "rows": 0, "cols": 10 }),
    )
    .await;
    assert_error(&invalid_size, 400, "invalid_request");

    for path in [
        "/api/v1/terminals/term-999",
        "/api/v1/terminals/term-999/rows",
        "/api/v1/terminals/term-999/replay",
    ] {
        assert_error(&send(&td, get_path(&td, path)).await, 404, "not_found");
    }
    let unknown_input = post_client_json(
        &td,
        "/api/v1/terminals/term-999/input",
        td.token(),
        "web",
        &json!({ "text": "x" }),
    )
    .await;
    assert_error(&unknown_input, 404, "not_found");
}
