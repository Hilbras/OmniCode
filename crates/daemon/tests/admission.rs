//! Admission middleware tests: Host/Origin allowlists, CORS, body limits,
//! rate limiting, request ids, fallback envelopes and version/meta routes.

mod common;

use common::{
    HttpRequest, assert_error, assert_ok, get, post_json, send, start_daemon, start_with,
};
use serde_json::json;

#[tokio::test]
async fn host_allowlist_is_exact_and_lowercase_only() {
    let td = start_daemon().await;
    let ok = send(
        &td,
        HttpRequest::new("GET", "/healthz").header("host", &td.host_header()),
    )
    .await;
    assert_ok(&ok, 200);
    let localhost = send(
        &td,
        HttpRequest::new("GET", "/healthz").header("host", &format!("LOCALHOST:{}", td.port())),
    )
    .await;
    assert_ok(&localhost, 200);

    let bads = vec![
        "evil.example".to_string(),
        format!("127.0.0.1:{}", td.port() + 1),
        "127.0.0.1".to_string(),
        format!("{}x", td.host_header()),
        format!("evil.{}", td.host_header()),
    ];
    for bad in &bads {
        let response = send(&td, HttpRequest::new("GET", "/healthz").header("host", bad)).await;
        assert_error(&response, 403, "host_not_allowed");
    }

    // Configured extra host is exact (with port).
    let td2 = start_with(|options| {
        options.config.allowed_hosts = vec!["daemon.local:9000".to_string()];
    })
    .await;
    let response = send(
        &td2,
        HttpRequest::new("GET", "/healthz").header("host", "daemon.local:9000"),
    )
    .await;
    assert_ok(&response, 200);
    let response = send(
        &td2,
        HttpRequest::new("GET", "/healthz").header("host", "daemon.local"),
    )
    .await;
    assert_error(&response, 403, "host_not_allowed");
}

#[tokio::test]
async fn origin_allowlist_and_cors_preflight_are_exact() {
    let td = start_daemon().await;
    let origin = td.origin();

    let response = send(
        &td,
        HttpRequest::new("GET", "/healthz").header("origin", &origin),
    )
    .await;
    assert_ok(&response, 200);
    assert_eq!(
        response.header("access-control-allow-origin"),
        Some(origin.as_str())
    );
    assert_eq!(response.header("vary"), Some("Origin"));
    assert_eq!(
        response.header("access-control-allow-credentials"),
        Some("true")
    );

    let bads = vec![
        "https://evil.example".to_string(),
        format!("http://127.0.0.1:{}", td.port() + 1),
        format!("{origin}/"),
        "null".to_string(),
    ];
    for bad in &bads {
        let response = send(
            &td,
            HttpRequest::new("GET", "/healthz").header("origin", bad),
        )
        .await;
        assert_error(&response, 403, "origin_not_allowed");
        assert!(response.header("access-control-allow-origin").is_none());
    }

    // Preflight for an allowed origin needs no credentials.
    let preflight = send(
        &td,
        HttpRequest::new("OPTIONS", "/api/v1/meta")
            .header("origin", &origin)
            .header("access-control-request-method", "POST")
            .header(
                "access-control-request-headers",
                "authorization, content-type",
            ),
    )
    .await;
    assert_eq!(preflight.status, 204);
    assert_eq!(
        preflight.header("access-control-allow-origin"),
        Some(origin.as_str())
    );
    assert!(
        preflight
            .header("access-control-allow-methods")
            .expect("allow methods")
            .contains("POST")
    );
    assert!(
        preflight
            .header("access-control-allow-headers")
            .expect("allow headers")
            .contains("authorization")
    );
    assert_eq!(preflight.header("access-control-max-age"), Some("600"));
    assert!(preflight.header("x-request-id").is_some());

    let preflight = send(
        &td,
        HttpRequest::new("OPTIONS", "/api/v1/meta").header("origin", "https://evil.example"),
    )
    .await;
    assert_error(&preflight, 403, "origin_not_allowed");

    let td2 = start_with(|options| {
        options.config.allowed_origins = vec!["http://app.local:8080".to_string()];
    })
    .await;
    let response = send(
        &td2,
        HttpRequest::new("GET", "/healthz").header("origin", "http://app.local:8080"),
    )
    .await;
    assert_ok(&response, 200);
    assert_eq!(
        response.header("access-control-allow-origin"),
        Some("http://app.local:8080")
    );
}

#[tokio::test]
async fn body_limit_returns_413_for_declared_and_streaming_oversize() {
    let td = start_with(|options| {
        options.config.max_body_bytes = 128;
    })
    .await;

    // Declared content-length above the limit is rejected early.
    let response = send(
        &td,
        HttpRequest::new("POST", "/api/v1/auth/exchange")
            .header("content-type", "application/json")
            .header("content-length", "129")
            .raw_body(vec![b'{'; 129]),
    )
    .await;
    assert_error(&response, 413, "body_too_large");
    assert_eq!(response.json()["error"]["details"]["limit"], 128);

    // Streaming chunked body above the limit is rejected by the body limit.
    let big = serde_json::to_vec(&json!({ "token": "x".repeat(200) })).expect("json");
    assert!(big.len() > 128);
    let chunked = format!(
        "{:x}\r\n{}\r\n0\r\n\r\n",
        big.len(),
        String::from_utf8_lossy(&big)
    );
    let response = send(
        &td,
        HttpRequest::new("POST", "/api/v1/auth/exchange")
            .header("content-type", "application/json")
            .header("transfer-encoding", "chunked")
            .raw_body(chunked.into_bytes()),
    )
    .await;
    assert_error(&response, 413, "body_too_large");

    // Exactly at the limit reaches the handler (invalid JSON).
    let response = send(
        &td,
        HttpRequest::new("POST", "/api/v1/auth/exchange")
            .header("content-type", "application/json")
            .raw_body(vec![b' '; 128]),
    )
    .await;
    assert_error(&response, 400, "invalid_json");

    // A valid small exchange still works.
    let body = serde_json::to_vec(&json!({ "token": td.token(), "grant": "read" })).expect("json");
    assert!(body.len() <= 128, "valid body len {}", body.len());
    let response = send(
        &td,
        HttpRequest::new("POST", "/api/v1/auth/exchange")
            .header("content-type", "application/json")
            .raw_body(body),
    )
    .await;
    assert_ok(&response, 200);
}

#[tokio::test]
async fn invalid_json_and_content_type_map_to_structured_errors() {
    let td = start_daemon().await;

    let response = send(
        &td,
        HttpRequest::new("POST", "/api/v1/auth/exchange")
            .header("content-type", "application/json")
            .raw_body(b"{".to_vec()),
    )
    .await;
    assert_error(&response, 400, "invalid_json");

    let response = send(
        &td,
        HttpRequest::new("POST", "/api/v1/auth/exchange").raw_body(b"{}".to_vec()),
    )
    .await;
    assert_error(&response, 400, "invalid_request");

    let response = send(
        &td,
        HttpRequest::new("POST", "/api/v1/auth/exchange")
            .header("content-type", "text/plain")
            .raw_body(b"{}".to_vec()),
    )
    .await;
    assert_error(&response, 400, "invalid_request");

    // Schema mismatch (missing token) is invalid JSON body shape.
    let response = post_json(&td, "/api/v1/auth/exchange", &json!({"grant": "read"})).await;
    assert_error(&response, 400, "invalid_json");
}

#[tokio::test]
async fn rate_limit_returns_429_with_retry_after_and_keys_by_credential() {
    let td = start_with(|options| {
        options.config.rate_limit_per_second = 1;
        options.config.rate_limit_burst = 2;
    })
    .await;

    let request = || HttpRequest::new("GET", "/healthz").header("authorization", "Bearer client-a");
    assert_ok(&send(&td, request()).await, 200);
    assert_ok(&send(&td, request()).await, 200);
    let limited = send(&td, request()).await;
    assert_error(&limited, 429, "rate_limited");
    let retry_after: u64 = limited
        .header("retry-after")
        .expect("retry-after header")
        .parse()
        .expect("integer retry-after");
    assert!(retry_after >= 1);

    // Another credential has an independent bucket.
    let other = HttpRequest::new("GET", "/healthz").header("authorization", "Bearer client-b");
    assert_ok(&send(&td, other).await, 200);
    // Anonymous has its own bucket.
    assert_ok(&get(&td, "/healthz").await, 200);

    // Disabled limiter never rejects.
    let td2 = start_with(|options| {
        options.config.rate_limit_per_second = 0;
        options.config.rate_limit_burst = 0;
    })
    .await;
    for _ in 0..10 {
        assert_ok(&get(&td2, "/healthz").await, 200);
    }
}

#[tokio::test]
async fn request_ids_are_echoed_or_generated_and_fallbacks_use_envelopes() {
    let td = start_daemon().await;

    let response = send(
        &td,
        HttpRequest::new("GET", "/healthz").header("x-request-id", "client-req-1"),
    )
    .await;
    assert_ok(&response, 200);
    assert_eq!(response.json()["request_id"], "client-req-1");
    assert_eq!(response.header("x-request-id"), Some("client-req-1"));

    // Missing request id is generated as 16 hex chars.
    let response = get(&td, "/healthz").await;
    let generated = response
        .header("x-request-id")
        .expect("generated id")
        .to_string();
    assert_eq!(generated.len(), 16, "{generated}");
    assert!(generated.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_ok(&response, 200);
    assert_eq!(response.json()["request_id"], generated);

    // Invalid request id is replaced, never echoed.
    let response = send(
        &td,
        HttpRequest::new("GET", "/healthz").header("x-request-id", "bad id!"),
    )
    .await;
    assert_ok(&response, 200);
    assert_ne!(response.header("x-request-id"), Some("bad id!"));

    // Unknown route / wrong method / auth errors all use envelopes.
    let response = get(&td, "/api/v1/nope").await;
    assert_error(&response, 404, "not_found");
    let response = post_json(&td, "/healthz", &json!({})).await;
    assert_error(&response, 405, "method_not_allowed");
    let response = send(
        &td,
        HttpRequest::new("GET", "/api/v1/meta").header("x-request-id", "req-401"),
    )
    .await;
    assert_error(&response, 401, "unauthorized");
    assert_eq!(response.json()["request_id"], "req-401");
    assert_eq!(response.header("x-request-id"), Some("req-401"));
}

#[tokio::test]
async fn version_meta_and_v2_skeleton_report_protocol_and_identity() {
    let td = start_daemon().await;
    let version = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/version").bearer(td.token()),
        )
        .await,
        200,
    );
    assert_eq!(version["protocol"], omnicode_protocol::PROTOCOL_VERSION);
    assert_eq!(version["wire"], omnicode_protocol::WIRE_VERSION);
    assert_eq!(version["package"], env!("CARGO_PKG_VERSION"));

    let meta = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/meta").bearer(td.token()),
        )
        .await,
        200,
    );
    assert_eq!(
        meta["version"]["protocol"],
        omnicode_protocol::PROTOCOL_VERSION
    );
    assert_eq!(meta["version"]["wire"], omnicode_protocol::WIRE_VERSION);
    assert_eq!(meta["api"]["v1"], true);
    assert_eq!(meta["api"]["v2"], true);
    assert_eq!(meta["home"], td.home_dir().display().to_string());
    assert_eq!(meta["grant"], "admin");
    assert_eq!(meta["credential"], "token");
    assert_eq!(meta["identity"]["client_ui_mode"], "cli");
    assert!(meta["started_at_ms"].as_i64().expect("started_at_ms") > 0);

    let v2 = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v2/meta").bearer(td.token()),
        )
        .await,
        200,
    );
    assert_eq!(v2["api_version"], "v2");
    assert_eq!(
        v2["version"]["protocol"],
        omnicode_protocol::PROTOCOL_VERSION
    );
}
