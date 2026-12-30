//! Google GenAI adapter (`:streamGenerateContent`, SSE alt=sse).

use omnicode_egress::HeaderMap;
use serde_json::{Value, json};

use crate::adapter::{Provider, join_url, parse_sse_json, parse_usage};
use crate::error::ProviderError;
use crate::types::{
    Block, ModelRequest, Role, StopReason, StreamEvent, ToolChoice, Usage, canonical_tool_specs,
};

/// Stream one request through Google GenAI.
pub async fn stream<F>(
    provider: &Provider,
    request: &ModelRequest,
    on_event: &mut F,
) -> Result<Usage, ProviderError>
where
    F: FnMut(StreamEvent),
{
    let url = stream_url(&provider.config.base_url, &request.model);
    stream_with_url(provider, request, &url, on_event).await
}

/// Stream one request through Google GenAI/Vertex at an explicit URL (body
/// and SSE parsing shared by both wires).
pub(crate) async fn stream_with_url<F>(
    provider: &Provider,
    request: &ModelRequest,
    url: &str,
    on_event: &mut F,
) -> Result<Usage, ProviderError>
where
    F: FnMut(StreamEvent),
{
    let mut headers = provider.config.request_headers()?;
    headers.insert(
        "content-type",
        omnicode_egress::HeaderValue::from_static("application/json"),
    );
    let body = generate_body(request);
    let mut stream = provider.client.post_sse(url, &headers, &body).await?;
    let mut usage = Usage::default();
    let mut stop = StopReason::EndTurn;
    let mut saw_tool = false;
    let mut call_counter = 0u64;
    let mut saw_finish = false;
    let mut saw_output = false;

    while let Some(event) = stream.next_event().await? {
        let data = event.data.trim();
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        let value = parse_sse_json(data)?;
        if let Some(error) = value.get("error") {
            return Err(ProviderError::Http {
                status: 200,
                body: error.to_string(),
            });
        }
        if let Some(meta) = value.get("usageMetadata") {
            usage = parse_usage(meta);
        }
        let Some(candidates) = value.get("candidates").and_then(|v| v.as_array()) else {
            continue;
        };
        for candidate in candidates {
            if let Some(reason) = candidate.get("finishReason").and_then(|v| v.as_str()) {
                stop = map_finish(reason);
                saw_finish = true;
            }
            if let Some(content) = candidate.get("content")
                && let Some(parts) = content.get("parts").and_then(|v| v.as_array())
            {
                for part in parts {
                    if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                        let is_thought = part
                            .get("thought")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        if !text.is_empty() {
                            saw_output = true;
                            if is_thought {
                                on_event(StreamEvent::ThinkingDelta {
                                    text: text.to_string(),
                                });
                            } else {
                                on_event(StreamEvent::TextDelta {
                                    text: text.to_string(),
                                });
                            }
                        }
                        if is_thought
                            && let Some(sig) = part
                                .get("thoughtSignature")
                                .or_else(|| part.get("thought_signature"))
                                .and_then(|v| v.as_str())
                                .filter(|sig| !sig.is_empty())
                        {
                            on_event(StreamEvent::ThinkingSignature {
                                signature: sig.to_string(),
                            });
                        }
                    }
                    if let Some(call) = part.get("functionCall") {
                        let name = call
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        if !name.is_empty() {
                            call_counter += 1;
                            let id = call
                                .get("id")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| format!("call_{call_counter}"));
                            let args = call.get("args").cloned().unwrap_or(json!({}));
                            saw_tool = true;
                            saw_output = true;
                            on_event(StreamEvent::ToolCallDelta {
                                id: id.clone(),
                                name: Some(name.clone()),
                                arguments_part: args.to_string(),
                            });
                            on_event(StreamEvent::ToolCall { id, name, args });
                        }
                    }
                }
            }
        }
    }
    if !saw_finish && (saw_output || saw_tool || usage.total() > 0) {
        return Err(ProviderError::IncompleteStream);
    }
    if saw_tool && stop == StopReason::EndTurn {
        stop = StopReason::ToolUse;
    }
    on_event(StreamEvent::Usage(usage));
    on_event(StreamEvent::Done { stop });
    Ok(usage)
}

fn stream_url(base_url: &str, model: &str) -> String {
    let base = base_url.trim_end_matches('/');
    let model = model.trim_start_matches("models/");
    if base.contains(":streamGenerateContent") {
        return base.to_string();
    }
    if base.ends_with("/v1beta") || base.ends_with("/v1") {
        format!("{base}/models/{model}:streamGenerateContent?alt=sse")
    } else {
        format!("{base}/v1beta/models/{model}:streamGenerateContent?alt=sse")
    }
}

fn map_finish(reason: &str) -> StopReason {
    match reason {
        "STOP" => StopReason::EndTurn,
        "MAX_TOKENS" => StopReason::MaxTokens,
        "SAFETY" | "RECITATION" | "PROHIBITED_CONTENT" | "BLOCKLIST" | "SPII" => {
            StopReason::ContentFilter
        }
        _ => StopReason::Other,
    }
}

/// Build a Google `generateContent` request body.
pub fn generate_body(request: &ModelRequest) -> Value {
    let mut contents: Vec<Value> = Vec::new();
    let mut system_parts: Vec<Value> = Vec::new();
    if let Some(system) = &request.system {
        system_parts.push(json!({"text": system}));
    }
    for message in &request.messages {
        let role = match message.role {
            Role::User | Role::Tool | Role::System => "user",
            Role::Assistant => "model",
        };
        let mut parts: Vec<Value> = Vec::new();
        for block in &message.blocks {
            match block {
                Block::Text { text } => parts.push(json!({"text": text})),
                Block::Thinking { text, signature } => {
                    let mut part = json!({"text": text, "thought": true});
                    if let Some(sig) = signature {
                        part["thoughtSignature"] = json!(sig);
                    }
                    parts.push(part);
                }
                Block::Compaction { .. } => {}
                Block::ToolCall { name, args, .. } => {
                    parts.push(json!({"functionCall": {"name": name, "args": args}}))
                }
                Block::ToolResult { name, content, .. } => {
                    let parsed: Value = serde_json::from_str(content)
                        .unwrap_or_else(|_| json!({"content": content}));
                    parts.push(json!({
                        "functionResponse": {"name": name, "response": parsed}
                    }));
                }
            }
        }
        if !parts.is_empty() {
            contents.push(json!({"role": role, "parts": parts}));
        }
    }
    let mut body = json!({"contents": contents});
    if !system_parts.is_empty() {
        body["systemInstruction"] = json!({"parts": system_parts});
    }
    if !request.tools.is_empty() {
        let ordered = canonical_tool_specs(&request.tools);
        let declarations: Vec<Value> = ordered
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                })
            })
            .collect();
        body["tools"] = json!([{"functionDeclarations": declarations}]);
        if request.tool_choice == Some(ToolChoice::None) {
            body["toolConfig"] = json!({"functionCallingConfig": {"mode": "NONE"}});
        }
    }
    if let Some(max) = request.max_tokens {
        body["generationConfig"] = json!({"maxOutputTokens": max});
    }
    body
}

/// Google `/models` listing.
pub async fn list_models(provider: &Provider) -> Result<Vec<String>, ProviderError> {
    let base = provider.config.base_url.trim_end_matches('/');
    let url = if base.ends_with("/v1beta") || base.ends_with("/v1") {
        join_url(base, "models")
    } else {
        join_url(base, "v1beta/models")
    };
    let headers = provider.config.request_headers()?;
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
    let mut out = Vec::new();
    if let Some(models) = value.get("models").and_then(|v| v.as_array()) {
        for m in models {
            if let Some(name) = m.get("name").and_then(|v| v.as_str()) {
                out.push(name.trim_start_matches("models/").to_string());
            }
        }
    }
    Ok(out)
}

/// Silence unused HeaderMap import in some feature builds.
#[allow(dead_code)]
fn _headers(_: &HeaderMap) {}
