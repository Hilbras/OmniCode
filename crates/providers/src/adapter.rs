//! Provider client: auth headers, endpoint config, and wire-protocol dispatch.

use omnicode_egress::EgressClient;
use omnicode_egress::policy::EgressPolicy;
use omnicode_egress::{HeaderMap, set_header, with_bearer};

use crate::error::ProviderError;
use crate::types::{
    AuthStyle, ModelRequest, ModelResponse, StopReason, StreamEvent, ToolCallOut, Usage, Wire,
};

/// Auth + endpoint configuration for one model provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderConfig {
    pub id: String,
    pub base_url: String,
    pub wire: Wire,
    pub auth: AuthStyle,
    /// Custom auth header name when `auth == CustomHeader`.
    pub header: Option<String>,
    /// API key (already resolved from env/store).
    pub api_key: Option<String>,
}

impl ProviderConfig {
    /// Build the request headers for this provider.
    pub fn request_headers(&self) -> Result<HeaderMap, ProviderError> {
        let mut map = HeaderMap::new();
        set_header(&mut map, "accept", "application/json")?;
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
                let name = match self.wire {
                    Wire::Anthropic => "x-api-key",
                    _ => "x-api-key",
                };
                set_header(&mut map, name, key)?;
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
}

/// A provider bound to an egress client.
pub struct Provider {
    pub config: ProviderConfig,
    pub client: EgressClient,
}

impl Provider {
    /// Build a provider client with the given egress policy.
    pub fn new(config: ProviderConfig, policy: EgressPolicy) -> Result<Self, ProviderError> {
        let client = EgressClient::new(policy)?;
        Ok(Self { config, client })
    }

    /// Stream a model request, returning every event once the response ends.
    pub async fn stream(&self, request: &ModelRequest) -> Result<Vec<StreamEvent>, ProviderError> {
        let mut out = Vec::new();
        self.stream_with(request, |event| out.push(event)).await?;
        Ok(out)
    }

    /// Stream a model request, invoking `on_event` as each event arrives.
    pub async fn stream_with<F>(
        &self,
        request: &ModelRequest,
        mut on_event: F,
    ) -> Result<Usage, ProviderError>
    where
        F: FnMut(StreamEvent),
    {
        match self.config.wire {
            Wire::OpenAiChat | Wire::OpenAiResponses => {
                crate::openai::stream(self, request, &mut on_event).await
            }
            Wire::Anthropic => crate::anthropic::stream(self, request, &mut on_event).await,
            Wire::GoogleGenAi => crate::google::stream(self, request, &mut on_event).await,
        }
    }

    /// Run a request and assemble the full response.
    pub async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        let events = self.stream(request).await?;
        Ok(assemble(&events))
    }

    /// List available model ids from the provider's `/models` route.
    pub async fn list_models(&self) -> Result<Vec<String>, ProviderError> {
        crate::models::list_models(self).await
    }
}

/// Assemble streaming events into a response.
pub fn assemble(events: &[StreamEvent]) -> ModelResponse {
    let mut out = ModelResponse::default();
    for event in events {
        match event {
            StreamEvent::TextDelta { text } => out.text.push_str(text),
            StreamEvent::ThinkingDelta { text } => out.thinking.push_str(text),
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
