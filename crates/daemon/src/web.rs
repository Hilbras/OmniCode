//! Static web renderer hosting (`apps/web/dist`) with safe path resolution,
//! cache policy, CSP/security headers and SPA history fallback.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use axum::extract::{OriginalUri, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::admission::RequestId;
use crate::error::{ApiError, ApiErrorCode};
use crate::state::DaemonState;

/// Content-Security-Policy for the served SPA. Scripts are external modules
/// only (`script-src 'self'`); inline style attributes from Vue need
/// `style-src 'unsafe-inline'`. WebSocket connects use the same origin.
pub const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self' ws: wss:; object-src 'none'; base-uri 'self'; frame-ancestors 'none'";

/// Immutable cache for hashed Vite assets; index is always revalidated.
const CACHE_IMMUTABLE: &str = "public, max-age=31536000, immutable";
const CACHE_INDEX: &str = "no-store";

/// A validated directory holding the built SPA (`index.html` + assets).
#[derive(Debug, Clone)]
pub struct WebAssets {
    root: PathBuf,
}

impl WebAssets {
    /// Validate and canonicalize a build output directory.
    pub fn new(root: impl AsRef<Path>) -> Result<Self, crate::error::DaemonError> {
        let root = root.as_ref();
        if !root.join("index.html").is_file() {
            return Err(crate::error::DaemonError::Config(format!(
                "web assets directory {} has no index.html",
                root.display()
            )));
        }
        let root = root.canonicalize()?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Serve one GET path (`None` or `/` serves index.html). Route-like paths
    /// without an extension fall back to index.html for history routing;
    /// missing asset paths return 404.
    pub async fn serve(&self, raw_path: Option<&str>, request_id: &str) -> Response {
        let path = raw_path.unwrap_or("/");
        let Some(decoded) = decode_path(path) else {
            return not_found(request_id);
        };
        let relative = decoded.trim_start_matches('/');
        if relative.is_empty() {
            return self.serve_index(request_id).await;
        }
        if let Some(file) = self.resolve_file(relative) {
            return self.serve_file(&file, false).await;
        }
        if Path::new(relative).extension().is_some() {
            return not_found(request_id);
        }
        self.serve_index(request_id).await
    }

    fn resolve_file(&self, relative: &str) -> Option<PathBuf> {
        let candidate = self.root.join(relative);
        let canonical = candidate.canonicalize().ok()?;
        if !canonical.starts_with(&self.root) || !canonical.is_file() {
            return None;
        }
        Some(canonical)
    }

    async fn serve_index(&self, request_id: &str) -> Response {
        let index = self.root.join("index.html");
        match tokio::fs::read(&index).await {
            Ok(bytes) => file_response(bytes, "index.html", true, request_id),
            Err(_) => not_found(request_id),
        }
    }

    async fn serve_file(&self, file: &Path, html: bool) -> Response {
        match tokio::fs::read(file).await {
            Ok(bytes) => file_response(bytes, file.to_string_lossy().as_ref(), html, ""),
            Err(_) => not_found(""),
        }
    }
}

fn not_found(request_id: &str) -> Response {
    ApiError::new(ApiErrorCode::NotFound, "route not found").response(request_id)
}

/// Percent-decode a URL path and reject traversal or control characters.
/// Returns `None` for malformed encodings or unsafe segments.
pub fn decode_path(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let hi = bytes.get(index + 1).and_then(|b| hex_value(*b))?;
                let lo = bytes.get(index + 2).and_then(|b| hex_value(*b))?;
                out.push(hi * 16 + lo);
                index += 3;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    if out.contains(&0) || out.contains(&b'\\') {
        return None;
    }
    let text = String::from_utf8(out).ok()?;
    let relative = text.trim_start_matches('/');
    if relative.split('/').any(|segment| segment == "..") {
        return None;
    }
    if Path::new(relative)
        .components()
        .any(|part| matches!(part, Component::ParentDir | Component::Prefix(_)))
    {
        return None;
    }
    Some(text)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub fn content_type(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".html") || lower.ends_with("/index") {
        "text/html; charset=utf-8"
    } else if lower.ends_with(".js") || lower.ends_with(".mjs") {
        "text/javascript; charset=utf-8"
    } else if lower.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if lower.ends_with(".json") {
        "application/json"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".ico") {
        "image/x-icon"
    } else if lower.ends_with(".woff2") {
        "font/woff2"
    } else if lower.ends_with(".woff") {
        "font/woff"
    } else if lower.ends_with(".wasm") {
        "application/wasm"
    } else if lower.ends_with(".txt") {
        "text/plain; charset=utf-8"
    } else {
        "application/octet-stream"
    }
}

fn file_response(bytes: Vec<u8>, name: &str, index: bool, request_id: &str) -> Response {
    let mut response = (StatusCode::OK, bytes).into_response();
    let headers = response.headers_mut();
    let content = content_type(name);
    if let Ok(value) = HeaderValue::from_str(content) {
        headers.insert(header::CONTENT_TYPE, value);
    }
    if let Ok(value) = HeaderValue::from_str(if index { CACHE_INDEX } else { CACHE_IMMUTABLE }) {
        headers.insert(header::CACHE_CONTROL, value);
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    if content.starts_with("text/html")
        && let Ok(value) = HeaderValue::from_str(CSP)
    {
        headers.insert(header::CONTENT_SECURITY_POLICY, value);
    }
    if !request_id.is_empty()
        && let Ok(value) = HeaderValue::from_str(request_id)
    {
        headers.insert(header::HeaderName::from_static("x-request-id"), value);
    }
    response
}

/// `GET /`: serve the SPA when assets are configured, otherwise the legacy
/// token-fragment exchange bootstrap page.
pub async fn root(
    State(state): State<Arc<DaemonState>>,
    axum::Extension(RequestId(req_id)): axum::Extension<RequestId>,
) -> Response {
    if let Some(assets) = &state.web_assets {
        return assets.serve(None, &req_id).await;
    }
    crate::routes::bootstrap::page(&req_id)
}

/// Fallback for unmatched routes: SPA history fallback for browser paths,
/// JSON 404 for API/WS/unknown asset paths.
pub async fn fallback(
    State(state): State<Arc<DaemonState>>,
    axum::Extension(RequestId(req_id)): axum::Extension<RequestId>,
    method: Method,
    OriginalUri(uri): OriginalUri,
) -> Response {
    let path = uri.path();
    if method != Method::GET && method != Method::HEAD {
        return not_found(&req_id);
    }
    if path.starts_with("/api/") || path == "/ws" || path == "/healthz" {
        return not_found(&req_id);
    }
    let Some(assets) = &state.web_assets else {
        return not_found(&req_id);
    };
    assets.serve(Some(path), &req_id).await
}

/// Locate a built web directory from explicit env or an ancestor checkout.
pub fn discover_web_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("OMNICODE_WEB_DIR") {
        let path = PathBuf::from(dir);
        if path.join("index.html").is_file() {
            return Some(path);
        }
        return None;
    }
    let mut candidates = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        for ancestor in cwd.ancestors() {
            candidates.push(ancestor.join("apps/web/dist"));
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("web"));
        candidates.push(dir.join("../share/omnicode/web"));
        candidates.push(dir.join("../lib/omnicode/web"));
    }
    candidates
        .into_iter()
        .find(|candidate| candidate.join("index.html").is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_decoding_rejects_traversal_and_controls() {
        assert_eq!(decode_path("/assets/a.js").as_deref(), Some("/assets/a.js"));
        assert_eq!(decode_path("/a%20b.js").as_deref(), Some("/a b.js"));
        assert!(decode_path("/../secret").is_none());
        assert!(decode_path("/assets/%2e%2e/secret").is_none());
        assert!(decode_path("/%00").is_none());
        assert!(decode_path("/a\\b").is_none());
        assert!(decode_path("/%zz").is_none());
    }

    #[test]
    fn content_types_cover_built_assets() {
        assert!(content_type("index.html").starts_with("text/html"));
        assert!(content_type("assets/index-abc.js").starts_with("text/javascript"));
        assert_eq!(content_type("a.css"), "text/css; charset=utf-8");
        assert_eq!(content_type("font.woff2"), "font/woff2");
        assert_eq!(content_type("x.wasm"), "application/wasm");
    }
}
