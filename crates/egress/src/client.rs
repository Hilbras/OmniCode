//! HTTP/SSE client over rustls. Redirects are followed manually so every hop
//! passes `EgressPolicy::check_url`; bodies are size-capped; credentials are
//! never sent on a cross-origin redirect.

use std::time::Duration;

use futures_util::StreamExt;
use reqwest::Url;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, LOCATION};

use crate::policy::{EgressError, EgressPolicy, set_header};
pub use crate::sse_stream::SseStream;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// A fully-read HTTP response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl HttpResponse {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// Parse the body as JSON.
    pub fn json(&self) -> Result<serde_json::Value, EgressError> {
        serde_json::from_str(&self.body)
            .map_err(|e| EgressError::Http(format!("invalid JSON response: {e}")))
    }
}

/// Policy-checked HTTP client (one per provider connection is cheap; it reuses
/// a connection pool internally).
#[derive(Clone)]
pub struct EgressClient {
    policy: EgressPolicy,
    client: reqwest::Client,
    stream_timeout: Duration,
}

impl EgressClient {
    pub fn new(policy: EgressPolicy) -> Result<Self, EgressError> {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(DEFAULT_TIMEOUT)
            .user_agent(format!("omnicode/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| EgressError::Request(e.to_string()))?;
        Ok(Self {
            policy,
            client,
            stream_timeout: DEFAULT_TIMEOUT,
        })
    }

    /// Override the idle watchdog timeout used between SSE chunks.
    pub fn with_stream_timeout(mut self, timeout: Duration) -> Self {
        self.stream_timeout = timeout;
        self
    }

    pub fn stream_timeout(&self) -> Duration {
        self.stream_timeout
    }

    pub fn policy(&self) -> &EgressPolicy {
        &self.policy
    }

    /// Validate a URL against the policy (escape hatch for callers building URLs).
    pub async fn check_url(&self, raw: &str) -> Result<Url, EgressError> {
        self.policy.check(raw).await
    }

    /// GET a URL, returning the fully-read body.
    pub async fn get_json(
        &self,
        url: &str,
        headers: &HeaderMap,
    ) -> Result<HttpResponse, EgressError> {
        self.send(reqwest::Method::GET, url, headers, None).await
    }

    /// POST a JSON body, returning the fully-read response.
    pub async fn post_json(
        &self,
        url: &str,
        headers: &HeaderMap,
        body: &serde_json::Value,
    ) -> Result<HttpResponse, EgressError> {
        let bytes = serde_json::to_vec(body)
            .map_err(|e| EgressError::Request(format!("encode request body: {e}")))?;
        self.send(reqwest::Method::POST, url, headers, Some(bytes))
            .await
    }

    /// POST a form-encoded body (`application/x-www-form-urlencoded`).
    pub async fn post_form(
        &self,
        url: &str,
        headers: &HeaderMap,
        form: &[(&str, &str)],
    ) -> Result<HttpResponse, EgressError> {
        let mut headers = headers.clone();
        set_header(
            &mut headers,
            "content-type",
            "application/x-www-form-urlencoded",
        )?;
        let bytes = encode_form(form).into_bytes();
        self.send(reqwest::Method::POST, url, &headers, Some(bytes))
            .await
    }

    /// POST a JSON body and stream Server-Sent Events.
    pub async fn post_sse(
        &self,
        url: &str,
        headers: &HeaderMap,
        body: &serde_json::Value,
    ) -> Result<SseStream, EgressError> {
        let bytes = serde_json::to_vec(body)
            .map_err(|e| EgressError::Request(format!("encode request body: {e}")))?;
        let response = self
            .send_raw(reqwest::Method::POST, url, headers, Some(bytes))
            .await?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let retry_after_seconds = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok());
            let text = read_capped(response, self.policy.max_response_bytes).await?;
            return Err(http_status_error(status, &text, url, retry_after_seconds));
        }
        Ok(SseStream::new(response, self.stream_timeout))
    }

    pub(crate) async fn send(
        &self,
        method: reqwest::Method,
        url: &str,
        headers: &HeaderMap,
        body: Option<Vec<u8>>,
    ) -> Result<HttpResponse, EgressError> {
        let response = self.send_raw(method, url, headers, body).await?;
        let status = response.status().as_u16();
        let headers: Vec<(String, String)> = response
            .headers()
            .iter()
            .map(|(k, v)| (k.as_str().to_string(), v.to_str().unwrap_or("").to_string()))
            .collect();
        let body = read_capped(response, self.policy.max_response_bytes).await?;
        Ok(HttpResponse {
            status,
            headers,
            body,
        })
    }

    /// Send with manual redirect handling and per-hop policy validation.
    /// Client headers are dropped when a redirect crosses origins.
    pub(crate) async fn send_raw(
        &self,
        method: reqwest::Method,
        raw_url: &str,
        headers: &HeaderMap,
        body: Option<Vec<u8>>,
    ) -> Result<reqwest::Response, EgressError> {
        let mut url = self.policy.check(raw_url).await?;
        let origin = origin_of(&url);
        let mut method = method;
        let mut body = body;
        let mut hops = 0usize;
        loop {
            let mut req = self.client.request(method.clone(), url.clone());
            if same_origin(&origin, &url) {
                req = req.headers(headers.clone());
            }
            if let Some(bytes) = &body {
                if !headers.contains_key(reqwest::header::CONTENT_TYPE) {
                    req = req.header(reqwest::header::CONTENT_TYPE, "application/json");
                }
                req = req.body(bytes.clone());
            }
            // Transient connect/send failures (flaky Wi-Fi, DNS hiccup, TLS
            // reset, HTTP/2 GOAWAY) are common on busy networks; retry twice
            // before surfacing the error. Requests are only retried when no
            // response status was received, so retries stay safe.
            let response = match req.try_clone() {
                Some(attempt) => {
                    let mut result = attempt.send().await;
                    for _ in 0..2 {
                        match &result {
                            Ok(_) => break,
                            Err(err) if is_transient_send_error(err) => {
                                tokio::time::sleep(Duration::from_millis(300)).await;
                                if let Some(clone) = req.try_clone() {
                                    result = clone.send().await;
                                } else {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    result
                }
                None => req.send().await,
            };
            let response =
                response.map_err(|e| EgressError::Request(describe_send_error(&e, raw_url)))?;
            let status = response.status();
            let is_redirect = status.is_redirection();
            if !is_redirect {
                return Ok(response);
            }
            let Some(location) = response.headers().get(LOCATION) else {
                return Ok(response);
            };
            let location = location
                .to_str()
                .map_err(|_| EgressError::InvalidUrl("bad Location header".into()))?;
            let next = url
                .join(location)
                .map_err(|e| EgressError::InvalidUrl(format!("bad redirect target: {e}")))?;
            hops += 1;
            if hops > self.policy.max_redirects {
                return Err(EgressError::TooManyRedirects(hops));
            }
            self.policy.check_url(&next).await?;
            url = next;
            if status == reqwest::StatusCode::SEE_OTHER
                || status == reqwest::StatusCode::MOVED_PERMANENTLY
                || status == reqwest::StatusCode::FOUND
            {
                method = reqwest::Method::GET;
                body = None;
            }
        }
    }
}

fn origin_of(url: &Url) -> String {
    format!(
        "{}://{}:{}",
        url.scheme(),
        url.host_str().unwrap_or(""),
        url.port_or_known_default().unwrap_or_default()
    )
}

fn percent_encode_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn encode_form(form: &[(&str, &str)]) -> String {
    form.iter()
        .map(|(key, value)| {
            format!(
                "{}={}",
                percent_encode_component(key),
                percent_encode_component(value)
            )
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn same_origin(origin: &str, url: &Url) -> bool {
    origin_of(url) == origin
}

pub(crate) async fn read_capped(
    response: reqwest::Response,
    limit: usize,
) -> Result<String, EgressError> {
    let mut stream = response.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| EgressError::Request(e.to_string()))?;
        if buf.len() + chunk.len() > limit {
            return Err(EgressError::BodyTooLarge { limit });
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

pub(crate) fn http_status_error(
    status: u16,
    body: &str,
    url: &str,
    retry_after_seconds: Option<u64>,
) -> EgressError {
    let target = Url::parse(url)
        .map(|u| format!("{}://{}", u.scheme(), u.host_str().unwrap_or("")))
        .unwrap_or_else(|_| url.to_string());
    let excerpt: String = body.chars().take(400).collect();
    let retry = retry_after_seconds
        .map(|seconds| format!(" [retry-after-seconds: {seconds}]"))
        .unwrap_or_default();
    EgressError::Http(
        format!(
            "provider returned HTTP {status} from {target}: {}",
            excerpt.trim()
        )
        .to_string()
            + &retry,
    )
}

/// Header map builder for convenience.
pub fn headers(pairs: &[(&str, &str)]) -> Result<HeaderMap, EgressError> {
    let mut map = HeaderMap::new();
    for (k, v) in pairs {
        set_header(&mut map, k, v)?;
    }
    Ok(map)
}

/// Insert a bearer token header.
pub fn with_bearer(mut map: HeaderMap, token: &str) -> Result<HeaderMap, EgressError> {
    set_header(&mut map, "authorization", &format!("Bearer {token}"))?;
    Ok(map)
}

/// Header name/value constructors for provider adapters.
pub fn header_value(value: &str) -> Result<HeaderValue, EgressError> {
    HeaderValue::from_str(value).map_err(|e| EgressError::Request(e.to_string()))
}

/// Header name constructor for provider adapters.
pub fn header_name(name: &str) -> Result<HeaderName, EgressError> {
    HeaderName::from_bytes(name.as_bytes()).map_err(|e| EgressError::Request(e.to_string()))
}

/// Whether a reqwest send error is likely transient (timeout, connect, reset,
/// HTTP/2 protocol errors). TLS certificate errors and invalid URLs are not.
fn is_transient_send_error(err: &reqwest::Error) -> bool {
    if err.is_timeout() || err.is_connect() {
        return true;
    }
    let text = err.to_string().to_ascii_lowercase();
    [
        "connection reset",
        "connection closed",
        "broken pipe",
        "http2",
        "unexpected eof",
        "temporarily unavailable",
        "dns error",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}

/// Human-readable send error with the likely cause chain (reqwest's Display
/// alone drops the source, which hid the real reason behind "error sending
/// request").
fn describe_send_error(err: &reqwest::Error, url: &str) -> String {
    let mut detail = err.to_string();
    if let Some(source) = std::error::Error::source(err) {
        let src = source.to_string();
        if !src.is_empty() && !detail.contains(&src) {
            detail.push_str(": ");
            detail.push_str(&src);
        }
    }
    let hint = if err.is_timeout() {
        "timed out"
    } else if err.is_connect() {
        "could not connect"
    } else if err.is_body() || err.is_decode() {
        "bad response body"
    } else {
        "send failed"
    };
    format!("{hint} ({detail}) for {url}")
}
