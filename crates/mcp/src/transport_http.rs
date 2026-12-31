//! Streamable HTTP MCP transport (spec 0030a).
//!
//! Every request is a JSON-RPC POST to the server endpoint with
//! `Accept: application/json, text/event-stream`. A response may be a single
//! JSON body or an SSE stream carrying one or more JSON-RPC messages. The
//! `Mcp-Session-Id` response header is persisted and sent on later requests;
//! `close()` sends a best-effort `DELETE` to terminate the session.
//!
//! All HTTP goes through `omnicode_egress::EgressClient` (rustls, endpoint
//! policy, redirect re-check, size caps); credentials are never accepted in
//! the URL.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use omnicode_egress::{
    EgressClient, EgressError, EgressPolicy, HeaderMap, HttpStreamBody, HttpStreamResponse,
    header_name, header_value, set_header,
};
use serde_json::Value;

use crate::config::RemoteConfig;
use crate::protocol::{JsonRpcMessage, McpError, PROTOCOL_VERSION};
use crate::transport::Transport;

const DEFAULT_MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const DEFAULT_NOTIFY_TIMEOUT_MS: u64 = 30_000;
const CLOSE_TIMEOUT_MS: u64 = 5_000;
const SESSION_HEADER: &str = "mcp-session-id";

/// Build the remote transport's custom + auth headers. `bearer_token_env_var`
/// injects `Authorization: Bearer <token>` after removing any case variant of
/// a configured `Authorization` header. A missing/empty env var is a typed
/// config error.
pub fn remote_headers_with(
    config: &RemoteConfig,
    transport_label: &str,
    env_lookup: impl Fn(&str) -> Option<String>,
) -> crate::Result<Vec<(String, String)>> {
    let mut headers: Vec<(String, String)> = config
        .headers
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    if let Some(var) = config
        .bearer_token_env_var
        .as_deref()
        .map(str::trim)
        .filter(|var| !var.is_empty())
    {
        let token = env_lookup(var)
            .map(|token| token.trim().to_string())
            .filter(|token| !token.is_empty())
            .ok_or_else(|| {
                McpError::Config(format!(
                    "MCP {transport_label} bearer token env var \"{var}\" is not set or is empty"
                ))
            })?;
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("authorization"));
        headers.push(("Authorization".to_string(), format!("Bearer {token}")));
    }
    for (name, value) in &headers {
        header_name(name)
            .and_then(|_| header_value(value))
            .map_err(|error| {
                McpError::Config(format!(
                    "invalid MCP {transport_label} header {name:?}: {error}"
                ))
            })?;
    }
    Ok(headers)
}

/// Environment-backed [`remote_headers_with`] (`std::env::var`). Only
/// dedicated `MCP_*` / `OMNICODE_*` variables may be read from the ambient
/// process environment, so a config cannot exfiltrate provider credentials.
pub fn remote_headers(
    config: &RemoteConfig,
    transport_label: &str,
) -> crate::Result<Vec<(String, String)>> {
    if let Some(var) = config
        .bearer_token_env_var
        .as_deref()
        .map(str::trim)
        .filter(|var| !var.is_empty())
        && !(var.starts_with("MCP_") || var.starts_with("OMNICODE_"))
    {
        return Err(McpError::Config(format!(
            "MCP {transport_label} bearer token env var \"{var}\" must start with MCP_ or OMNICODE_"
        )));
    }
    remote_headers_with(config, transport_label, |var| std::env::var(var).ok())
}

/// Streamable HTTP transport for one remote MCP server.
pub struct HttpTransport {
    endpoint: String,
    client: EgressClient,
    headers: Vec<(String, String)>,
    session_id: Mutex<Option<String>>,
    next_id: AtomicU64,
    notifications: Mutex<Vec<JsonRpcMessage>>,
    max_response_bytes: usize,
}

impl HttpTransport {
    /// Build an HTTP transport from a remote server config. Endpoint policy is
    /// enforced both by the caller and by the egress client.
    pub fn new(config: &RemoteConfig, transport_label: &str) -> crate::Result<Self> {
        let endpoint = config.url.trim().to_string();
        let headers = remote_headers(config, transport_label)?;
        let policy = if config.allow_private_network.unwrap_or(false) {
            EgressPolicy::local()
        } else {
            EgressPolicy::strict()
        };
        let client = EgressClient::new(policy).map_err(map_egress)?;
        Ok(Self {
            endpoint,
            client,
            headers,
            session_id: Mutex::new(None),
            next_id: AtomicU64::new(1),
            notifications: Mutex::new(Vec::new()),
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
        })
    }

    /// Current `Mcp-Session-Id` (if the server assigned one).
    pub fn session_id(&self) -> Option<String> {
        self.session_id.lock().ok().and_then(|slot| slot.clone())
    }

    /// Drain queued server notifications received before/between responses.
    pub fn drain_notifications(&self) -> Vec<JsonRpcMessage> {
        self.notifications
            .lock()
            .map(|mut queue| std::mem::take(&mut *queue))
            .unwrap_or_default()
    }

    fn request_headers(&self) -> crate::Result<HeaderMap> {
        let mut map = HeaderMap::new();
        for (name, value) in &self.headers {
            set_header(&mut map, name, value).map_err(|error| {
                McpError::Config(format!("invalid MCP header {name:?}: {error}"))
            })?;
        }
        set_header(&mut map, "accept", "application/json, text/event-stream")
            .map_err(map_egress)?;
        set_header(&mut map, "content-type", "application/json").map_err(map_egress)?;
        set_header(&mut map, "mcp-protocol-version", PROTOCOL_VERSION).map_err(map_egress)?;
        if let Some(session) = self.session_id() {
            set_header(&mut map, SESSION_HEADER, &session).map_err(map_egress)?;
        }
        Ok(map)
    }

    fn store_session(&self, headers: &[(String, String)]) {
        let Some((_, value)) = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(SESSION_HEADER))
        else {
            return;
        };
        let value = value.trim();
        if value.is_empty() {
            return;
        }
        if let Ok(mut slot) = self.session_id.lock() {
            *slot = Some(value.to_string());
        }
    }

    fn push_notification(&self, message: JsonRpcMessage) {
        if let Ok(mut queue) = self.notifications.lock() {
            queue.push(message);
            if queue.len() > 256 {
                queue.remove(0);
            }
        }
    }

    async fn post_and_parse(
        &self,
        headers: &HeaderMap,
        body: &Value,
        expected_id: Option<u64>,
    ) -> crate::Result<Value> {
        let response = self
            .client
            .post_streaming(&self.endpoint, headers, body)
            .await
            .map_err(map_egress)?;
        self.handle_response(response, expected_id).await
    }

    async fn handle_response(
        &self,
        response: HttpStreamResponse,
        expected_id: Option<u64>,
    ) -> crate::Result<Value> {
        self.store_session(&response.headers);
        match response.body {
            HttpStreamBody::Text(text) => {
                let Some(expected_id) = expected_id else {
                    // Notifications accept any 2xx (202/204/200 empty body).
                    return Ok(Value::Null);
                };
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    return Err(McpError::Protocol(
                        "HTTP response body is empty (expected JSON-RPC response)".into(),
                    ));
                }
                let value: Value = serde_json::from_str(trimmed).map_err(|error| {
                    McpError::Protocol(format!("invalid JSON-RPC response body: {error}"))
                })?;
                self.consume_rpc_value(value, expected_id)?.ok_or_else(|| {
                    McpError::Protocol("JSON-RPC response did not match request id".into())
                })
            }
            HttpStreamBody::Sse(mut stream) => {
                let Some(expected_id) = expected_id else {
                    return Ok(Value::Null);
                };
                let mut budget = self.max_response_bytes;
                while let Some(event) = stream.next_event().await.map_err(map_egress)? {
                    if event.is_done() {
                        break;
                    }
                    let data = event.data.trim();
                    if data.is_empty() {
                        continue;
                    }
                    if data.len() > budget {
                        return Err(McpError::Protocol(format!(
                            "response body exceeds limit of {} bytes",
                            self.max_response_bytes
                        )));
                    }
                    budget -= data.len();
                    let value: Value = serde_json::from_str(data).map_err(|error| {
                        McpError::Protocol(format!("invalid SSE JSON-RPC payload: {error}"))
                    })?;
                    if let Some(result) = self.consume_rpc_value(value, expected_id)? {
                        return Ok(result);
                    }
                }
                Err(McpError::Protocol(
                    "SSE stream ended without a JSON-RPC response".into(),
                ))
            }
        }
    }

    /// Consume one JSON-RPC payload (object or batch), returning the result if
    /// it is the response for `expected_id`. Notifications are queued.
    fn consume_rpc_value(&self, value: Value, expected_id: u64) -> crate::Result<Option<Value>> {
        if let Value::Array(items) = value {
            for item in items {
                if let Some(result) = self.consume_rpc_value(item, expected_id)? {
                    return Ok(Some(result));
                }
            }
            return Ok(None);
        }
        let message: JsonRpcMessage = serde_json::from_value(value)
            .map_err(|error| McpError::Protocol(format!("invalid JSON-RPC message: {error}")))?;
        if message.is_response() {
            let id = message.id.as_ref().and_then(Value::as_u64);
            if id != Some(expected_id) {
                return Ok(None);
            }
            if let Some(error) = message.error {
                return Err(McpError::Rpc {
                    code: error.code,
                    message: error.message,
                });
            }
            return Ok(Some(message.result.unwrap_or(Value::Null)));
        }
        if message.method.is_some() || message.id.is_some() {
            self.push_notification(message);
        }
        Ok(None)
    }

    async fn close_session(&self) {
        let Some(session) = self.session_id.lock().ok().and_then(|mut slot| slot.take()) else {
            return;
        };
        let mut headers = HeaderMap::new();
        for (name, value) in &self.headers {
            let _ = set_header(&mut headers, name, value);
        }
        let _ = set_header(&mut headers, SESSION_HEADER, &session);
        let _ = set_header(&mut headers, "mcp-protocol-version", PROTOCOL_VERSION);
        let request = self.client.delete(&self.endpoint, &headers);
        let _ = tokio::time::timeout(Duration::from_millis(CLOSE_TIMEOUT_MS), request).await;
    }
}

#[async_trait]
impl Transport for HttpTransport {
    async fn request(&self, method: &str, params: Value, timeout_ms: u64) -> crate::Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let message = JsonRpcMessage::request(id, method, params);
        let body = serde_json::to_value(&message)?;
        let headers = self.request_headers()?;
        let timeout_ms = timeout_ms.max(1);
        match tokio::time::timeout(
            Duration::from_millis(timeout_ms),
            self.post_and_parse(&headers, &body, Some(id)),
        )
        .await
        {
            Ok(result) => result,
            Err(_) => Err(McpError::Timeout(timeout_ms)),
        }
    }

    async fn notify(&self, method: &str, params: Value) -> crate::Result<()> {
        let message = JsonRpcMessage::notification(method, params);
        let body = serde_json::to_value(&message)?;
        let headers = self.request_headers()?;
        match tokio::time::timeout(
            Duration::from_millis(DEFAULT_NOTIFY_TIMEOUT_MS),
            self.post_and_parse(&headers, &body, None),
        )
        .await
        {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(McpError::Timeout(DEFAULT_NOTIFY_TIMEOUT_MS)),
        }
    }

    async fn close(&self) -> crate::Result<()> {
        self.close_session().await;
        Ok(())
    }

    fn drain_notifications(&self) -> Vec<JsonRpcMessage> {
        HttpTransport::drain_notifications(self)
    }
}

pub(crate) fn map_egress(error: EgressError) -> McpError {
    match error {
        EgressError::BodyTooLarge { limit } => {
            McpError::Protocol(format!("response body exceeds limit of {limit} bytes"))
        }
        EgressError::StreamStalled { timeout_ms } => McpError::Timeout(timeout_ms),
        EgressError::InvalidUrl(_)
        | EgressError::BadScheme(_)
        | EgressError::CredentialsInUrl(_)
        | EgressError::NoHost(_)
        | EgressError::PrivateNetwork(_)
        | EgressError::Unresolved(_)
        | EgressError::TooManyRedirects(_)
        | EgressError::HostNotAllowed(_)
        | EgressError::Broker(_) => McpError::Policy(error.to_string()),
        EgressError::Http(text) => McpError::Http(text),
        EgressError::Request(text) => McpError::Protocol(format!("HTTP request failed: {text}")),
    }
}
