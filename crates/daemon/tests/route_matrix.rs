//! Full route/auth/method matrix (spec 0056 R3–R4): every operation declared
//! in the OpenAPI route table is exercised against the live axum router.

mod common;

use common::{HttpRequest, TestDaemon, assert_error, assert_ok, exchange, send, start_with};
use omnicode_daemon::auth::Grant;
use omnicode_daemon::openapi::Access;
use omnicode_daemon::openapi_routes::routes;
use serde_json::Value;

fn concrete(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut chars = path.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '{' {
            let mut name = String::new();
            for next in chars.by_ref() {
                if next == '}' {
                    break;
                }
                name.push(next);
            }
            // `{turn}` is extracted as `u64` before the handler runs; other
            // path params are opaque strings.
            out.push_str(if name == "turn" { "1" } else { "x" });
        } else {
            out.push(ch);
        }
    }
    out
}

async fn request(
    td: &TestDaemon,
    method: &str,
    path: &str,
    cookie: Option<&str>,
) -> common::HttpResponse {
    let mut req = HttpRequest::new(&method.to_ascii_uppercase(), path);
    if let Some(cookie) = cookie {
        req = req.cookie(cookie);
    }
    send(td, req).await
}

fn error_code(response: &common::HttpResponse) -> String {
    response.json()["error"]["code"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

#[tokio::test]
async fn every_openapi_operation_is_mounted_and_guarded_by_its_grant() {
    // Hundreds of requests in one burst: disable the per-credential bucket.
    let td = start_with(|options| {
        options.config.rate_limit_per_second = 0;
        options.config.rate_limit_burst = 0;
    })
    .await;
    let (_, read_cookie) = exchange(&td, td.token(), Some("read")).await;
    assert!(!read_cookie.is_empty(), "read cookie exchange");

    let mut total = 0usize;
    let mut public = 0usize;
    for route in routes() {
        total += 1;
        let method = route.method.to_ascii_uppercase();
        let path = concrete(route.path);
        let label = format!("{method} {} ({})", route.path, route.summary);

        // Missing credentials must be rejected on every non-public operation
        // before any handler runs; public operations must be mounted.
        let unauth = request(&td, &method, &path, None).await;
        match route.access {
            Access::Public => {
                public += 1;
                assert!(
                    !matches!(unauth.status, 401 | 404 | 405),
                    "{label}: public route should be mounted, got {} {}",
                    unauth.status,
                    unauth.text()
                );
            }
            Access::Grant(_) => {
                assert_eq!(
                    unauth.status,
                    401,
                    "{label}: missing auth should be 401, got {} {}",
                    unauth.status,
                    unauth.text()
                );
                assert_eq!(error_code(&unauth), "unauthorized", "{label}");
            }
        }

        // A read-grant session cookie: read routes proceed (handler-specific
        // result), interactive/admin routes must fail closed with 403.
        let with_read = request(&td, &method, &path, Some(&read_cookie)).await;
        match route.access {
            Access::Public => {}
            Access::Grant(Grant::Read) => {
                assert!(
                    !matches!(with_read.status, 401 | 403),
                    "{label}: read grant should be allowed, got {} {}",
                    with_read.status,
                    with_read.text()
                );
            }
            Access::Grant(Grant::Interactive | Grant::Admin) => {
                assert_eq!(
                    with_read.status,
                    403,
                    "{label}: read grant should be forbidden, got {} {}",
                    with_read.status,
                    with_read.text()
                );
                assert_eq!(error_code(&with_read), "forbidden_grant", "{label}");
            }
        }
    }

    assert!(total >= 90, "expected the full route table, saw {total}");
    assert!(
        public >= 3,
        "expected public health/auth routes, saw {public}"
    );
}

#[tokio::test]
async fn unknown_paths_and_wrong_methods_use_the_typed_envelopes() {
    let td = start_with(|options| {
        options.config.rate_limit_per_second = 0;
        options.config.rate_limit_burst = 0;
    })
    .await;

    let unknown = request(&td, "get", "/api/v1/no-such-route", None).await;
    assert_error(&unknown, 404, "not_found");

    let wrong = request(&td, "put", "/api/v1/sessions", None).await;
    assert_error(&wrong, 405, "method_not_allowed");

    // A known route with a wrong method is still not treated as auth-free.
    let wrong_authed = send(
        &td,
        HttpRequest::new("DELETE", "/api/v1/meta").bearer(td.token()),
    )
    .await;
    assert_error(&wrong_authed, 405, "method_not_allowed");

    // Sanity: a valid public probe and a valid authenticated read both work.
    let health = request(&td, "get", "/healthz", None).await;
    assert_eq!(
        assert_ok(&health, 200)["status"],
        Value::String("ok".into())
    );
    let meta = send(
        &td,
        HttpRequest::new("GET", "/api/v1/meta").bearer(td.token()),
    )
    .await;
    let data = assert_ok(&meta, 200);
    assert_eq!(data["grant"], "admin");
    assert_eq!(data["capabilities"]["web_ui"], false);
}
