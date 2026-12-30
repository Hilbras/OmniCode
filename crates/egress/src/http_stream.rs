//! Streaming POST/GET + DELETE helpers used by remote MCP transports.
//!
//! One generic request helper returns response metadata plus either a
//! fully-read text body or an SSE stream depending on the peer
//! `Content-Type`, so callers can implement JSON and SSE response modes
//! without touching reqwest.

use reqwest::header::HeaderMap;

use crate::client::{EgressClient, HttpResponse, http_status_error, read_capped};
use crate::policy::EgressError;
use crate::sse_stream::SseStream;

/// Body of a streaming response.
pub enum HttpStreamBody {
    /// Server-Sent Events stream (caller reads events incrementally).
    Sse(Box<SseStream>),
    /// Fully-read (size-capped) JSON/text body.
    Text(String),
}

/// Streaming response with status and headers preserved.
pub struct HttpStreamResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: HttpStreamBody,
}

impl EgressClient {
    /// POST a JSON body and return either a capped text body or an SSE stream,
    /// selected by the response `Content-Type` header. Non-2xx responses are
    /// mapped to `EgressError::Http` with a capped body excerpt.
    pub async fn post_streaming(
        &self,
        url: &str,
        headers: &HeaderMap,
        body: &serde_json::Value,
    ) -> Result<HttpStreamResponse, EgressError> {
        let bytes = serde_json::to_vec(body)
            .map_err(|e| EgressError::Request(format!("encode request body: {e}")))?;
        let response = self
            .send_raw(reqwest::Method::POST, url, headers, Some(bytes))
            .await?;
        self.stream_response(response, url).await
    }

    /// GET and return either a capped text body or an SSE stream (legacy MCP
    /// SSE event stream and other long-lived GET streams).
    pub async fn get_streaming(
        &self,
        url: &str,
        headers: &HeaderMap,
    ) -> Result<HttpStreamResponse, EgressError> {
        let response = self
            .send_raw(reqwest::Method::GET, url, headers, None)
            .await?;
        self.stream_response(response, url).await
    }

    async fn stream_response(
        &self,
        response: reqwest::Response,
        url: &str,
    ) -> Result<HttpStreamResponse, EgressError> {
        let status = response.status().as_u16();
        let response_headers: Vec<(String, String)> = response
            .headers()
            .iter()
            .map(|(k, v)| (k.as_str().to_string(), v.to_str().unwrap_or("").to_string()))
            .collect();
        if !(200..300).contains(&status) {
            let retry_after_seconds = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok());
            let text = read_capped(response, self.policy().max_response_bytes).await?;
            return Err(http_status_error(status, &text, url, retry_after_seconds));
        }
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        if content_type.contains("text/event-stream") {
            Ok(HttpStreamResponse {
                status,
                headers: response_headers,
                body: HttpStreamBody::Sse(Box::new(SseStream::new(
                    response,
                    self.stream_timeout(),
                ))),
            })
        } else {
            let text = read_capped(response, self.policy().max_response_bytes).await?;
            Ok(HttpStreamResponse {
                status,
                headers: response_headers,
                body: HttpStreamBody::Text(text),
            })
        }
    }

    /// Send a DELETE request (used to terminate remote MCP sessions).
    pub async fn delete(
        &self,
        url: &str,
        headers: &HeaderMap,
    ) -> Result<HttpResponse, EgressError> {
        self.send(reqwest::Method::DELETE, url, headers, None).await
    }
}
