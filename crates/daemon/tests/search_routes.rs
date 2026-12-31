//! Search route (spec 0025e R45): the kernel index plus the live tail of an
//! open session, filters and grants.

mod common;

use common::{
    HttpRequest, assert_error, assert_ok, client_request, create_session, exchange,
    post_client_json, send, start_daemon,
};
use serde_json::json;

fn get_path(td: &common::TestDaemon, path: &str) -> HttpRequest {
    client_request("GET", path, td.token(), "web")
}

#[tokio::test]
async fn search_finds_indexed_and_live_tail_events() {
    let td = start_daemon().await;
    let id = create_session(&td, td.token(), "Searchable").await;
    for text in ["alpha beta", "gamma delta"] {
        assert_ok(
            &post_client_json(
                &td,
                &format!("/api/v1/sessions/{id}/prompt"),
                td.token(),
                "web",
                &json!({ "text": text, "wait": true }),
            )
            .await,
            200,
        );
    }

    let found = assert_ok(
        &send(&td, get_path(&td, "/api/v1/search?text=beta")).await,
        200,
    );
    assert_eq!(found["query"], "beta");
    assert!(
        found["hits"]
            .as_array()
            .is_some_and(|hits| !hits.is_empty())
    );
    assert_eq!(found["hits"][0]["kind"], "prompt_submitted");

    let scoped = assert_ok(
        &send(
            &td,
            get_path(&td, &format!("/api/v1/search?text=delta&session_id={id}")),
        )
        .await,
        200,
    );
    // Snippets carry highlight markers around the matched term.
    let snippet = scoped["hits"][0]["snippet"].as_str().unwrap_or("");
    assert!(
        snippet.contains("gamma") && snippet.contains("delta"),
        "{snippet}"
    );
    let other = send(
        &td,
        get_path(&td, "/api/v1/search?text=delta&session_id=s-other"),
    )
    .await;
    assert_eq!(other.status, 404, "{}", other.text());

    let kind = assert_ok(
        &send(&td, get_path(&td, "/api/v1/search?text=beta&kind=user")).await,
        200,
    );
    assert!(!kind["hits"].as_array().unwrap().is_empty());
    assert_error(
        &send(&td, get_path(&td, "/api/v1/search?text=x&kind=robot")).await,
        400,
        "invalid_request",
    );
    assert_error(
        &send(&td, get_path(&td, "/api/v1/search")).await,
        400,
        "invalid_request",
    );
    let limited = assert_ok(
        &send(&td, get_path(&td, "/api/v1/search?text=beta&limit=1")).await,
        200,
    );
    assert_eq!(limited["limit"], 1);
    // Read-only sessions may search.
    let (exchange_response, cookie) = exchange(&td, td.token(), Some("read")).await;
    assert_ok(&exchange_response, 200);
    assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/search?text=beta").cookie(&cookie),
        )
        .await,
        200,
    );
}
