//! Exclusive writer lease and multi-client single-writer rules.

mod common;

use common::{
    HttpRequest, assert_error, assert_ok, client_request, create_session, post_client_json, send,
    start_daemon,
};
use serde_json::json;

#[tokio::test]
async fn writer_lease_blocks_other_clients_and_releases() {
    let td = start_daemon().await;
    let token = td.token();
    let id = create_session(&td, token, "Lease").await;

    let lease_a = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/lease"),
        token,
        "writer-a",
        &json!({}),
    )
    .await;
    let lease = assert_ok(&lease_a, 200)["lease"].clone();
    assert_eq!(lease["client_id"], "writer-a");
    assert!(lease["lease_id"].as_str().unwrap().starts_with("l-"));
    assert!(lease["expires_at_ms"].as_u64().unwrap() > 0);

    // Other client cannot acquire or prompt.
    let lease_b = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/lease"),
        token,
        "writer-b",
        &json!({}),
    )
    .await;
    assert_error(&lease_b, 409, "session_busy");
    let prompt_b = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/prompt"),
        token,
        "writer-b",
        &json!({ "text": "blocked", "wait": true }),
    )
    .await;
    assert_error(&prompt_b, 409, "session_busy");

    // Lease holder can prompt; session view exposes the lease.
    let prompt_a = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/prompt"),
        token,
        "writer-a",
        &json!({ "text": "mine", "wait": true }),
    )
    .await;
    assert_ok(&prompt_a, 200);
    let view = assert_ok(
        &send(
            &td,
            client_request("GET", &format!("/api/v1/sessions/{id}"), token, "writer-b"),
        )
        .await,
        200,
    );
    assert_eq!(view["session"]["lease"]["client_id"], "writer-a");

    // Non-holder cannot release; holder can.
    let release_b = send(
        &td,
        client_request(
            "DELETE",
            &format!("/api/v1/sessions/{id}/lease"),
            token,
            "writer-b",
        ),
    )
    .await;
    assert_error(&release_b, 409, "conflict");
    let release_a = send(
        &td,
        client_request(
            "DELETE",
            &format!("/api/v1/sessions/{id}/lease"),
            token,
            "writer-a",
        ),
    )
    .await;
    assert_eq!(assert_ok(&release_a, 200)["released"], true);

    // B can now write; only the holder can release B's lease.
    let lease_b = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/lease"),
        token,
        "writer-b",
        &json!({}),
    )
    .await;
    assert_ok(&lease_b, 200);
    let prompt_b = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/prompt"),
        token,
        "writer-b",
        &json!({ "text": "now allowed", "wait": true }),
    )
    .await;
    assert_ok(&prompt_b, 200);
    let other_release = send(
        &td,
        HttpRequest::new("DELETE", &format!("/api/v1/sessions/{id}/lease")).bearer(token),
    )
    .await;
    assert_error(&other_release, 409, "conflict");
    let holder_release = send(
        &td,
        client_request(
            "DELETE",
            &format!("/api/v1/sessions/{id}/lease"),
            token,
            "writer-b",
        ),
    )
    .await;
    assert_eq!(assert_ok(&holder_release, 200)["released"], true);
    let lease_none = send(
        &td,
        client_request(
            "DELETE",
            &format!("/api/v1/sessions/{id}/lease"),
            token,
            "writer-a",
        ),
    )
    .await;
    assert_eq!(assert_ok(&lease_none, 200)["released"], false);
}
