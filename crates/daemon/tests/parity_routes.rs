//! WEB-03 parity routes: meta capabilities, derived workspaces, queue list,
//! goal lifecycle, btw validation, account status/login/logout.

mod common;

use common::{
    HttpRequest, assert_error, assert_ok, client_request, create_session, exchange,
    post_client_json, send, start_daemon,
};
use serde_json::json;

#[tokio::test]
async fn meta_capabilities_workspaces_and_queue_are_exposed() {
    let td = start_daemon().await;
    let meta = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/meta").bearer(td.token()),
        )
        .await,
        200,
    );
    let caps = &meta["capabilities"];
    assert_eq!(caps["terminals"], true);
    assert_eq!(caps["goals"], true);
    assert_eq!(caps["btw"], true);
    assert_eq!(caps["compact"], true);
    assert_eq!(caps["browser"], false);
    assert_eq!(caps["remote_control"], false);
    assert_eq!(caps["web_ui"], false);

    let dir = tempfile::tempdir().unwrap();
    let _created = create_session(&td, td.token(), "Parity workspace").await;
    let work = dir.path().display().to_string();

    // A second session in a concrete work_dir shows up in the derived list.
    let response = post_client_json(
        &td,
        "/api/v1/sessions",
        td.token(),
        "web",
        &json!({ "title": "In dir", "work_dir": work }),
    )
    .await;
    let id = assert_ok(&response, 201)["session"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let workspaces = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/workspaces").bearer(td.token()),
        )
        .await,
        200,
    );
    let rows = workspaces["workspaces"].as_array().unwrap();
    assert!(
        rows.iter()
            .any(|row| row["work_dir"] == work && row["session_count"].as_u64().unwrap() >= 1)
    );

    // Queue list is empty, then admits an item that the list returns.
    let queue = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", &format!("/api/v1/sessions/{id}/queue")).bearer(td.token()),
        )
        .await,
        200,
    );
    assert_eq!(queue["items"], json!([]));
    let admitted = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/queue"),
        td.token(),
        "web",
        &json!({ "text": "later please", "item_id": "q-1" }),
    )
    .await;
    assert_ok(&admitted, 200);
    let listed = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", &format!("/api/v1/sessions/{id}/queue")).bearer(td.token()),
        )
        .await,
        200,
    );
    let items = listed["items"].as_array().unwrap();
    assert!(
        items.iter().any(|item| item["text"] == "later please"),
        "{listed}"
    );
}

#[tokio::test]
async fn goal_lifecycle_btw_validation_and_account_routes() {
    let td = start_daemon().await;
    let id = create_session(&td, td.token(), "Goal session").await;

    let empty = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", &format!("/api/v1/sessions/{id}/goal")).bearer(td.token()),
        )
        .await,
        200,
    );
    assert!(empty["goal"].is_null());

    let created = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/goal"),
        td.token(),
        "web",
        &json!({ "objective": "Ship the web parity program" }),
    )
    .await;
    let created = assert_ok(&created, 200);
    assert_eq!(created["goal"]["objective"], "Ship the web parity program");
    assert_eq!(created["goal"]["status"], "active");

    let paused = send(
        &td,
        client_request(
            "PATCH",
            &format!("/api/v1/sessions/{id}/goal"),
            td.token(),
            "web",
        )
        .json_body(&json!({ "action": "pause", "reason": "break" })),
    )
    .await;
    assert_eq!(assert_ok(&paused, 200)["goal"]["status"], "paused");
    let resumed = send(
        &td,
        client_request(
            "PATCH",
            &format!("/api/v1/sessions/{id}/goal"),
            td.token(),
            "web",
        )
        .json_body(&json!({ "action": "resume" })),
    )
    .await;
    assert_eq!(assert_ok(&resumed, 200)["goal"]["status"], "active");
    let cancelled = send(
        &td,
        client_request(
            "PATCH",
            &format!("/api/v1/sessions/{id}/goal"),
            td.token(),
            "web",
        )
        .json_body(&json!({ "action": "cancel" })),
    )
    .await;
    let cancelled = assert_ok(&cancelled, 200);
    assert!(cancelled["goal"].is_null(), "{cancelled}");

    // Empty /btw fails validation before any provider call.
    let btw = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/btw"),
        td.token(),
        "web",
        &json!({ "prompt": "   " }),
    )
    .await;
    assert_error(&btw, 400, "invalid_request");

    // Read-only cookies cannot run compact/goal mutations.
    let (_, cookie) = exchange(&td, td.token(), Some("read")).await;
    let denied = send(
        &td,
        HttpRequest::new("POST", &format!("/api/v1/sessions/{id}/compact"))
            .cookie(&cookie)
            .header("content-type", "application/json")
            .raw_body(b"{}".to_vec()),
    )
    .await;
    assert_error(&denied, 403, "forbidden_grant");

    let account = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/account").bearer(td.token()),
        )
        .await,
        200,
    );
    assert!(account["region"].is_string());
    assert_eq!(account["has_api_key"], false);

    let logged_in = post_client_json(
        &td,
        "/api/v1/account/login/api-key",
        td.token(),
        "web",
        &json!({ "api_key": "test-platform-key" }),
    )
    .await;
    let logged_in = assert_ok(&logged_in, 200);
    assert_eq!(logged_in["has_api_key"], true);
    assert!(logged_in.get("api_key").is_none(), "secrets never returned");

    let logged_out = assert_ok(
        &send(
            &td,
            HttpRequest::new("POST", "/api/v1/account/logout").bearer(td.token()),
        )
        .await,
        200,
    );
    assert_eq!(logged_out["logged_out"], true);

    let unknown = send(
        &td,
        HttpRequest::new("GET", "/api/v1/account/login/nope").bearer(td.token()),
    )
    .await;
    assert_error(&unknown, 404, "not_found");
}
