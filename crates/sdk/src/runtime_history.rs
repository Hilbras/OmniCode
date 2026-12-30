//! Conversation history reconstruction from session events.

use omnicode_providers::{Block, Message, Role};
use serde_json::json;

use crate::events::SdkEvent;

/// Build canonical conversation history from a session's events.
///
/// - `prompt_submitted` → user message
/// - `prompt_steered` → user message (legacy logs without `steer_delivered`)
/// - `steer_delivered` → the user row the loop actually appended at the next
///   step boundary (persisted order == live request order)
/// - `reminder_injected` → injected user message (merged by shape normalization)
/// - `assistant_message` (text/thinking/tool_calls) → assistant message
/// - `tool_result` → grouped tool-result message
/// - `instructions_updated` (non-initial) → chronological system-role message
/// - `session_undone` → drop everything since the previous real prompt
pub fn history_from_events(events: &[SdkEvent]) -> Vec<Message> {
    let has_delivered_steer = events.iter().any(|e| e.kind == "steer_delivered");
    // Reminders are turn-scoped: only those injected for the latest prompt
    // enter the rebuilt history (older reminders do not linger in later turns).
    let last_prompt_seq = events
        .iter()
        .filter(|event| event.kind == "prompt_submitted")
        .map(|event| event.seq)
        .max()
        .unwrap_or(0);
    // Swarm mode reminders are durable context memory across turns; a trailing
    // enter guidance popped on exit disappears from history (old contextOps).
    let popped_swarm_reminders = crate::session_swarm::popped_active_reminders(events);
    let mut history: Vec<Message> = Vec::new();
    let mut pending_tool_results: Vec<Block> = Vec::new();
    for event in events {
        match event.kind.as_str() {
            "prompt_submitted" => {
                flush_tool_results(&mut history, &mut pending_tool_results);
                if let Some(text) = event.payload.get("text").and_then(|v| v.as_str()) {
                    history.push(Message::user(text));
                }
            }
            "prompt_steered" if !has_delivered_steer => {
                flush_tool_results(&mut history, &mut pending_tool_results);
                if let Some(text) = event.payload.get("text").and_then(|v| v.as_str()) {
                    history.push(Message::user(text));
                }
            }
            "steer_delivered" => {
                flush_tool_results(&mut history, &mut pending_tool_results);
                if let Some(text) = event
                    .payload
                    .get("text")
                    .and_then(|v| v.as_str())
                    .filter(|text| !text.is_empty())
                {
                    history.push(Message::user(text));
                }
            }
            "reminder_injected" => {
                let swarm_reminder =
                    event.payload.get("source").and_then(|v| v.as_str()) == Some("swarm_mode");
                let keep = if swarm_reminder {
                    !popped_swarm_reminders.contains(&event.seq)
                } else {
                    event.seq >= last_prompt_seq
                };
                if keep {
                    flush_tool_results(&mut history, &mut pending_tool_results);
                    if let Some(text) = event
                        .payload
                        .get("text")
                        .and_then(|v| v.as_str())
                        .filter(|text| !text.is_empty())
                    {
                        history.push(Message::injected(text));
                    }
                }
            }
            "assistant_message" => {
                flush_tool_results(&mut history, &mut pending_tool_results);
                let mut blocks = Vec::new();
                if let Some(thinking) = event
                    .payload
                    .get("thinking")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    let signature = event
                        .payload
                        .get("thinking_signature")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    blocks.push(Block::Thinking {
                        text: thinking.to_string(),
                        signature,
                    });
                }
                if let Some(items) = event
                    .payload
                    .get("compaction_items")
                    .and_then(|v| v.as_array())
                {
                    for item in items {
                        let id = item.get("id").and_then(|v| v.as_str()).unwrap_or("");
                        let encrypted = item
                            .get("encrypted_content")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        if !encrypted.is_empty() {
                            blocks.push(Block::Compaction {
                                id: id.to_string(),
                                encrypted_content: encrypted.to_string(),
                            });
                        }
                    }
                }
                if let Some(text) = event
                    .payload
                    .get("text")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    blocks.push(Block::Text {
                        text: text.to_string(),
                    });
                }
                if let Some(calls) = event.payload.get("tool_calls").and_then(|v| v.as_array()) {
                    for call in calls {
                        blocks.push(Block::ToolCall {
                            id: call
                                .get("id")
                                .and_then(|v| v.as_str())
                                .unwrap_or("call")
                                .to_string(),
                            name: call
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            args: call.get("args").cloned().unwrap_or(json!({})),
                        });
                    }
                }
                if !blocks.is_empty() {
                    history.push(Message {
                        role: Role::Assistant,
                        blocks,
                        origin: omnicode_providers::MessageOrigin::User,
                    });
                }
            }
            "tool_result" => {
                let call_id = event
                    .payload
                    .get("call_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let name = event
                    .payload
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let output = event
                    .payload
                    .get("output")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let is_error = event
                    .payload
                    .get("is_error")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                pending_tool_results.push(Block::ToolResult {
                    call_id,
                    name,
                    content: output,
                    is_error,
                });
            }
            "instructions_updated" => {
                if let Some(text) = crate::instruction_delta::update_notice(event) {
                    flush_tool_results(&mut history, &mut pending_tool_results);
                    history.push(crate::instruction_delta::notice_message(text));
                }
            }
            "session_undone" => {
                // Remove the last real turn (user message onward).
                if let Some(pos) = history
                    .iter()
                    .rposition(|m| m.role == Role::User && !m.blocks.is_empty())
                {
                    history.truncate(pos);
                }
                pending_tool_results.clear();
            }
            "compaction_applied" => {
                pending_tool_results.clear();
                if event.payload.get("compacted_count").is_some() {
                    // Handoff shape (old `buildContextCompactionShape`): keep
                    // bounded real user messages, append the summary message,
                    // the recent-context slice and the continuation note.
                    let input = compaction_shape_input(&event.payload);
                    let partial = event
                        .payload
                        .get("partial")
                        .and_then(|value| value.as_bool())
                        == Some(true);
                    let head = if partial {
                        let count = event
                            .payload
                            .get("compacted_count")
                            .and_then(|value| value.as_u64())
                            .unwrap_or(history.len() as u64)
                            as usize;
                        &history[..count.min(history.len())]
                    } else {
                        &history[..]
                    };
                    let mut messages =
                        crate::compaction_handoff::build_context_compaction_shape(head, &input)
                            .messages;
                    if let Some(tail) = event
                        .payload
                        .get("verbatim_tail")
                        .cloned()
                        .and_then(|value| serde_json::from_value::<Vec<Message>>(value).ok())
                    {
                        messages = crate::compaction_modes::rejoin_compressed_head_and_tail(
                            messages, tail,
                        );
                    }
                    history = messages;
                } else {
                    // Legacy payload (pre-handoff): summary-only history.
                    history.clear();
                    if let Some(summary) = event.payload.get("summary").and_then(|v| v.as_str()) {
                        let text = match event.payload.get("prefix").and_then(|v| v.as_str()) {
                            Some(prefix) if !prefix.trim().is_empty() => {
                                format!("{prefix}\n\n{summary}")
                            }
                            _ => format!("Summary of earlier conversation:\n{summary}"),
                        };
                        history.push(Message::user(text));
                    }
                }
            }
            _ => {}
        }
    }
    flush_tool_results(&mut history, &mut pending_tool_results);
    if events
        .iter()
        .any(|event| event.kind == "compaction_applied")
    {
        // The compaction handoff shape intentionally preserves verbatim user
        // rows (summary/continuation included); request assembly normalizes
        // the final shape before each model call (spec 0043).
        history
    } else {
        omnicode_agent::normalize_message_shape(&history)
    }
}

fn flush_tool_results(history: &mut Vec<Message>, pending: &mut Vec<Block>) {
    if pending.is_empty() {
        return;
    }
    history.push(Message {
        role: Role::Tool,
        blocks: std::mem::take(pending),
        origin: omnicode_providers::MessageOrigin::User,
    });
}

/// Parse a durable `compaction_applied` payload into the handoff shape input.
fn compaction_shape_input(
    payload: &serde_json::Value,
) -> crate::compaction_handoff::ContextCompactionShapeInput {
    use crate::compaction_handoff::ContextCompactionShapeInput;
    let text = |key: &str| {
        payload
            .get(key)
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    let num = |key: &str| payload.get(key).and_then(|v| v.as_u64());
    ContextCompactionShapeInput {
        summary: text("summary").unwrap_or_default(),
        context_summary: text("context_summary"),
        recent_context: text("recent_context"),
        compacted_count: num("compacted_count").unwrap_or(0) as usize,
        tokens_before: num("tokens_before").unwrap_or(0),
        tokens_after: num("tokens_after"),
        summary_output_tokens: num("summary_output_tokens"),
        request_overhead_tokens: num("request_overhead_tokens"),
        kept_user_message_count: num("kept_user_message_count").map(|v| v as usize),
        kept_head_user_message_count: num("kept_head_user_message_count").map(|v| v as usize),
        dropped_count: num("dropped_count").map(|v| v as usize),
    }
}
