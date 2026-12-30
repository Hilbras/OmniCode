//! OpenAI Responses API adapter (`/responses` SSE).

use serde_json::{Value, json};

use crate::adapter::{Provider, assemble_args, join_url, parse_sse_json, parse_usage, wire_effort};
use crate::error::ProviderError;
use crate::types::{
    Block, ModelRequest, Role, StopReason, StreamEvent, ToolChoice, Usage, canonical_tool_specs,
};

fn responses_url(base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    if base.ends_with("/responses") {
        base.to_string()
    } else {
        join_url(base, "responses")
    }
}

/// Build an OpenAI Responses API request body.
pub fn responses_body(request: &ModelRequest) -> Value {
    let mut input = Vec::new();
    for message in &request.messages {
        for block in &message.blocks {
            match block {
                Block::Text { text } => input.push(json!({
                    "role": match message.role {
                        Role::User => "user",
                        Role::Assistant => "assistant",
                        Role::Tool => "user",
                        Role::System => "system",
                    },
                    "content": text,
                })),
                Block::ToolCall { id, name, args } => input.push(json!({
                    "type": "function_call",
                    "call_id": id,
                    "name": name,
                    "arguments": args.to_string(),
                })),
                Block::ToolResult {
                    call_id, content, ..
                } => input.push(json!({
                    "type": "function_call_output",
                    "call_id": call_id,
                    "output": content,
                })),
                Block::Thinking { text, signature } => {
                    let mut item = json!({
                        "type": "reasoning",
                        "summary": [{"type": "summary_text", "text": text}],
                    });
                    if let Some(signature) = signature {
                        item["encrypted_content"] = json!(signature);
                    }
                    input.push(item);
                }
                Block::Compaction {
                    id,
                    encrypted_content,
                } => input.push(json!({
                    "type": "compaction",
                    "id": id,
                    "encrypted_content": encrypted_content,
                })),
            }
        }
    }
    let mut body = json!({
        "model": request.model,
        "input": input,
        "stream": true,
    });
    if let Some(system) = &request.system {
        body["instructions"] = json!(system);
    }
    if let Some(effort) = wire_effort(request.effort.as_deref()) {
        body["reasoning"] = json!({"effort": effort, "summary": "auto"});
        body["include"] = json!(["reasoning.encrypted_content"]);
    }
    if !request.tools.is_empty() {
        let ordered = canonical_tool_specs(&request.tools);
        let tools: Vec<Value> = ordered
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                })
            })
            .collect();
        body["tools"] = Value::Array(tools);
        if request.tool_choice == Some(ToolChoice::None) {
            body["tool_choice"] = json!("none");
        }
    }
    body
}

pub(crate) async fn stream_responses<F>(
    provider: &Provider,
    request: &ModelRequest,
    on_event: &mut F,
) -> Result<Usage, ProviderError>
where
    F: FnMut(StreamEvent),
{
    let url = responses_url(&provider.config.base_url);
    let mut headers = provider.config.request_headers()?;
    headers.insert(
        "content-type",
        omnicode_egress::HeaderValue::from_static("application/json"),
    );
    let body = responses_body(request);
    let mut stream = provider.client.post_sse(&url, &headers, &body).await?;
    let mut usage = Usage::default();
    let mut stop = StopReason::EndTurn;
    let mut saw_tool = false;
    let mut call_args: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    let mut call_names: std::collections::BTreeMap<String, String> = Default::default();
    let mut saw_terminal = false;
    let mut saw_output = false;
    let mut saw_thinking = false;

    while let Some(event) = stream.next_event().await? {
        let data = event.data.trim();
        if data == "[DONE]" {
            saw_terminal = true;
            break;
        }
        if data.is_empty() {
            continue;
        }
        let value = parse_sse_json(data)?;
        let kind = value.get("type").and_then(|v| v.as_str()).unwrap_or("");
        match kind {
            "response.output_text.delta" => {
                if let Some(delta) = value.get("delta").and_then(|v| v.as_str())
                    && !delta.is_empty()
                {
                    saw_output = true;
                    on_event(StreamEvent::TextDelta {
                        text: delta.to_string(),
                    });
                }
            }
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                if let Some(delta) = value.get("delta").and_then(|v| v.as_str())
                    && !delta.is_empty()
                {
                    saw_output = true;
                    saw_thinking = true;
                    on_event(StreamEvent::ThinkingDelta {
                        text: delta.to_string(),
                    });
                }
            }
            "response.output_item.added" => {
                if let Some(item) = value.get("item")
                    && item.get("type").and_then(|v| v.as_str()) == Some("function_call")
                {
                    let call_id = item
                        .get("call_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("call_0")
                        .to_string();
                    let name = item
                        .get("name")
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    if let Some(name) = &name {
                        call_names.insert(call_id.clone(), name.clone());
                    }
                    on_event(StreamEvent::ToolCallDelta {
                        id: call_id.clone(),
                        name,
                        arguments_part: String::new(),
                    });
                    call_args.entry(call_id).or_default();
                }
            }
            "response.function_call_arguments.delta" => {
                let call_id = value
                    .get("call_id")
                    .or_else(|| value.get("item_id"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("call_0")
                    .to_string();
                if let Some(delta) = value.get("delta").and_then(|v| v.as_str()) {
                    call_args
                        .entry(call_id.clone())
                        .or_default()
                        .push(delta.to_string());
                    on_event(StreamEvent::ToolCallDelta {
                        name: call_names.get(&call_id).cloned(),
                        id: call_id,
                        arguments_part: delta.to_string(),
                    });
                }
            }
            "response.output_item.done" => {
                if let Some(item) = value.get("item")
                    && item.get("type").and_then(|v| v.as_str()) == Some("reasoning")
                {
                    if !saw_thinking
                        && let Some(summary) = item.get("summary").and_then(|v| v.as_array())
                    {
                        for part in summary {
                            if let Some(text) = part.get("text").and_then(|v| v.as_str())
                                && !text.is_empty()
                            {
                                saw_output = true;
                                saw_thinking = true;
                                on_event(StreamEvent::ThinkingDelta {
                                    text: text.to_string(),
                                });
                            }
                        }
                    }
                    if let Some(encrypted) = item
                        .get("encrypted_content")
                        .and_then(|v| v.as_str())
                        .filter(|value| !value.is_empty())
                    {
                        on_event(StreamEvent::ThinkingSignature {
                            signature: encrypted.to_string(),
                        });
                    }
                }
                if let Some(item) = value.get("item")
                    && item.get("type").and_then(|v| v.as_str()) == Some("compaction")
                {
                    let id = item
                        .get("id")
                        .or_else(|| item.get("call_id"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("compaction")
                        .to_string();
                    if let Some(encrypted) = item
                        .get("encrypted_content")
                        .and_then(|v| v.as_str())
                        .filter(|value| !value.is_empty())
                    {
                        saw_output = true;
                        on_event(StreamEvent::CompactionItem {
                            id,
                            encrypted_content: encrypted.to_string(),
                        });
                    }
                }
                if let Some(item) = value.get("item")
                    && item.get("type").and_then(|v| v.as_str()) == Some("function_call")
                {
                    let call_id = item
                        .get("call_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("call_0")
                        .to_string();
                    let name = item
                        .get("name")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .or_else(|| call_names.get(&call_id).cloned())
                        .unwrap_or_default();
                    let args = item
                        .get("arguments")
                        .and_then(|v| v.as_str())
                        .map(|s| serde_json::from_str(s).unwrap_or(json!({})))
                        .unwrap_or_else(|| {
                            assemble_args(
                                call_args.get(&call_id).map(|v| v.as_slice()).unwrap_or(&[]),
                            )
                        });
                    saw_tool = true;
                    saw_output = true;
                    on_event(StreamEvent::ToolCall {
                        id: call_id,
                        name,
                        args,
                    });
                }
            }
            "response.completed" => {
                saw_terminal = true;
                if let Some(resp) = value.get("response") {
                    if let Some(u) = resp.get("usage") {
                        usage = parse_usage(u);
                    }
                    if let Some(status) = resp.get("status").and_then(|v| v.as_str())
                        && status == "incomplete"
                    {
                        stop = StopReason::MaxTokens;
                        if let Some(reason) = resp
                            .get("incomplete_details")
                            .and_then(|d| d.get("reason"))
                            .and_then(|v| v.as_str())
                            && (reason.contains("content_filter") || reason.contains("content"))
                        {
                            stop = StopReason::ContentFilter;
                        }
                    }
                }
            }
            "response.failed" => {
                let msg = value
                    .get("response")
                    .and_then(|r| r.get("error"))
                    .cloned()
                    .unwrap_or(value);
                return Err(ProviderError::Http {
                    status: 200,
                    body: msg.to_string(),
                });
            }
            _ => {}
        }
    }
    if !saw_terminal && (saw_output || saw_tool || usage.total() > 0) {
        return Err(ProviderError::IncompleteStream);
    }
    if saw_tool {
        stop = StopReason::ToolUse;
    }
    on_event(StreamEvent::Usage(usage));
    on_event(StreamEvent::Done { stop });
    Ok(usage)
}
