//! OpenAI Chat Completions + Responses adapters (SSE streaming).

use omnicode_egress::HeaderMap;
use serde_json::{Value, json};

use crate::adapter::{
    Provider, assemble_args, join_url, map_stop, parse_sse_json, parse_usage, wire_effort,
};
use crate::error::ProviderError;
use crate::openai_responses::stream_responses;
use crate::types::{
    Block, ModelRequest, Role, StopReason, StreamEvent, ToolChoice, Usage, canonical_tool_specs,
};

/// Stream one request through OpenAI Chat Completions (or Responses).
pub async fn stream<F>(
    provider: &Provider,
    request: &ModelRequest,
    on_event: &mut F,
) -> Result<Usage, ProviderError>
where
    F: FnMut(StreamEvent),
{
    if provider.config.wire == crate::types::Wire::OpenAiResponses {
        return stream_responses(provider, request, on_event).await;
    }
    let url = chat_url(&provider.config.base_url);
    let mut headers = provider.config.request_headers()?;
    headers.insert(
        "content-type",
        omnicode_egress::HeaderValue::from_static("application/json"),
    );
    let key = provider.reasoning_key();
    let body = chat_body_with_reasoning(request, Some(&key));
    stream_chat_sse(provider, &url, &headers, &body, on_event).await
}

fn chat_url(base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        join_url(base, "chat/completions")
    }
}

/// Build an OpenAI Chat Completions request body from canonical messages.
pub fn chat_body(request: &ModelRequest) -> Value {
    chat_body_with_reasoning(request, None)
}

/// Build a Chat Completions body, serializing thinking under `outbound_key`
/// (defaults to `reasoning_content`).
pub fn chat_body_with_reasoning(request: &ModelRequest, outbound_key: Option<&str>) -> Value {
    let reasoning_key = outbound_key
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .unwrap_or(crate::reasoning::DEFAULT_REASONING_KEY);
    let mut messages = Vec::new();
    if let Some(system) = &request.system {
        messages.push(json!({"role": "system", "content": system}));
    }
    for message in &request.messages {
        match message.role {
            Role::User => {
                let mut parts: Vec<Value> = Vec::new();
                let mut texts: Vec<String> = Vec::new();
                for block in &message.blocks {
                    match block {
                        Block::Text { text } => texts.push(text.clone()),
                        Block::ToolResult {
                            call_id, content, ..
                        } => parts.push(json!({
                            "role": "tool",
                            "tool_call_id": call_id,
                            "content": content,
                        })),
                        _ => {}
                    }
                }
                // Tool results must come first as separate messages.
                messages.extend(parts);
                if !texts.is_empty() {
                    messages.push(json!({"role": "user", "content": texts.join("\n")}));
                }
            }
            Role::Assistant => {
                let text = message
                    .blocks
                    .iter()
                    .filter_map(|b| match b {
                        Block::Text { text } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("");
                let tool_calls: Vec<Value> = message
                    .blocks
                    .iter()
                    .filter_map(|b| match b {
                        Block::ToolCall { id, name, args } => Some(json!({
                            "id": id,
                            "type": "function",
                            "function": {
                                "name": name,
                                "arguments": args.to_string(),
                            }
                        })),
                        _ => None,
                    })
                    .collect();
                let thinking = message
                    .blocks
                    .iter()
                    .filter_map(|b| match b {
                        Block::Thinking { text, .. } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("");
                let mut msg = json!({"role": "assistant", "content": text});
                if !thinking.is_empty() {
                    msg[reasoning_key] = json!(thinking);
                }
                if !tool_calls.is_empty() {
                    msg["tool_calls"] = Value::Array(tool_calls);
                }
                messages.push(msg);
            }
            Role::Tool => {
                for block in &message.blocks {
                    if let Block::ToolResult {
                        call_id, content, ..
                    } = block
                    {
                        messages.push(json!({
                            "role": "tool",
                            "tool_call_id": call_id,
                            "content": content,
                        }));
                    }
                }
            }
            Role::System => {
                let text = message.text();
                if !text.is_empty() {
                    messages.push(json!({"role": "system", "content": text}));
                }
            }
        }
    }
    let mut body = json!({
        "model": request.model,
        "messages": messages,
        "stream": true,
        "stream_options": {"include_usage": true},
    });
    if let Some(max) = request.max_tokens {
        body["max_tokens"] = json!(max);
    }
    if let Some(effort) = wire_effort(request.effort.as_deref()) {
        body["reasoning_effort"] = json!(effort);
    } else if !request
        .effort
        .as_deref()
        .is_some_and(|effort| effort.trim().eq_ignore_ascii_case("off"))
        && crate::reasoning::history_has_thinking(&request.messages)
    {
        // Gateways require reasoning_effort when replayed history carries
        // reasoning content; keep the model (and its history) consistent.
        body["reasoning_effort"] = json!("medium");
    }
    if !request.tools.is_empty() {
        let ordered = canonical_tool_specs(&request.tools);
        let tools: Vec<Value> = ordered
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters,
                    }
                })
            })
            .collect();
        body["tools"] = Value::Array(tools);
        body["tool_choice"] = json!(match request.tool_choice {
            Some(ToolChoice::None) => "none",
            _ => "auto",
        });
    }
    body
}

async fn stream_chat_sse<F>(
    provider: &Provider,
    url: &str,
    headers: &HeaderMap,
    body: &Value,
    on_event: &mut F,
) -> Result<Usage, ProviderError>
where
    F: FnMut(StreamEvent),
{
    let mut stream = provider.client.post_sse(url, headers, body).await?;
    let mut usage = Usage::default();
    let mut stop = StopReason::EndTurn;
    let mut saw_tool = false;
    // Partial tool calls by stream index: id, name, argument fragments.
    let mut calls: std::collections::BTreeMap<u64, (String, String, Vec<String>)> =
        Default::default();
    let mut saw_done = false;
    let mut saw_terminal = false;
    let mut saw_output = false;
    let explicit_reasoning = provider.explicit_reasoning_key();

    while let Some(event) = stream.next_event().await? {
        let data = event.data.trim();
        if data == "[DONE]" {
            saw_done = true;
            break;
        }
        if data.is_empty() {
            continue;
        }
        let value = parse_sse_json(data)?;
        if let Some(error) = value.get("error") {
            return Err(ProviderError::Http {
                status: 200,
                body: error.to_string(),
            });
        }
        if let Some(u) = value.get("usage").filter(|v| v.is_object()) {
            usage = parse_usage(u);
        }
        if let Some(choice) = value.get("choices").and_then(|c| c.get(0)) {
            if let Some(reason) = choice.get("finish_reason").and_then(|v| v.as_str()) {
                stop = map_stop(reason);
                saw_terminal = true;
                if stop == StopReason::ToolUse || stop == StopReason::Other {
                    saw_tool = !calls.is_empty() || saw_tool;
                }
            }
            if let Some(delta) = choice.get("delta") {
                if let Some(text) = delta.get("content").and_then(|v| v.as_str())
                    && !text.is_empty()
                {
                    saw_output = true;
                    on_event(StreamEvent::TextDelta {
                        text: text.to_string(),
                    });
                }
                if let Some((key, thinking)) =
                    crate::reasoning::extract_reasoning(delta, explicit_reasoning.as_deref())
                {
                    provider.observe_reasoning_key(&key);
                    saw_output = true;
                    on_event(StreamEvent::ThinkingDelta { text: thinking });
                }
                if let Some(tool_calls) = delta.get("tool_calls").and_then(|v| v.as_array()) {
                    if !tool_calls.is_empty() {
                        saw_output = true;
                    }
                    for tc in tool_calls {
                        let idx = tc.get("index").and_then(|v| v.as_u64()).unwrap_or(0);
                        let entry = calls
                            .entry(idx)
                            .or_insert_with(|| (String::new(), String::new(), Vec::new()));
                        if let Some(id) = tc.get("id").and_then(|v| v.as_str())
                            && !id.is_empty()
                        {
                            entry.0 = id.to_string();
                        }
                        let mut explicit_name = false;
                        let mut args_part = String::new();
                        if let Some(function) = tc.get("function") {
                            if let Some(name) = function.get("name").and_then(|v| v.as_str())
                                && !name.is_empty()
                            {
                                explicit_name = true;
                                entry.1 = name.to_string();
                            }
                            if let Some(args) = function.get("arguments").and_then(|v| v.as_str()) {
                                args_part = args.to_string();
                                entry.2.push(args.to_string());
                            }
                        }
                        let delta_id = entry.0.clone();
                        let delta_name = (!entry.1.is_empty()).then(|| entry.1.clone());
                        if !delta_id.is_empty() || explicit_name || !args_part.is_empty() {
                            on_event(StreamEvent::ToolCallDelta {
                                id: delta_id,
                                name: delta_name,
                                arguments_part: args_part,
                            });
                        }
                    }
                }
            }
        }
    }
    let had_calls = !calls.is_empty();
    if !saw_terminal && !saw_done && (saw_output || had_calls || usage.total() > 0) {
        return Err(ProviderError::IncompleteStream);
    }

    for (idx, (id, name, fragments)) in calls {
        if name.is_empty() {
            continue;
        }
        let id = if id.is_empty() {
            format!("call_{idx}")
        } else {
            id
        };
        saw_tool = true;
        on_event(StreamEvent::ToolCall {
            id,
            name,
            args: assemble_args(&fragments),
        });
    }
    if saw_tool && stop == StopReason::EndTurn {
        stop = StopReason::ToolUse;
    }
    on_event(StreamEvent::Usage(usage));
    on_event(StreamEvent::Done { stop });
    Ok(usage)
}

/// Non-streaming `/models` listing for OpenAI-compatible endpoints.
pub async fn list_models(provider: &Provider) -> Result<Vec<String>, ProviderError> {
    let url = join_url(&provider.config.base_url, "models");
    let headers = provider.config.request_headers()?;
    let value = get_json(provider, &url, &headers).await?;
    let mut out = Vec::new();
    if let Some(data) = value.get("data").and_then(|v| v.as_array()) {
        for item in data {
            if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                out.push(id.to_string());
            }
        }
    } else if let Some(models) = value.get("models").and_then(|v| v.as_array()) {
        for item in models {
            if let Some(id) = item
                .get("id")
                .or_else(|| item.get("name"))
                .and_then(|v| v.as_str())
            {
                out.push(id.trim_start_matches("models/").to_string());
            }
        }
    }
    Ok(out)
}

async fn get_json(
    provider: &Provider,
    url: &str,
    headers: &HeaderMap,
) -> Result<Value, ProviderError> {
    let response = provider.client.get_json(url, headers).await?;
    if !response.ok() {
        return Err(ProviderError::Http {
            status: response.status,
            body: response.body.chars().take(800).collect(),
        });
    }
    response
        .json()
        .map_err(|e| ProviderError::Decode(e.to_string()))
}
