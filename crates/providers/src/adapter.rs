//! Provider client: auth headers, endpoint config, and wire-protocol dispatch.

use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use omnicode_egress::policy::EgressPolicy;
use omnicode_egress::{EgressClient, EgressError, HeaderMap, redact_keys, set_header, with_bearer};

use crate::credential_pool;
use crate::error::ProviderError;
use crate::types::{
    AuthStyle, ModelRequest, ModelResponse, StopReason, StreamEvent, ToolCallOut, Usage, Wire,
};

/// Auth + endpoint configuration for one model provider.
#[derive(Clone, PartialEq, Eq)]
pub struct ProviderConfig {
    pub id: String,
    pub base_url: String,
    pub wire: Wire,
    pub auth: AuthStyle,
    /// Custom auth header name when `auth == CustomHeader`.
    pub header: Option<String>,
    /// API key (already resolved from env/store); first key of the pool.
    pub api_key: Option<String>,
    /// Ordered credential pool keys (empty for single anonymous/no-key configs).
    pub api_keys: Vec<String>,
    /// Extra per-provider HTTP headers (lowest precedence; env
    /// `OMNICODE_CUSTOM_HEADERS` merges underneath these).
    pub custom_headers: Vec<(String, String)>,
}

impl fmt::Debug for ProviderConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProviderConfig")
            .field("id", &self.id)
            .field("base_url", &self.base_url)
            .field("wire", &self.wire)
            .field("auth", &self.auth)
            .field("header", &self.header)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("api_keys", &format!("<{} keys>", self.api_keys.len()))
            .field("custom_headers", &self.custom_headers.len())
            .finish()
    }
}

impl ProviderConfig {
    /// Build the request headers for this provider using the active key.
    pub fn request_headers(&self) -> Result<HeaderMap, ProviderError> {
        let mut map = HeaderMap::new();
        crate::custom_headers::apply_custom_headers(
            &mut map,
            &crate::custom_headers::env_custom_headers(),
        );
        crate::custom_headers::apply_custom_headers(&mut map, &self.custom_headers);
        if !map.contains_key("accept") {
            set_header(&mut map, "accept", "application/json")?;
        }
        match self.auth {
            AuthStyle::Bearer => {
                if let Some(key) = &self.api_key {
                    map = with_bearer(map, key)?;
                }
            }
            AuthStyle::ApiKey => {
                let key = self
                    .api_key
                    .as_deref()
                    .ok_or_else(|| ProviderError::MissingApiKey(self.id.clone()))?;
                set_header(&mut map, "x-api-key", key)?;
            }
            AuthStyle::CustomHeader => {
                if let Some(key) = &self.api_key {
                    let name = self.header.as_deref().unwrap_or("x-goog-api-key");
                    set_header(&mut map, name, key)?;
                }
            }
            AuthStyle::None => {}
        }
        Ok(map)
    }

    /// Effective ordered key pool: `api_keys` when present, else `api_key`.
    pub fn effective_api_keys(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let source: Vec<&String> = if !self.api_keys.is_empty() {
            self.api_keys.iter().collect()
        } else {
            self.api_key.iter().collect()
        };
        for key in source {
            let trimmed = key.trim();
            if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
                out.push(trimmed.to_string());
            }
        }
        out
    }

    /// Scrub every known key value from an error/message.
    pub fn redact(&self, text: &str) -> String {
        redact_keys(text, &self.effective_api_keys())
    }
}

/// A provider bound to an egress client and the shared credential pool.
#[derive(Clone)]
pub struct Provider {
    pub config: ProviderConfig,
    pub client: EgressClient,
    pool_scope: String,
    call_scope: String,
    model_info: Option<crate::model_info::ModelInfo>,
    /// Observed OpenAI-compatible reasoning field dialect (per endpoint,
    /// shared across cloned attempts of this provider instance).
    reasoning_dialect: Arc<Mutex<Option<String>>>,
}

impl Provider {
    /// Build a provider client with the given egress policy. Syncs the ordered
    /// key pool and applies the configured stream watchdog timeout.
    pub fn new(mut config: ProviderConfig, policy: EgressPolicy) -> Result<Self, ProviderError> {
        if config.api_keys.is_empty()
            && let Some(key) = config.api_key.clone().filter(|k| !k.trim().is_empty())
        {
            config.api_keys.push(key);
        }
        if config.api_key.is_none() {
            config.api_key = config.api_keys.first().cloned();
        }
        let timeout = crate::watchdog::stream_idle_timeout();
        let client = EgressClient::new(policy)?.with_stream_timeout(timeout);
        let pool_scope = credential_pool::scope_key(&config.id, &config.base_url);
        let keys = config.effective_api_keys();
        if !keys.is_empty() {
            credential_pool::global_pool().sync_keys(&pool_scope, &keys);
        }
        Ok(Self {
            config,
            client,
            pool_scope,
            call_scope: "default".into(),
            model_info: None,
            reasoning_dialect: Arc::new(Mutex::new(None)),
        })
    }

    /// Attach resolved model metadata (capabilities, limits, reasoning hints).
    pub fn with_model_info(mut self, info: crate::model_info::ModelInfo) -> Self {
        self.model_info = Some(info);
        self
    }

    /// Resolved model metadata when attached by the host runtime.
    pub fn model_info(&self) -> Option<&crate::model_info::ModelInfo> {
        self.model_info.as_ref()
    }

    /// Explicit reasoning key, if configured on the attached model metadata.
    pub(crate) fn explicit_reasoning_key(&self) -> Option<String> {
        self.model_info
            .as_ref()
            .and_then(|info| info.reasoning_key.clone())
            .map(|key| key.trim().to_string())
            .filter(|key| !key.is_empty())
    }

    /// Outbound reasoning key: explicit config > observed dialect > default.
    pub(crate) fn reasoning_key(&self) -> String {
        if let Some(explicit) = self.explicit_reasoning_key() {
            return explicit;
        }
        self.reasoning_dialect
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
            .unwrap_or_else(|| "reasoning_content".to_string())
    }

    /// Remember the inbound dialect observed from the peer (ignored when an
    /// explicit reasoning key pins it).
    pub(crate) fn observe_reasoning_key(&self, key: &str) {
        if self.explicit_reasoning_key().is_some() {
            return;
        }
        if let Ok(mut slot) = self.reasoning_dialect.lock() {
            *slot = Some(key.to_string());
        }
    }

    /// Name the calling context (aux task or child id) for pool selection.
    pub fn scoped(mut self, scope: impl Into<String>) -> Self {
        self.call_scope = scope.into();
        self
    }

    /// Override the idle watchdog timeout for this provider instance.
    pub fn with_stream_timeout(mut self, timeout: Duration) -> Self {
        self.client = self.client.with_stream_timeout(timeout);
        self
    }

    pub fn pool_scope(&self) -> &str {
        &self.pool_scope
    }

    pub fn call_scope(&self) -> &str {
        &self.call_scope
    }

    /// Stream a model request, returning every event once the response ends.
    pub async fn stream(&self, request: &ModelRequest) -> Result<Vec<StreamEvent>, ProviderError> {
        let mut out = Vec::new();
        self.stream_with(request, |event| out.push(event)).await?;
        Ok(out)
    }

    /// Stream a model request, invoking `on_event` as each event arrives.
    ///
    /// Multi-key pools rotate keys on retryable failures before any output,
    /// apply per-key cooldowns and one bounded rate-limit backoff retry.
    pub async fn stream_with<F>(
        &self,
        request: &ModelRequest,
        on_event: F,
    ) -> Result<Usage, ProviderError>
    where
        F: FnMut(StreamEvent),
    {
        crate::stream_pool::stream_with_pool(self, request, on_event).await
    }

    pub(crate) async fn stream_once<F>(
        &self,
        request: &ModelRequest,
        key: Option<&str>,
        emitted: &mut bool,
        on_event: &mut F,
    ) -> Result<Usage, ProviderError>
    where
        F: FnMut(StreamEvent),
    {
        let mut config = self.config.clone();
        config.api_key = key.map(str::to_string);
        let attempt = Provider {
            config,
            client: self.client.clone(),
            pool_scope: self.pool_scope.clone(),
            call_scope: self.call_scope.clone(),
            model_info: self.model_info.clone(),
            reasoning_dialect: self.reasoning_dialect.clone(),
        };
        let mut observed = |event: StreamEvent| {
            *emitted = true;
            on_event(event);
        };
        let result = match attempt.config.wire {
            Wire::OpenAiChat | Wire::OpenAiResponses => {
                crate::openai::stream(&attempt, request, &mut observed).await
            }
            Wire::Anthropic => crate::anthropic::stream(&attempt, request, &mut observed).await,
            Wire::GoogleGenAi => crate::google::stream(&attempt, request, &mut observed).await,
            Wire::VertexAi => crate::vertex::stream(&attempt, request, &mut observed).await,
        };
        result.map_err(|error| match error {
            ProviderError::Egress(EgressError::StreamStalled { timeout_ms }) => {
                ProviderError::StreamStalled { timeout_ms }
            }
            other => other,
        })
    }

    /// Run a request and assemble the full response.
    pub async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        let events = self.stream(request).await?;
        Ok(assemble(&events))
    }

    /// List available model ids from the provider's `/models` route.
    pub async fn list_models(&self) -> Result<Vec<String>, ProviderError> {
        let result = crate::models::list_models(self).await;
        result.map_err(|error| error.redact(&self.config.effective_api_keys()))
    }

    /// Active health probe against the models endpoint.
    pub async fn probe_health(&self, timeout_ms: u64) -> crate::health::HealthProbe {
        crate::health::probe(self, timeout_ms).await
    }
}

/// Assemble streaming events into a response.
pub fn assemble(events: &[StreamEvent]) -> ModelResponse {
    let mut out = ModelResponse::default();
    for event in events {
        match event {
            StreamEvent::TextDelta { text } => out.text.push_str(text),
            StreamEvent::ThinkingDelta { text } => out.thinking.push_str(text),
            StreamEvent::ThinkingSignature { signature } => {
                out.thinking_signature = Some(signature.clone());
            }
            StreamEvent::CompactionItem {
                id,
                encrypted_content,
            } => out.compaction_items.push(crate::types::CompactionItemOut {
                id: id.clone(),
                encrypted_content: encrypted_content.clone(),
            }),
            StreamEvent::ToolCallDelta { .. } => {}
            StreamEvent::ToolCall { id, name, args } => out.tool_calls.push(ToolCallOut {
                id: id.clone(),
                name: name.clone(),
                args: args.clone(),
            }),
            StreamEvent::Usage(usage) => out.usage = *usage,
            StreamEvent::Done { stop } => out.stop = *stop,
        }
    }
    out
}

/// Decode an SSE `data:` payload as JSON.
pub(crate) fn parse_sse_json(data: &str) -> Result<serde_json::Value, ProviderError> {
    serde_json::from_str(data).map_err(|e| {
        ProviderError::Decode(format!(
            "bad SSE JSON ({}): {e}",
            data.chars().take(120).collect::<String>()
        ))
    })
}

/// Join a base URL and path without double slashes.
pub(crate) fn join_url(base: &str, path: &str) -> String {
    format!(
        "{}/{}",
        base.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

/// Parse token usage from a JSON object across vendor field names.
pub(crate) fn parse_usage(value: &serde_json::Value) -> Usage {
    let get = |key: &str| value.get(key).and_then(|v| v.as_u64()).unwrap_or(0);
    Usage {
        input_tokens: get("input_tokens")
            .max(get("prompt_tokens"))
            .max(get("promptTokenCount")),
        output_tokens: get("output_tokens")
            .max(get("completion_tokens"))
            .max(get("candidatesTokenCount")),
        cache_read_tokens: get("cache_read_input_tokens")
            .max(get("cached_tokens"))
            .max(get("cachedContentTokenCount")),
        cache_write_tokens: get("cache_creation_input_tokens"),
    }
}

/// Map an internal thinking-effort token to a provider wire value.
///
/// `on`/`off` are UI-level toggles with no chat-completions encoding (the old
/// CLI did the same: `on` sent nothing, `off` sent nothing unless the model
/// declared an explicit off value). Only concrete efforts (`low`, `medium`,
/// `high`, `none`, …) are passed through verbatim.
pub(crate) fn wire_effort(effort: Option<&str>) -> Option<&str> {
    match effort.map(str::trim) {
        None | Some("") | Some("on") | Some("off") => None,
        Some(other) => Some(other),
    }
}

/// Assemble streamed tool-call argument fragments.
pub(crate) fn assemble_args(fragments: &[String]) -> serde_json::Value {
    let joined: String = fragments.concat();
    if joined.trim().is_empty() {
        return serde_json::json!({});
    }
    serde_json::from_str(&joined).unwrap_or(serde_json::json!({ "_raw": joined }))
}

/// Map a provider stop reason string to our enum.
pub(crate) fn map_stop(reason: &str) -> StopReason {
    match reason {
        "stop" | "end_turn" | "STOP" => StopReason::EndTurn,
        "tool_calls" | "tool_use" | "function_call" => StopReason::ToolUse,
        "length" | "max_tokens" | "MAX_TOKENS" => StopReason::MaxTokens,
        "stop_sequence" => StopReason::StopSequence,
        "content_filter" | "SAFETY" | "RECITATION" | "PROHIBITED_CONTENT" | "BLOCKLIST"
        | "SPII" => StopReason::ContentFilter,
        _ => StopReason::Other,
    }
}
