//! Static SPA hosting (WEB-01): root/index, immutable assets, SPA fallback,
//! traversal rejection, security headers and API isolation.

mod common;

use common::{HttpRequest, get, send, start_with};

fn write_assets(dir: &std::path::Path) {
    std::fs::write(
        dir.join("index.html"),
        "<!doctype html><html><body><div id=\"app\"></div><script type=\"module\" src=\"/assets/app-abc.js\"></script></body></html>",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("assets/app-abc.js"), "console.log('omnicode')").unwrap();
    std::fs::write(dir.join("assets/app-abc.css"), "body{color:black}").unwrap();
}

#[tokio::test]
async fn serves_index_assets_spa_fallback_and_security_headers() {
    let web = tempfile::tempdir().unwrap();
    write_assets(web.path());
    let web_dir = web.path().to_path_buf();
    let td = start_with(|options| {
        options.web_dir = Some(web_dir);
    })
    .await;

    let index = get(&td, "/").await;
    assert_eq!(index.status, 200);
    let csp = index.header("content-security-policy").expect("CSP header");
    assert!(csp.contains("script-src 'self'"), "{csp}");
    assert!(csp.contains("frame-ancestors 'none'"), "{csp}");
    assert_eq!(index.header("cache-control"), Some("no-store"));
    assert_eq!(index.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(index.header("x-frame-options"), Some("DENY"));
    assert!(
        index
            .header("content-type")
            .unwrap_or("")
            .starts_with("text/html")
    );
    assert!(index.text().contains("/assets/app-abc.js"));

    let js = get(&td, "/assets/app-abc.js").await;
    assert_eq!(js.status, 200);
    assert!(
        js.header("content-type")
            .unwrap_or("")
            .starts_with("text/javascript")
    );
    assert_eq!(
        js.header("cache-control"),
        Some("public, max-age=31536000, immutable")
    );
    assert_eq!(js.text(), "console.log('omnicode')");

    let css = get(&td, "/assets/app-abc.css").await;
    assert_eq!(css.status, 200);
    assert!(
        css.header("content-type")
            .unwrap_or("")
            .starts_with("text/css")
    );

    // History routing falls back to index.html for extensionless paths.
    let route = get(&td, "/sessions/s-1").await;
    assert_eq!(route.status, 200);
    assert!(route.text().contains("id=\"app\""));

    // Missing assets are 404 JSON, not index.html.
    let missing = get(&td, "/assets/missing-123.js").await;
    assert_eq!(missing.status, 404);
    assert_eq!(missing.json()["error"]["code"], "not_found");

    // Path traversal is refused.
    for path in [
        "/assets/%2e%2e/index.html",
        "/assets/..%2findex.html",
        "/..%2fsecret.txt",
    ] {
        let response = get(&td, path).await;
        assert_eq!(response.status, 404, "path {path} must be refused");
    }

    // API routes are untouched and still use the JSON envelope.
    let meta = send(
        &td,
        HttpRequest::new("GET", "/api/v1/meta").bearer(td.token()),
    )
    .await;
    assert_eq!(meta.status, 200);
    assert_eq!(meta.json()["ok"], true);
    let missing_api = get(&td, "/api/v1/does-not-exist").await;
    assert_eq!(missing_api.status, 404);
    assert_eq!(missing_api.json()["error"]["code"], "not_found");
}

#[tokio::test]
async fn default_daemon_keeps_bootstrap_page_when_no_assets_configured() {
    let td = start_with(|_| {}).await;
    let response = get(&td, "/").await;
    assert_eq!(response.status, 200);
    assert!(response.text().contains("/api/v1/auth/exchange"));
    let missing = get(&td, "/sessions/whatever").await;
    assert_eq!(missing.status, 404);
}
