//! Turn event emission helpers (streaming deltas + turn-end note).

use serde_json::json;

use omnicode_providers::{ModelResponse, StreamEvent, Usage};

use crate::{AgentEvent, CancelToken, TurnHooks, TurnOutcome, TurnResult};

pub(super) fn emit_deltas<H: TurnHooks>(
    stream: &[StreamEvent],
    events: &mut Vec<AgentEvent>,
    hooks: &H,
) {
    let mut text = String::new();
    let mut thinking = String::new();
    for event in stream {
        match event {
            StreamEvent::TextDelta { text: chunk } => text.push_str(chunk),
            StreamEvent::ThinkingDelta { text: chunk } => thinking.push_str(chunk),
            _ => {}
        }
    }
    let live = !hooks.streams_deltas_live();
    if !thinking.is_empty() {
        let ev = AgentEvent {
            kind: "assistant_delta".into(),
            payload: json!({ "thinking": thinking }),
        };
        if live {
            hooks.on_event(&ev);
        }
        events.push(ev);
    }
    if !text.is_empty() {
        let ev = AgentEvent {
            kind: "assistant_delta".into(),
            payload: json!({ "text": text }),
        };
        if live {
            hooks.on_event(&ev);
        }
        events.push(ev);
    }
}

pub(super) fn finish<H: TurnHooks>(
    outcome: TurnOutcome,
    events: Vec<AgentEvent>,
    usage: Usage,
    steps: usize,
    emits: &mut Vec<AgentEvent>,
    hooks: &H,
) -> TurnResult {
    emits.extend(events.iter().cloned());
    let note = AgentEvent {
        kind: "note".into(),
        payload: json!({
            "turn_outcome": outcome.as_str(),
            "usage": usage,
            "steps": steps,
        }),
    };
    hooks.on_event(&note);
    emits.push(note);
    TurnResult {
        outcome,
        events,
        usage,
        steps,
    }
}

pub(super) fn push_assistant_message<H: TurnHooks>(
    events: &mut Vec<AgentEvent>,
    hooks: &H,
    response: &ModelResponse,
    step: usize,
    seq: usize,
    partial: bool,
) -> String {
    let id = format!("m-{step}-{seq}");
    let mut payload = json!({
        "id": id,
        "text": response.text,
        "thinking": response.thinking,
        "usage": response.usage,
        "stop": response.stop,
        "partial": partial,
        "tool_calls": response.tool_calls.iter().map(|c| json!({
            "id": c.id, "name": c.name, "args": c.args,
        })).collect::<Vec<_>>(),
    });
    if let Some(signature) = &response.thinking_signature {
        payload["thinking_signature"] = json!(signature);
    }
    if !response.compaction_items.is_empty() {
        payload["compaction_items"] = json!(response.compaction_items);
    }
    let event = AgentEvent {
        kind: "assistant_message".into(),
        payload,
    };
    hooks.on_event(&event);
    events.push(event);
    id
}

/// Unused import guard for `CancelToken` in rustdoc links.
#[allow(dead_code)]
fn _cancel_token_ref(_: &CancelToken) {}
