//! Public bootstrap page for the `#token=` fragment exchange. The fragment is
//! never sent in an HTTP request; the page strips it and POSTs it to
//! `/api/v1/auth/exchange` for an HttpOnly session cookie.

use axum::Extension;
use axum::http::{HeaderValue, header};
use axum::response::{Html, IntoResponse, Response};

use crate::admission::RequestId;

const BOOTSTRAP_HTML: &str = r#"<!doctype html>
<html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>OmniCode daemon</title></head>
<body>
<p id="status">Not authenticated.</p>
<script>
(async () => {
  const status = document.getElementById('status');
  const token = new URLSearchParams(location.hash.slice(1)).get('token');
  if (!token) { status.textContent = 'No bootstrap token in the URL fragment.'; return; }
  history.replaceState(null, '', location.pathname + location.search);
  const response = await fetch('/api/v1/auth/exchange', {
    method: 'POST',
    credentials: 'same-origin',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ token, grant: 'interactive' })
  });
  status.textContent = response.ok ? 'Authenticated. Open the OmniCode UI.' : 'Authentication failed.';
})();
</script>
</body></html>
"#;

/// `GET /` fallback when no built SPA directory is configured: the token
/// fragment exchange page (no token is ever embedded).
pub fn page(request_id: &str) -> Response {
    let mut response = Html(BOOTSTRAP_HTML).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
        .headers_mut()
        .insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'"),
    );
    if let Ok(value) = HeaderValue::from_str(request_id) {
        response
            .headers_mut()
            .insert(header::HeaderName::from_static("x-request-id"), value);
    }
    response
}

/// Legacy handler moved to `crate::web::root`; kept for tests/callers that
/// only want the no-assets bootstrap page.
pub async fn root(Extension(req_id): Extension<RequestId>) -> Response {
    page(&req_id.0)
}
