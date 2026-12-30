//! Anthropic Messages adapter (SSE streaming).

use omnicode_egress::{HeaderMap, HeaderValue};
use serde_json::Value;

use crate::adapter::{Provider, assemble_args, join_url, parse_sse_json, parse_usage};
use crate::cache_plan::{self, CachePlanOptions, CacheTtl};
use crate::error::ProviderError;
use crate::types::{ModelRequest, StopReason, StreamEvent, Usage};

pub use crate::anthropic_body::{
    AnthropicBodyOptions, messages_body, messages_body_with_options, messages_body_with_plan,
};

const API_VERSION: &str = "2023-06-01";

/// Stream one request through the Anthropic Messages API.
pub async fn stream<F>(
    provider: &Provider,
    request: &ModelRequest,
    on_event: &mut F,
) -> Result<Usage, ProviderError>
where
    F: FnMut(StreamEvent),
{
    let url = messages_url(&provider.config.base_url);
    let mut headers = provider.config.request_headers()?;
    headers.insert(
        "content-type",
        omnicode_egress::HeaderValue::from_static("application/json"),
    );
    headers.insert(
        "anthropic-version",
        omnicode_egress::HeaderValue::from_static(API_VERSION),
    );
    let plan = cache_plan::plan_for(
        request,
        provider.config.wire,
        &provider.config.base_url,
        CachePlanOptions::from_env(),
    );
    if plan.enabled && plan.ttl == CacheTtl::OneHour {
        headers.insert(
            "anthropic-beta",
            HeaderValue::from_static("extended-cache-ttl-2025-04-11"),
        );
    }
    let options = AnthropicBodyOptions {
        adaptive_thinking: provider
            .model_info()
            .and_then(|info| info.adaptive_thinking)
            .unwrap_or(false),
    };
    let body = messages_body_with_options(request, &plan, options);
    let mut stream = provider.client.post_sse(&url, &headers, &body).await?;
    let mut usage = Usage::default();
    let mut stop = StopReason::EndTurn;
    // Partial tool_use blocks by content-block index.
    let mut blocks: std::collections::BTreeMap<u64, (String, String, Vec<String>)> =
        Default::default();
    let mut saw_tool = false;
    let mut saw_stop = false;
    let mut saw_output = false;

    while let Some(event) = stream.next_event().await? {
        let data = event.data.trim();
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        let value = parse_sse_json(data)?;
        match value.get("type").and_then(|v| v.as_str()).unwrap_or("") {
            "message_start" => {
                if let Some(u) = value.get("message").and_then(|m| m.get("usage")) {
                    usage = parse_usage(u);
                }
            }
            "content_block_start" => {
                let index = value.get("index").and_then(|v| v.as_u64()).unwrap_or(0);
                if let Some(block) = value.get("content_block") {
                    match block.get("type").and_then(|v| v.as_str()).unwrap_or("") {
                        "tool_use" => {
                            let id = block
                                .get("id")
                                .and_then(|v| v.as_str())
                                .unwrap_or("tool_0")
                                .to_string();
                            let name = block
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            on_event(StreamEvent::ToolCallDelta {
                                id: id.clone(),
                                name: (!name.is_empty()).then(|| name.clone()),
                                arguments_part: String::new(),
                            });
                            blocks.insert(index, (id, name, Vec::new()));
                        }
                        "text" => {
                            if let Some(text) = block.get("text").and_then(|v| v.as_str())
                                && !text.is_empty()
                            {
                                saw_output = true;
                                on_event(StreamEvent::TextDelta {
                                    text: text.to_string(),
                                });
                            }
                        }
                        "thinking" => {
                            if let Some(text) = block.get("thinking").and_then(|v| v.as_str())
                                && !text.is_empty()
                            {
                                saw_output = true;
                                on_event(StreamEvent::ThinkingDelta {
                                    text: text.to_string(),
                                });
                            }
                            if let Some(sig) = block
                                .get("signature")
                                .and_then(|v| v.as_str())
                                .filter(|sig| !sig.is_empty())
                            {
                                on_event(StreamEvent::ThinkingSignature {
                                    signature: sig.to_string(),
                                });
                            }
                        }
                        _ => {}
                    }
                }
            }
            "content_block_delta" => {
                let index = value.get("index").and_then(|v| v.as_u64()).unwrap_or(0);
                if let Some(delta) = value.get("delta") {
                    match delta.get("type").and_then(|v| v.as_str()).unwrap_or("") {
                        "text_delta" => {
                            if let Some(text) = delta.get("text").and_then(|v| v.as_str())
                                && !text.is_empty()
                            {
                                saw_output = true;
                                on_event(StreamEvent::TextDelta {
                                    text: text.to_string(),
                                });
                            }
                        }
                        "thinking_delta" => {
                            if let Some(text) = delta.get("thinking").and_then(|v| v.as_str())
                                && !text.is_empty()
                            {
                                saw_output = true;
                                on_event(StreamEvent::ThinkingDelta {
                                    text: text.to_string(),
                                });
                            }
                        }
                        "signature_delta" => {
                            if let Some(sig) = delta.get("signature").and_then(|v| v.as_str())
                                && !sig.is_empty()
                            {
                                on_event(StreamEvent::ThinkingSignature {
                                    signature: sig.to_string(),
                                });
                            }
                        }
                        "input_json_delta" => {
                            if let Some(partial) =
                                delta.get("partial_json").and_then(|v| v.as_str())
                                && let Some(entry) = blocks.get_mut(&index)
                            {
                                entry.2.push(partial.to_string());
                                let (id, name, _) = entry;
                                on_event(StreamEvent::ToolCallDelta {
                                    id: id.clone(),
                                    name: (!name.is_empty()).then(|| name.clone()),
                                    arguments_part: partial.to_string(),
                                });
                            }
                        }
                        _ => {}
                    }
                }
            }
            "content_block_stop" => {
                let index = value.get("index").and_then(|v| v.as_u64()).unwrap_or(0);
                if let Some((id, name, fragments)) = blocks.remove(&index)
                    && !name.is_empty()
                {
                    saw_tool = true;
                    on_event(StreamEvent::ToolCall {
                        id: if id.is_empty() {
                            format!("tool_{index}")
                        } else {
                            id
                        },
                        name,
                        args: assemble_args(&fragments),
                    });
                }
            }
            "message_delta" => {
                if let Some(delta) = value.get("delta")
                    && let Some(reason) = delta.get("stop_reason").and_then(|v| v.as_str())
                {
                    stop = map_anthropic_stop(reason);
                    saw_stop = true;
                }
                if let Some(u) = value.get("usage") {
                    let next = parse_usage(u);
                    if next.output_tokens > 0 {
                        usage.output_tokens = next.output_tokens;
                    }
                    if next.input_tokens > 0 {
                        usage.input_tokens = next.input_tokens;
                    }
                    usage.cache_read_tokens = usage.cache_read_tokens.max(next.cache_read_tokens);
                    usage.cache_write_tokens =
                        usage.cache_write_tokens.max(next.cache_write_tokens);
                }
            }
            "error" => {
                return Err(ProviderError::Http {
                    status: 200,
                    body: value.to_string(),
                });
            }
            _ => {}
        }
    }
    if !saw_stop && (saw_output || saw_tool || usage.total() > 0) {
        return Err(ProviderError::IncompleteStream);
    }
    if saw_tool && stop == StopReason::EndTurn {
        stop = StopReason::ToolUse;
    }
    on_event(StreamEvent::Usage(usage));
    on_event(StreamEvent::Done { stop });
    Ok(usage)
}

fn messages_url(base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    if base.ends_with("/messages") {
        return base.to_string();
    }
    if base.ends_with("/v1") {
        join_url(base, "messages")
    } else {
        join_url(base, "v1/messages")
    }
}

fn map_anthropic_stop(reason: &str) -> StopReason {
    match reason {
        "end_turn" | "stop_sequence" => StopReason::EndTurn,
        "tool_use" => StopReason::ToolUse,
        "max_tokens" => StopReason::MaxTokens,
        "refusal" | "content_filter" => StopReason::ContentFilter,
        _ => StopReason::Other,
    }
}

/// Anthropic `/models` listing (returns ids).
pub async fn list_models(provider: &Provider) -> Result<Vec<String>, ProviderError> {
    let base = provider.config.base_url.trim_end_matches('/');
    let url = if base.ends_with("/v1") {
        join_url(base, "models")
    } else {
        join_url(base, "v1/models")
    };
    let mut headers = provider.config.request_headers()?;
    headers.insert(
        "anthropic-version",
        omnicode_egress::HeaderValue::from_static(API_VERSION),
    );
    let response = provider.client.get_json(&url, &headers).await?;
    if !response.ok() {
        return Err(ProviderError::Http {
            status: response.status,
            body: response.body.chars().take(800).collect(),
        });
    }
    let value: Value = response
        .json()
        .map_err(|e| ProviderError::Decode(e.to_string()))?;
    Ok(extract_model_ids(&value))
}

pub(crate) fn extract_model_ids(value: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(data) = value.get("data").and_then(|v| v.as_array()) {
        for item in data {
            if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                out.push(id.to_string());
            }
        }
    }
    out
}

/// Silence unused `HeaderMap` import in some feature builds.
#[allow(dead_code)]
fn _headers(_: &HeaderMap) {}
