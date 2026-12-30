//! Anthropic Messages request body builder (canonical messages + cache plan).

use serde_json::{Value, json};

use crate::adapter::wire_effort;
use crate::cache_plan::{self, CachePlan, CacheTtl};
use crate::types::{Block, ModelRequest, Role, ToolChoice, canonical_tool_specs};

const DEFAULT_MAX_TOKENS: u32 = 8192;

/// Anthropic request-body options derived from resolved model metadata.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AnthropicBodyOptions {
    /// Model accepts `thinking: { type: "adaptive" }`.
    pub adaptive_thinking: bool,
}

/// Whether the model id looks like a Claude model (unsigned thinking blocks
/// are rejected by Anthropic, preserved on compatible non-Claude backends).
pub fn is_claude_model(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    lower
        .rsplit('/')
        .next()
        .unwrap_or(&lower)
        .contains("claude")
}

fn thinking_budget(effort: &str) -> Option<u64> {
    match effort.trim().to_ascii_lowercase().as_str() {
        "low" | "minimal" => Some(1024),
        "medium" => Some(4096),
        "high" => Some(8192),
        "xhigh" | "max" => Some(16384),
        _ => None,
    }
}

/// Build an Anthropic Messages request body from canonical messages,
/// undecorated (no prompt-cache markers).
pub fn messages_body(request: &ModelRequest) -> Value {
    messages_body_with_plan(request, &CachePlan::disabled(CacheTtl::FiveMinutes))
}

/// Build an Anthropic Messages request body and apply an Anthropic-style
/// prompt-cache plan (`cache_control` breakpoints + shared TTL).
pub fn messages_body_with_plan(request: &ModelRequest, plan: &CachePlan) -> Value {
    messages_body_with_options(request, plan, AnthropicBodyOptions::default())
}

/// Build an Anthropic request body with cache plan and model metadata options
/// (adaptive thinking, thinking budget from effort).
pub fn messages_body_with_options(
    request: &ModelRequest,
    plan: &CachePlan,
    options: AnthropicBodyOptions,
) -> Value {
    let preserve_unsigned = !is_claude_model(&request.model);
    let mut messages: Vec<Value> = Vec::new();
    // Canonical request message index -> rendered Anthropic message index.
    let mut render_map: Vec<Option<usize>> = vec![None; request.messages.len()];
    let mut pending_tool_results: Vec<Value> = Vec::new();
    let mut pending_sources: Vec<usize> = Vec::new();
    for (ci, message) in request.messages.iter().enumerate() {
        match message.role {
            Role::User | Role::Tool | Role::System => {
                let mut content: Vec<Value> = Vec::new();
                for block in &message.blocks {
                    match block {
                        Block::Text { text } => {
                            content.push(json!({"type": "text", "text": text}));
                        }
                        Block::ToolResult {
                            call_id,
                            content: result,
                            is_error,
                            ..
                        } => {
                            pending_tool_results.push(json!({
                                "type": "tool_result",
                                "tool_use_id": call_id,
                                "content": result,
                                "is_error": is_error,
                            }));
                            pending_sources.push(ci);
                        }
                        _ => {}
                    }
                }
                if !pending_tool_results.is_empty() {
                    let mut all = std::mem::take(&mut pending_tool_results);
                    all.extend(content);
                    content = all;
                }
                if !content.is_empty() {
                    let idx = messages.len();
                    messages.push(json!({"role": "user", "content": content}));
                    render_map[ci] = Some(idx);
                    for src in pending_sources.drain(..) {
                        render_map[src] = Some(idx);
                    }
                }
            }
            Role::Assistant => {
                let mut content: Vec<Value> = Vec::new();
                for block in &message.blocks {
                    match block {
                        Block::Text { text } => {
                            content.push(json!({"type": "text", "text": text}));
                        }
                        Block::Thinking { text, signature } => {
                            let mut block = json!({"type": "thinking", "thinking": text});
                            if let Some(signature) = signature {
                                block["signature"] = json!(signature);
                                content.push(block);
                            } else if preserve_unsigned {
                                content.push(block);
                            }
                        }
                        Block::Compaction { .. } => {}
                        Block::ToolCall { id, name, args } => {
                            content.push(json!({
                                "type": "tool_use",
                                "id": id,
                                "name": name,
                                "input": args,
                            }));
                        }
                        _ => {}
                    }
                }
                if !content.is_empty() {
                    let idx = messages.len();
                    messages.push(json!({"role": "assistant", "content": content}));
                    render_map[ci] = Some(idx);
                }
            }
        }
    }
    if !pending_tool_results.is_empty() {
        // Orphan tool results (no following user text): emit their own user message.
        let idx = messages.len();
        messages.push(json!({"role": "user", "content": pending_tool_results}));
        for src in pending_sources.drain(..) {
            render_map[src] = Some(idx);
        }
    }
    if plan.enabled {
        let mut breakpoints: Vec<usize> = plan
            .message_breakpoints
            .iter()
            .filter_map(|&ci| render_map.get(ci).copied().flatten())
            .collect();
        breakpoints.sort_unstable();
        breakpoints.dedup();
        for idx in breakpoints {
            if let Some(message) = messages.get_mut(idx) {
                mark_last_block(message, plan);
            }
        }
    }
    let mut max_tokens = request.max_tokens.unwrap_or(DEFAULT_MAX_TOKENS);
    let mut body = json!({
        "model": request.model,
        "max_tokens": max_tokens,
        "messages": messages,
        "stream": true,
    });
    if let Some(effort) = wire_effort(request.effort.as_deref()) {
        if options.adaptive_thinking {
            body["thinking"] = json!({"type": "adaptive", "display": "summarized"});
        } else if let Some(budget) = thinking_budget(effort) {
            if u64::from(max_tokens) <= budget {
                max_tokens = (budget + 1024).min(u64::from(u32::MAX)) as u32;
                body["max_tokens"] = json!(max_tokens);
            }
            body["thinking"] = json!({"type": "enabled", "budget_tokens": budget});
        }
    }
    if let Some(system) = &request.system {
        match (plan.enabled, plan.system.as_ref()) {
            (true, Some(system_plan)) => {
                let mut blocks: Vec<Value> = Vec::new();
                if system_plan.static_prefix
                    && let Some((prefix, tail)) = cache_plan::split_system_prefix(system)
                {
                    let mut head = json!({"type": "text", "text": prefix});
                    mark_cache(&mut head, plan.ttl);
                    blocks.push(head);
                    let mut rest = json!({"type": "text", "text": tail});
                    if system_plan.end {
                        mark_cache(&mut rest, plan.ttl);
                    }
                    blocks.push(rest);
                } else {
                    let mut whole = json!({"type": "text", "text": system});
                    if system_plan.end {
                        mark_cache(&mut whole, plan.ttl);
                    }
                    blocks.push(whole);
                }
                body["system"] = Value::Array(blocks);
            }
            _ => body["system"] = json!(system),
        }
    }
    if !request.tools.is_empty() {
        let ordered = canonical_tool_specs(&request.tools);
        let tools: Vec<Value> = ordered
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": t.parameters,
                })
            })
            .collect();
        body["tools"] = Value::Array(tools);
        if request.tool_choice == Some(ToolChoice::None) {
            body["tool_choice"] = json!({"type": "none"});
        }
    }
    body
}

fn mark_cache(block: &mut Value, ttl: CacheTtl) {
    if let Some(object) = block.as_object_mut() {
        object.insert(
            "cache_control".into(),
            json!({"type": "ephemeral", "ttl": ttl.as_str()}),
        );
    }
}

fn mark_last_block(message: &mut Value, plan: &CachePlan) {
    let Some(content) = message.get_mut("content").and_then(|v| v.as_array_mut()) else {
        return;
    };
    let position = content.iter().rposition(|block| {
        match block.get("type").and_then(|v| v.as_str()).unwrap_or("") {
            "text" | "tool_use" => true,
            "tool_result" => plan.mark_tool_results,
            _ => false,
        }
    });
    if let Some(position) = position
        && let Some(block) = content.get_mut(position)
    {
        mark_cache(block, plan.ttl);
    }
}
