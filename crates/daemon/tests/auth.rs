//! Auth matrix: 401/403, grants, session cookie exchange/logout, password and
//! client identity headers.

mod common;

use common::{
    HttpRequest, assert_error, assert_ok, exchange, get, post_json, send, session_cookie_value,
    start_daemon, start_with,
};
use serde_json::json;

#[tokio::test]
async fn unauthenticated_and_invalid_credentials_return_401_envelope() {
    let td = start_daemon().await;
    for path in [
        "/api/v1/meta",
        "/api/v1/version",
        "/api/v1/auth/session",
        "/api/v2/meta",
    ] {
        let response = get(&td, path).await;
        assert_error(&response, 401, "unauthorized");
    }
    let response = send(
        &td,
        HttpRequest::new("POST", "/api/v1/shutdown").bearer("deadbeef"),
    )
    .await;
    assert_error(&response, 401, "unauthorized");
    let response = send(
        &td,
        HttpRequest::new("GET", "/api/v1/meta").bearer("wrong-token"),
    )
    .await;
    assert_error(&response, 401, "unauthorized");
    let response = post_json(&td, "/api/v1/auth/exchange", &json!({"token": "wrong"})).await;
    assert_error(&response, 401, "unauthorized");
    // Health stays public.
    assert_ok(&get(&td, "/healthz").await, 200);
    assert_ok(&get(&td, "/api/v1/health").await, 200);
    // The per-start token authenticates reads.
    let response = send(
        &td,
        HttpRequest::new("GET", "/api/v1/meta").bearer(td.token()),
    )
    .await;
    assert_ok(&response, 200);
}

#[tokio::test]
async fn read_grant_can_read_but_not_logout_or_shutdown() {
    let td = start_daemon().await;
    let (response, cookie) = exchange(&td, td.token(), Some("read")).await;
    let data = assert_ok(&response, 200);
    assert_eq!(data["grant"], "read");
    assert!(data["identity"].is_object());
    assert!(!response.text().contains(td.token()));

    let set_cookie = response.header("set-cookie").expect("set-cookie");
    assert!(set_cookie.starts_with("omnicode_session="), "{set_cookie}");
    assert!(set_cookie.contains("Path=/"), "{set_cookie}");
    assert!(set_cookie.contains("HttpOnly"), "{set_cookie}");
    assert!(set_cookie.contains("SameSite=Strict"), "{set_cookie}");
    assert!(set_cookie.contains("Max-Age=86400"), "{set_cookie}");
    assert_eq!(response.header("cache-control"), Some("no-store"));

    let session = send(
        &td,
        HttpRequest::new("GET", "/api/v1/auth/session").cookie(&cookie),
    )
    .await;
    let data = assert_ok(&session, 200);
    assert_eq!(data["grant"], "read");
    assert_eq!(data["credential"], "session");
    assert_eq!(data["session"], true);

    let meta = send(&td, HttpRequest::new("GET", "/api/v1/meta").cookie(&cookie)).await;
    let data = assert_ok(&meta, 200);
    assert_eq!(data["grant"], "read");
    assert_eq!(data["credential"], "session");

    let logout = send(
        &td,
        HttpRequest::new("POST", "/api/v1/auth/logout").cookie(&cookie),
    )
    .await;
    assert_error(&logout, 403, "forbidden_grant");

    let shutdown = send(
        &td,
        HttpRequest::new("POST", "/api/v1/shutdown").cookie(&cookie),
    )
    .await;
    assert_error(&shutdown, 403, "forbidden_grant");
    assert!(shutdown.text().contains("admin"));

    // Still authenticated after refused shutdown and logout.
    assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/auth/session").cookie(&cookie),
        )
        .await,
        200,
    );
}

#[tokio::test]
async fn interactive_default_grant_can_logout_and_is_revoked() {
    let td = start_daemon().await;
    let response = post_json(
        &td,
        "/api/v1/auth/exchange",
        &json!({ "token": td.token() }),
    )
    .await;
    let data = assert_ok(&response, 200);
    assert_eq!(data["grant"], "interactive");
    let cookie = session_cookie_value(&response);

    let shutdown = send(
        &td,
        HttpRequest::new("POST", "/api/v1/shutdown").cookie(&cookie),
    )
    .await;
    assert_error(&shutdown, 403, "forbidden_grant");
    assert_ok(&get(&td, "/healthz").await, 200);

    let logout = send(
        &td,
        HttpRequest::new("POST", "/api/v1/auth/logout").cookie(&cookie),
    )
    .await;
    let data = assert_ok(&logout, 200);
    assert_eq!(data["logged_out"], true);
    let cleared = logout.header("set-cookie").expect("cleared cookie");
    assert!(cleared.contains("Max-Age=0"), "{cleared}");

    let after = send(
        &td,
        HttpRequest::new("GET", "/api/v1/auth/session").cookie(&cookie),
    )
    .await;
    assert_error(&after, 401, "unauthorized");
}

#[tokio::test]
async fn password_acts_as_admin_and_exchange_never_grants_admin() {
    let td = start_with(|options| {
        options.password = Some("correct horse battery".to_string());
    })
    .await;

    let response = send(
        &td,
        HttpRequest::new("GET", "/api/v1/meta").bearer("correct horse battery"),
    )
    .await;
    let data = assert_ok(&response, 200);
    assert_eq!(data["grant"], "admin");
    assert_eq!(data["credential"], "password");

    let (response, cookie) = exchange(&td, "correct horse battery", Some("interactive")).await;
    assert_ok(&response, 200);
    let session = send(
        &td,
        HttpRequest::new("GET", "/api/v1/auth/session").cookie(&cookie),
    )
    .await;
    assert_eq!(assert_ok(&session, 200)["grant"], "interactive");

    // Exchange can never request admin or an unknown grant.
    let response = post_json(
        &td,
        "/api/v1/auth/exchange",
        &json!({ "token": td.token(), "grant": "admin" }),
    )
    .await;
    assert_error(&response, 400, "invalid_request");
    assert_eq!(response.json()["error"]["details"]["field"], "grant");
    assert_eq!(
        response.json()["error"]["details"]["allowed"],
        json!(["read", "interactive"])
    );

    let response = post_json(
        &td,
        "/api/v1/auth/exchange",
        &json!({ "token": td.token(), "grant": "root" }),
    )
    .await;
    assert_error(&response, 400, "invalid_request");

    let response = send(
        &td,
        HttpRequest::new("GET", "/api/v1/meta").bearer(td.token()),
    )
    .await;
    let data = assert_ok(&response, 200);
    assert_eq!(data["grant"], "admin");
    assert_eq!(data["credential"], "token");
}

#[tokio::test]
async fn client_identity_headers_are_parsed_and_invalid_values_rejected() {
    let td = start_daemon().await;

    // No identity headers -> defaults.
    let (response, _) = exchange(&td, td.token(), Some("read")).await;
    let data = assert_ok(&response, 200);
    assert_eq!(data["identity"]["client_id"], "local");
    assert_eq!(data["identity"]["client_name"], "local");
    assert_eq!(data["identity"]["client_version"], "");
    assert_eq!(data["identity"]["client_ui_mode"], "cli");

    let response = send(
        &td,
        HttpRequest::new("POST", "/api/v1/auth/exchange")
            .header("content-type", "application/json")
            .header("x-omnicode-client-id", "web-1")
            .header("x-omnicode-client-name", "OmniCode Web")
            .header("x-omnicode-client-version", "0.1.0")
            .header("x-omnicode-client-ui-mode", "web")
            .raw_body(
                serde_json::to_vec(&json!({ "token": td.token(), "grant": "read" })).expect("json"),
            ),
    )
    .await;
    let data = assert_ok(&response, 200);
    assert_eq!(data["identity"]["client_id"], "web-1");
    assert_eq!(data["identity"]["client_name"], "OmniCode Web");
    assert_eq!(data["identity"]["client_version"], "0.1.0");
    assert_eq!(data["identity"]["client_ui_mode"], "web");
    let cookie = session_cookie_value(&response);

    let session = send(
        &td,
        HttpRequest::new("GET", "/api/v1/auth/session").cookie(&cookie),
    )
    .await;
    let data = assert_ok(&session, 200);
    assert_eq!(data["identity"]["client_id"], "web-1");
    assert_eq!(data["identity"]["client_ui_mode"], "web");

    // Invalid ui mode is a 400 with field details.
    let response = send(
        &td,
        HttpRequest::new("GET", "/api/v1/meta")
            .bearer(td.token())
            .header("x-omnicode-client-ui-mode", "toaster"),
    )
    .await;
    assert_error(&response, 400, "invalid_request");
    assert_eq!(response.json()["error"]["details"]["field"], "clientUiMode");

    // Oversized identity fields are rejected.
    let long_id = "a".repeat(200);
    let response = send(
        &td,
        HttpRequest::new("GET", "/api/v1/meta")
            .bearer(td.token())
            .header("x-omnicode-client-id", &long_id),
    )
    .await;
    assert_error(&response, 400, "invalid_request");
}

#[tokio::test]
async fn bootstrap_page_serves_fragment_exchange_without_embedding_token() {
    let td = start_daemon().await;
    let response = get(&td, "/").await;
    assert_eq!(response.status, 200);
    assert!(
        response
            .header("content-type")
            .unwrap_or("")
            .starts_with("text/html")
    );
    assert_eq!(response.header("cache-control"), Some("no-store"));
    let body = response.text();
    assert!(body.contains("location.hash"), "{body}");
    assert!(body.contains("history.replaceState"), "{body}");
    assert!(body.contains("/api/v1/auth/exchange"), "{body}");
    assert!(
        !body.contains(td.token()),
        "bootstrap page must not embed token"
    );
    let prefix = &td.token()[..16];
    assert!(
        !body.contains(prefix),
        "bootstrap page must not embed token prefix"
    );
    // The exchange endpoint rejects an unauthenticated request with an envelope.
    let response = post_json(&td, "/api/v1/auth/exchange", &json!({"token": ""})).await;
    assert_error(&response, 401, "unauthorized");
    assert!(response.json().get("data").is_none());
}
