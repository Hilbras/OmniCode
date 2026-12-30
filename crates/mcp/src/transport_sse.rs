//! Legacy MCP SSE transport (spec 0030b): GET event stream, `endpoint` event,
//! JSON-RPC POSTs to that endpoint, responses delivered over SSE, reconnect
//! with backoff and `Last-Event-ID`, close.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use omnicode_egress::{
    EgressClient, EgressPolicy, HeaderMap, HttpStreamBody, HttpStreamResponse, set_header,
};
use serde_json::Value;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::config::RemoteConfig;
use crate::oauth_metadata::admit_url;
use crate::policy::endpoint_policy;
use crate::protocol::{JsonRpcMessage, McpError};
use crate::transport::Transport;
use crate::transport_http::{map_egress, remote_headers};
use crate::transport_sse_shared::SseShared;

/// Initial reconnect delay after an SSE stream ends/fails.
pub const SSE_RECONNECT_BASE_MS: u64 = 200;
/// Maximum reconnect delay.
pub const SSE_RECONNECT_MAX_MS: u64 = 5_000;
const NOTIFY_TIMEOUT_MS: u64 = 30_000;

/// Legacy SSE transport for one remote MCP server.
pub struct SseTransport {
    sse_url: String,
    client: EgressClient,
    headers: Vec<(String, String)>,
    allow_private_network: bool,
    shared: Arc<SseShared>,
    next_id: AtomicU64,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl SseTransport {
    /// Start the SSE reader loop and wait until the server sends its
    /// `endpoint` event (or a typed startup error/timeout).
    pub async fn start(
        config: &RemoteConfig,
        transport_label: &str,
        startup_timeout_ms: u64,
    ) -> crate::Result<Arc<Self>> {
        let allow_private = config.allow_private_network.unwrap_or(false);
        endpoint_policy(&config.url, allow_private)
            .map_err(|error| McpError::Policy(error.to_string()))?;
        admit_url(&config.url, allow_private)?;
        let headers = remote_headers(config, transport_label)?;
        let policy = if allow_private {
            EgressPolicy::local()
        } else {
            EgressPolicy::strict()
        };
        let client = EgressClient::new(policy).map_err(map_egress)?;
        let shared = SseShared::new();
        let (startup_tx, startup_rx) = oneshot::channel();
        if let Ok(mut slot) = shared.startup.lock() {
            *slot = Some(startup_tx);
        }
        let transport = Arc::new(Self {
            sse_url: config.url.trim().to_string(),
            client,
            headers,
            allow_private_network: allow_private,
            shared,
            next_id: AtomicU64::new(1),
            task: Mutex::new(None),
        });
        let inner = transport.clone();
        let handle = tokio::spawn(async move { inner.reader_loop().await });
        if let Ok(mut slot) = transport.task.lock() {
            *slot = Some(handle);
        }
        let timeout_ms = startup_timeout_ms.max(1);
        match tokio::time::timeout(Duration::from_millis(timeout_ms), startup_rx).await {
            Ok(Ok(Ok(()))) => Ok(transport),
            Ok(Ok(Err(error))) => {
                transport.stop_task();
                Err(error)
            }
            Ok(Err(_)) => {
                transport.stop_task();
                Err(McpError::Protocol(
                    "SSE reader stopped before endpoint event".into(),
                ))
            }
            Err(_) => {
                transport.stop_task();
                Err(McpError::Timeout(timeout_ms))
            }
        }
    }

    /// Current POST endpoint advertised by the server.
    pub fn endpoint(&self) -> Option<String> {
        self.shared
            .endpoint
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
    }

    /// Last seen SSE event id (sent as `Last-Event-ID` on reconnect).
    pub fn last_event_id(&self) -> Option<String> {
        self.shared
            .last_event_id
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
    }

    /// Drain queued server notifications received over the SSE stream.
    pub fn drain_notifications(&self) -> Vec<JsonRpcMessage> {
        self.shared
            .notifications
            .lock()
            .map(|mut queue| std::mem::take(&mut *queue))
            .unwrap_or_default()
    }

    fn stop_task(&self) {
        if let Ok(mut slot) = self.task.lock()
            && let Some(handle) = slot.take()
        {
            handle.abort();
        }
    }

    fn sse_headers(&self) -> crate::Result<HeaderMap> {
        let mut map = HeaderMap::new();
        for (name, value) in &self.headers {
            set_header(&mut map, name, value).map_err(|error| {
                McpError::Config(format!("invalid MCP SSE header {name:?}: {error}"))
            })?;
        }
        set_header(&mut map, "accept", "text/event-stream").map_err(map_egress)?;
        set_header(&mut map, "cache-control", "no-cache").map_err(map_egress)?;
        if let Some(last_id) = self.last_event_id() {
            set_header(&mut map, "last-event-id", &last_id).map_err(map_egress)?;
        }
        Ok(map)
    }

    fn post_headers(&self) -> crate::Result<HeaderMap> {
        let mut map = HeaderMap::new();
        for (name, value) in &self.headers {
            set_header(&mut map, name, value).map_err(|error| {
                McpError::Config(format!("invalid MCP SSE header {name:?}: {error}"))
            })?;
        }
        set_header(&mut map, "accept", "application/json").map_err(map_egress)?;
        set_header(&mut map, "content-type", "application/json").map_err(map_egress)?;
        Ok(map)
    }

    fn resolve_endpoint(&self, raw: &str) -> crate::Result<String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err(McpError::Protocol("SSE endpoint event is empty".into()));
        }
        let base = omnicode_egress::Url::parse(&self.sse_url)
            .map_err(|error| McpError::Protocol(format!("invalid SSE base URL: {error}")))?;
        let resolved = base
            .join(raw)
            .map_err(|error| McpError::Protocol(format!("invalid SSE endpoint event: {error}")))?;
        if resolved.scheme() != "http" && resolved.scheme() != "https" {
            return Err(McpError::Policy(format!(
                "SSE endpoint must be http(s): {resolved}"
            )));
        }
        admit_url(resolved.as_str(), self.allow_private_network)?;
        Ok(resolved.to_string())
    }

    async fn post_message(&self, body: &Value) -> crate::Result<()> {
        let endpoint = self
            .endpoint()
            .ok_or_else(|| McpError::Protocol("SSE endpoint event not received yet".into()))?;
        let headers = self.post_headers()?;
        let response = self
            .client
            .post_json(&endpoint, &headers, body)
            .await
            .map_err(map_egress)?;
        if !(200..300).contains(&response.status) {
            let detail: String = response.body.chars().take(300).collect();
            return Err(McpError::Http(format!(
                "POST {endpoint} returned HTTP {}: {detail}",
                response.status
            )));
        }
        Ok(())
    }

    async fn sleep_or_closed(&self, delay_ms: u64) -> bool {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {
                self.shared.closed.load(Ordering::SeqCst)
            }
            _ = self.shared.close_notify.notified() => true,
        }
    }

    async fn reader_loop(self: Arc<Self>) {
        let mut backoff = SSE_RECONNECT_BASE_MS;
        let mut ready = false;
        loop {
            if self.shared.closed.load(Ordering::SeqCst) {
                break;
            }
            let headers = match self.sse_headers() {
                Ok(headers) => headers,
                Err(error) => {
                    if !ready {
                        self.shared.complete_startup(Err(error));
                    }
                    break;
                }
            };
            let stream_result = self.client.get_streaming(&self.sse_url, &headers).await;
            let mut stream = match stream_result {
                Ok(HttpStreamResponse {
                    body: HttpStreamBody::Sse(stream),
                    ..
                }) => stream,
                Ok(HttpStreamResponse {
                    body: HttpStreamBody::Text(_),
                    ..
                }) => {
                    let error = McpError::Protocol(format!(
                        "SSE endpoint '{}' did not return text/event-stream",
                        self.sse_url
                    ));
                    if !ready {
                        self.shared.complete_startup(Err(error));
                        break;
                    }
                    if self.sleep_or_closed(backoff).await {
                        break;
                    }
                    backoff = (backoff * 2).min(SSE_RECONNECT_MAX_MS);
                    continue;
                }
                Err(error) => {
                    let mapped = map_egress(error);
                    if !ready {
                        self.shared.complete_startup(Err(mapped));
                        break;
                    }
                    if self.sleep_or_closed(backoff).await {
                        break;
                    }
                    backoff = (backoff * 2).min(SSE_RECONNECT_MAX_MS);
                    continue;
                }
            };
            while let Some(event) = match stream.next_event().await {
                Ok(Some(event)) => Some(event),
                Ok(None) => None,
                Err(error) => {
                    if !ready {
                        self.shared.complete_startup(Err(map_egress(error)));
                        return;
                    }
                    None
                }
            } {
                if self.shared.closed.load(Ordering::SeqCst) {
                    break;
                }
                if let Some(id) = &event.id
                    && let Ok(mut slot) = self.shared.last_event_id.lock()
                {
                    *slot = Some(id.clone());
                }
                match event.event.as_deref() {
                    Some("endpoint") => match self.resolve_endpoint(&event.data) {
                        Ok(endpoint) => {
                            if let Ok(mut slot) = self.shared.endpoint.lock() {
                                *slot = Some(endpoint);
                            }
                            ready = true;
                            self.shared.complete_startup(Ok(()));
                        }
                        Err(error) => {
                            if !ready {
                                self.shared.complete_startup(Err(error));
                                return;
                            }
                        }
                    },
                    Some("message") | None => {
                        let data = event.data.trim();
                        if data.is_empty() {
                            continue;
                        }
                        match serde_json::from_str::<Value>(data) {
                            Ok(value) => {
                                backoff = SSE_RECONNECT_BASE_MS;
                                self.shared.dispatch_rpc(value);
                            }
                            Err(error) => {
                                if !ready {
                                    self.shared.complete_startup(Err(McpError::Protocol(format!(
                                        "invalid SSE JSON-RPC payload: {error}"
                                    ))));
                                    return;
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            if self.shared.closed.load(Ordering::SeqCst) {
                break;
            }
            if !ready {
                self.shared.complete_startup(Err(McpError::Protocol(
                    "SSE stream ended before endpoint event".into(),
                )));
                break;
            }
            if self.sleep_or_closed(backoff).await {
                break;
            }
            backoff = (backoff * 2).min(SSE_RECONNECT_MAX_MS);
        }
    }
}

#[async_trait]
impl Transport for SseTransport {
    async fn request(&self, method: &str, params: Value, timeout_ms: u64) -> crate::Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (sender, receiver) = oneshot::channel();
        if let Ok(mut pending) = self.shared.pending.lock() {
            pending.insert(id, sender);
        }
        let timeout_ms = timeout_ms.max(1);
        let message = JsonRpcMessage::request(id, method, params);
        let body = serde_json::to_value(&message)?;
        let outcome = tokio::time::timeout(Duration::from_millis(timeout_ms), async move {
            self.post_message(&body).await?;
            match receiver.await {
                Ok(result) => result,
                Err(_) => Err(McpError::Closed),
            }
        })
        .await;
        match outcome {
            Ok(result) => result,
            Err(_) => {
                if let Ok(mut pending) = self.shared.pending.lock() {
                    pending.remove(&id);
                }
                Err(McpError::Timeout(timeout_ms))
            }
        }
    }

    async fn notify(&self, method: &str, params: Value) -> crate::Result<()> {
        let message = JsonRpcMessage::notification(method, params);
        let body = serde_json::to_value(&message)?;
        match tokio::time::timeout(
            Duration::from_millis(NOTIFY_TIMEOUT_MS),
            self.post_message(&body),
        )
        .await
        {
            Ok(result) => result,
            Err(_) => Err(McpError::Timeout(NOTIFY_TIMEOUT_MS)),
        }
    }

    async fn close(&self) -> crate::Result<()> {
        if self.shared.closed.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        self.stop_task();
        self.shared.close_notify.notify_waiters();
        self.shared.fail_pending();
        Ok(())
    }

    fn drain_notifications(&self) -> Vec<JsonRpcMessage> {
        SseTransport::drain_notifications(self)
    }
}
