//! Admission middleware: request ids, exact Host/Origin allowlists, exact CORS,
//! body-size limit, per-credential token-bucket rate limit and error envelopes.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::error::{ApiError, ApiErrorCode};
use crate::state::DaemonState;

/// Request id injected into extensions and echoed as `x-request-id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestId(pub String);

pub const HEADER_REQUEST_ID: &str = "x-request-id";
const CORS_ALLOW_HEADERS: &str = "authorization, content-type, x-omnicode-client-id, \
x-omnicode-client-name, x-omnicode-client-version, x-omnicode-client-ui-mode, x-request-id";
const CORS_ALLOW_METHODS: &str = "GET, POST, PUT, PATCH, DELETE, OPTIONS";

/// Whether an incoming request id is acceptable to echo back.
pub fn is_valid_request_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

fn new_request_id() -> String {
    let mut bytes = [0u8; 8];
    if getrandom::getrandom(&mut bytes).is_ok() {
        let mut out = String::with_capacity(16);
        for byte in bytes {
            use std::fmt::Write as _;
            let _ = write!(out, "{byte:02x}");
        }
        return out;
    }
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    format!("req-{}", COUNTER.fetch_add(1, Ordering::Relaxed))
}

/// Token-bucket rate limiter keyed by credential hash (or `anonymous`).
pub struct RateLimiter {
    inner: Mutex<HashMap<String, Bucket>>,
    rate_per_sec: f64,
    burst: f64,
}

struct Bucket {
    tokens: f64,
    last: Instant,
}

impl RateLimiter {
    pub fn new(per_second: u32, burst: u32) -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
            rate_per_sec: f64::from(per_second),
            burst: f64::from(burst),
        }
    }

    fn enabled(&self) -> bool {
        self.rate_per_sec > 0.0 && self.burst >= 1.0
    }

    /// Consume one token; on exhaustion returns `Retry-After` seconds (>= 1).
    pub fn check(&self, key: &str) -> Result<(), u64> {
        self.check_at(key, Instant::now())
    }

    fn check_at(&self, key: &str, now: Instant) -> Result<(), u64> {
        if !self.enabled() {
            return Ok(());
        }
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !map.contains_key(key) && map.len() >= 4096 {
            map.clear();
        }
        let bucket = map.entry(key.to_string()).or_insert_with(|| Bucket {
            tokens: self.burst,
            last: now,
        });
        let elapsed = now.saturating_duration_since(bucket.last).as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * self.rate_per_sec).min(self.burst);
        bucket.last = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(())
        } else {
            let deficit = 1.0 - bucket.tokens;
            let wait = (deficit / self.rate_per_sec).ceil().max(1.0) as u64;
            Err(wait)
        }
    }
}

fn insert_header(response: &mut Response, name: &'static str, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        response.headers_mut().insert(name, value);
    }
}

fn add_cors_headers(response: &mut Response, origin: Option<&str>, preflight: bool) {
    let Some(origin) = origin else {
        return;
    };
    insert_header(
        response,
        header::ACCESS_CONTROL_ALLOW_ORIGIN.as_str(),
        origin,
    );
    insert_header(response, header::VARY.as_str(), "Origin");
    insert_header(
        response,
        header::ACCESS_CONTROL_ALLOW_CREDENTIALS.as_str(),
        "true",
    );
    if preflight {
        insert_header(
            response,
            header::ACCESS_CONTROL_ALLOW_METHODS.as_str(),
            CORS_ALLOW_METHODS,
        );
        insert_header(
            response,
            header::ACCESS_CONTROL_ALLOW_HEADERS.as_str(),
            CORS_ALLOW_HEADERS,
        );
        insert_header(response, header::ACCESS_CONTROL_MAX_AGE.as_str(), "600");
    }
}

fn finalize(
    mut response: Response,
    origin: Option<&str>,
    request_id: &str,
    preflight: bool,
) -> Response {
    add_cors_headers(&mut response, origin, preflight);
    insert_header(&mut response, HEADER_REQUEST_ID, request_id);
    response
}

fn admission_error(
    error: ApiError,
    origin: Option<&str>,
    request_id: &str,
    preflight: bool,
) -> Response {
    finalize(error.response(request_id), origin, request_id, preflight)
}

fn rate_key(headers: &axum::http::HeaderMap) -> String {
    match crate::auth::presented_credential(headers) {
        Some(credential) => blake3::hash(credential.as_bytes()).to_hex().to_string(),
        None => "anonymous".to_string(),
    }
}

fn content_length(headers: &axum::http::HeaderMap) -> Option<u64> {
    headers
        .get(header::CONTENT_LENGTH)?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
}

/// Admission middleware (outermost layer).
pub async fn middleware(
    State(state): State<Arc<DaemonState>>,
    mut request: Request,
    next: Next,
) -> Response {
    let request_id = request
        .headers()
        .get(HEADER_REQUEST_ID)
        .and_then(|value| value.to_str().ok())
        .filter(|value| is_valid_request_id(value))
        .map(str::to_string)
        .unwrap_or_else(new_request_id);
    request
        .extensions_mut()
        .insert(RequestId(request_id.clone()));

    // Host allowlist (exact, lowercase).
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().to_ascii_lowercase());
    let allowed_host = host
        .as_deref()
        .is_some_and(|host| state.allowed_hosts.iter().any(|allowed| allowed == host));
    if !allowed_host {
        return admission_error(
            ApiError::new(ApiErrorCode::HostNotAllowed, "Host header is not allowed"),
            None,
            &request_id,
            false,
        );
    }

    // Origin allowlist (exact); CORS only for allowed origins.
    let origin = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .map(str::trim);
    let allowed_origin = match origin {
        None => None,
        Some(origin) => {
            if state
                .allowed_origins
                .iter()
                .any(|allowed| allowed == origin)
            {
                Some(origin.to_string())
            } else {
                return admission_error(
                    ApiError::new(ApiErrorCode::OriginNotAllowed, "Origin is not allowed"),
                    None,
                    &request_id,
                    false,
                );
            }
        }
    };

    // CORS preflight: allowed origin only, no auth required.
    if request.method() == Method::OPTIONS && allowed_origin.is_some() {
        let response = StatusCode::NO_CONTENT.into_response();
        return finalize(response, allowed_origin.as_deref(), &request_id, true);
    }

    // Body limit (early Content-Length check; axum enforces the streaming limit).
    if let Some(length) = content_length(request.headers())
        && length > state.max_body_bytes as u64
    {
        return admission_error(
            ApiError::new(ApiErrorCode::BodyTooLarge, "request body is too large")
                .with_details(serde_json::json!({ "limit": state.max_body_bytes })),
            allowed_origin.as_deref(),
            &request_id,
            false,
        );
    }

    // Rate limit per credential (hash) or anonymous.
    let key = rate_key(request.headers());
    if let Err(retry_after) = state.rate_limiter.check(&key) {
        return admission_error(
            ApiError::new(ApiErrorCode::RateLimited, "too many requests")
                .with_retry_after(retry_after),
            allowed_origin.as_deref(),
            &request_id,
            false,
        );
    }

    let response = next.run(request).await;
    finalize(response, allowed_origin.as_deref(), &request_id, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn request_id_validation() {
        assert!(is_valid_request_id("abc-123_x.y:z"));
        assert!(!is_valid_request_id(""));
        assert!(!is_valid_request_id("has space"));
        assert!(!is_valid_request_id(&"a".repeat(129)));
    }

    #[test]
    fn rate_limiter_bursts_then_refills() {
        let limiter = RateLimiter::new(1, 1);
        let now = Instant::now();
        assert!(limiter.check_at("key", now).is_ok());
        assert_eq!(limiter.check_at("key", now), Err(1));
        assert!(limiter.check_at("other", now).is_ok());
        assert!(
            limiter
                .check_at("key", now + Duration::from_secs(1))
                .is_ok()
        );
        let disabled = RateLimiter::new(0, 0);
        assert!(disabled.check_at("key", now).is_ok());
        assert!(disabled.check_at("key", now).is_ok());
    }
}
