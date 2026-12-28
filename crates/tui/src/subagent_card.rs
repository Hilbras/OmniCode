//! Subagent card projection (durable events + live child events → transcript
//! and replay). Rendering lives in `subagent_render`.

use omnicode_sdk::events::SdkEvent;
use serde_json::Value;

use crate::app::TranscriptKind;
use crate::transcript::{SubagentCard, TranscriptItem};

fn event_time_ms(event: &SdkEvent) -> u64 {
    if event.ts > 0 {
        event.ts as u64
    } else {
        crate::now_ms()
    }
}

/// Project one durable agent lifecycle event into the live transcript.
pub(crate) fn project_transcript(items: &mut Vec<TranscriptItem>, event: &SdkEvent) {
    let now = event_time_ms(event);
    match event.kind.as_str() {
        "agent_spawned" => {
            let Some(card) = SubagentCard::from_spawn_payload(&event.payload) else {
                return;
            };
            if let Some(TranscriptKind::Subagent(existing)) = items
                .iter_mut()
                .map(|item| &mut item.kind)
                .find(|kind| matches!(kind, TranscriptKind::Subagent(c) if c.agent_id == card.agent_id))
            {
                existing.apply_spawn_at(&event.payload, now);
            } else {
                let mut card = card;
                card.started_at_ms = Some(now);
                items.push(TranscriptItem {
                    kind: TranscriptKind::Subagent(card),
                    text: String::new(),
                });
            }
        }
        "agent_completed" => {
            let Some(agent_id) = event.payload.get("agent_id").and_then(Value::as_str) else {
                return;
            };
            if let Some(TranscriptKind::Subagent(existing)) = items
                .iter_mut()
                .map(|item| &mut item.kind)
                .find(|kind| matches!(kind, TranscriptKind::Subagent(c) if c.agent_id == agent_id))
            {
                existing.apply_completed_at(&event.payload, now);
            } else if let Some(mut card) = SubagentCard::from_completion_payload(&event.payload) {
                card.started_at_ms = Some(now);
                card.ended_at_ms = Some(now);
                items.push(TranscriptItem {
                    kind: TranscriptKind::Subagent(card),
                    text: String::new(),
                });
            }
        }
        "agent_failed" => {
            let Some(agent_id) = event.payload.get("agent_id").and_then(Value::as_str) else {
                return;
            };
            if let Some(TranscriptKind::Subagent(existing)) = items
                .iter_mut()
                .map(|item| &mut item.kind)
                .find(|kind| matches!(kind, TranscriptKind::Subagent(c) if c.agent_id == agent_id))
            {
                existing.apply_failed_at(&event.payload, now);
            } else if let Some(mut card) = SubagentCard::from_failure_payload(&event.payload) {
                card.started_at_ms = Some(now);
                card.ended_at_ms = Some(now);
                items.push(TranscriptItem {
                    kind: TranscriptKind::Subagent(card),
                    text: String::new(),
                });
            }
        }
        _ => {}
    }
}

/// Project one durable agent lifecycle event during session replay.
pub(crate) fn project_replay(out: &mut Vec<(TranscriptKind, String)>, event: &SdkEvent) {
    project_transcript_replay(out, event, event_time_ms(event));
}

fn project_transcript_replay(out: &mut Vec<(TranscriptKind, String)>, event: &SdkEvent, now: u64) {
    match event.kind.as_str() {
        "agent_spawned" => {
            let Some(card) = SubagentCard::from_spawn_payload(&event.payload) else {
                return;
            };
            if let Some((TranscriptKind::Subagent(existing), _)) = out.iter_mut().find(
                |(kind, _)| matches!(kind, TranscriptKind::Subagent(c) if c.agent_id == card.agent_id),
            ) {
                existing.apply_spawn_at(&event.payload, now);
            } else {
                let mut card = card;
                card.started_at_ms = Some(now);
                out.push((TranscriptKind::Subagent(card), String::new()));
            }
        }
        "agent_completed" => {
            let Some(agent_id) = event.payload.get("agent_id").and_then(Value::as_str) else {
                return;
            };
            if let Some((TranscriptKind::Subagent(existing), _)) = out.iter_mut().find(
                |(kind, _)| matches!(kind, TranscriptKind::Subagent(c) if c.agent_id == agent_id),
            ) {
                existing.apply_completed_at(&event.payload, now);
            } else if let Some(mut card) = SubagentCard::from_completion_payload(&event.payload) {
                card.started_at_ms = Some(now);
                card.ended_at_ms = Some(now);
                out.push((TranscriptKind::Subagent(card), String::new()));
            }
        }
        "agent_failed" => {
            let Some(agent_id) = event.payload.get("agent_id").and_then(Value::as_str) else {
                return;
            };
            if let Some((TranscriptKind::Subagent(existing), _)) = out.iter_mut().find(
                |(kind, _)| matches!(kind, TranscriptKind::Subagent(c) if c.agent_id == agent_id),
            ) {
                existing.apply_failed_at(&event.payload, now);
            } else if let Some(mut card) = SubagentCard::from_failure_payload(&event.payload) {
                card.started_at_ms = Some(now);
                card.ended_at_ms = Some(now);
                out.push((TranscriptKind::Subagent(card), String::new()));
            }
        }
        _ => {}
    }
}

/// Route one ephemeral child event (`assistant_delta` / `tool_call` /
/// `tool_result`) into the matching single Agent card. Returns true when a
/// card owns the agent id.
pub(crate) fn project_child_event_live(
    items: &mut [TranscriptItem],
    payload: &Value,
    _now_ms: u64,
) -> bool {
    let Some(agent_id) = payload.get("agent_id").and_then(Value::as_str) else {
        return false;
    };
    let kind = payload.get("kind").and_then(Value::as_str).unwrap_or("");
    let inner = payload.get("payload").unwrap_or(&Value::Null);
    let Some(TranscriptKind::Subagent(card)) = items
        .iter_mut()
        .map(|item| &mut item.kind)
        .find(|kind| matches!(kind, TranscriptKind::Subagent(c) if c.agent_id == agent_id))
    else {
        return false;
    };
    match kind {
        "assistant_delta" => {
            let text = inner.get("text").and_then(Value::as_str);
            let thinking = inner.get("thinking").and_then(Value::as_str);
            card.append_delta(text, thinking);
            true
        }
        "tool_call" => {
            if let Some(calls) = inner.get("calls").and_then(Value::as_array) {
                for (pos, call) in calls.iter().enumerate() {
                    let call_id = call
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("{agent_id}:call-{pos}"));
                    let name = call.get("name").and_then(Value::as_str).unwrap_or("tool");
                    let args = call.get("args").cloned().unwrap_or(Value::Null);
                    card.record_tool_call(&call_id, name, &args);
                }
            }
            true
        }
        "tool_result" => {
            let call_id = inner.get("call_id").and_then(Value::as_str).unwrap_or("");
            let name = inner.get("name").and_then(Value::as_str).unwrap_or("");
            let output = inner.get("output").and_then(Value::as_str).unwrap_or("");
            let is_error = inner
                .get("is_error")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            card.finish_tool_call(call_id, name, output, is_error);
            true
        }
        _ => false,
    }
}
