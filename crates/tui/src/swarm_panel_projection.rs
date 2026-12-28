//! Durable swarm event/tool-call projection into the transcript panel (live
//! TUI and session replay share the core state transitions).

use omnicode_sdk::events::SdkEvent;
use serde_json::Value;

use crate::app::{TranscriptItem, TranscriptKind};
use crate::swarm_panel::SwarmProgress;

fn find_panel_live<'a>(
    transcript: &'a mut [TranscriptItem],
    tool_call_id: &str,
) -> Option<&'a mut SwarmProgress> {
    transcript
        .iter_mut()
        .rev()
        .find_map(|item| match &mut item.kind {
            TranscriptKind::SwarmPanel(panel) if panel.tool_call_id == tool_call_id => {
                Some(panel.as_mut())
            }
            _ => None,
        })
}

fn find_panel_replay<'a>(
    items: &'a mut [(TranscriptKind, String)],
    tool_call_id: &str,
) -> Option<&'a mut SwarmProgress> {
    items.iter_mut().rev().find_map(|(kind, _)| match kind {
        TranscriptKind::SwarmPanel(panel) if panel.tool_call_id == tool_call_id => {
            Some(panel.as_mut())
        }
        _ => None,
    })
}

pub(crate) fn project_tool_call_live(transcript: &mut Vec<TranscriptItem>, id: &str, args: &Value) {
    if let Some(panel) = find_panel_live(transcript, id) {
        panel.update_args(args);
        panel.mark_input_complete();
        return;
    }
    let panel = SwarmProgress::from_tool_args(id, args);
    transcript.push(TranscriptItem {
        kind: TranscriptKind::SwarmPanel(Box::new(panel)),
        text: String::new(),
    });
}

/// Old `handleAgentSwarmToolCallDelta`: create the panel from streamed args
/// (only when the tool name is AgentSwarm) and update partial rows/prompt.
pub(crate) fn project_tool_call_delta_live(transcript: &mut Vec<TranscriptItem>, payload: &Value) {
    let Some(id) = payload.get("id").and_then(Value::as_str) else {
        return;
    };
    if id.is_empty() {
        return;
    }
    let name = payload.get("name").and_then(Value::as_str);
    if find_panel_live(transcript, id).is_none() {
        if name != Some("AgentSwarm") {
            return;
        }
        let panel = SwarmProgress::new(id, "");
        transcript.push(TranscriptItem {
            kind: TranscriptKind::SwarmPanel(Box::new(panel)),
            text: String::new(),
        });
    }
    let Some(panel) = find_panel_live(transcript, id) else {
        return;
    };
    let part = payload
        .get("arguments_part")
        .and_then(Value::as_str)
        .unwrap_or("");
    panel.apply_tool_call_delta(part);
}

pub(crate) fn project_swarm_event_live(
    transcript: &mut Vec<TranscriptItem>,
    event: &SdkEvent,
) -> bool {
    let tool_call_id = event
        .payload
        .get("tool_call_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    if event.kind == "swarm_started" && find_panel_live(transcript, tool_call_id).is_none() {
        let panel = SwarmProgress::from_tool_args(tool_call_id, &Value::Null);
        transcript.push(TranscriptItem {
            kind: TranscriptKind::SwarmPanel(Box::new(panel)),
            text: String::new(),
        });
    }
    let Some(panel) = find_panel_live(transcript, tool_call_id) else {
        return false;
    };
    match event.kind.as_str() {
        "swarm_started" => panel.apply_started(&event.payload),
        "swarm_item" => panel.apply_item(&event.payload),
        "swarm_completed" => panel.apply_completed(&event.payload),
        _ => return false,
    }
    true
}

pub(crate) fn project_tool_result_live(
    transcript: &mut [TranscriptItem],
    call_id: &str,
    output: &str,
    is_error: bool,
) -> bool {
    let Some(panel) = find_panel_live(transcript, call_id) else {
        return false;
    };
    panel.apply_tool_result(output, is_error);
    true
}

pub(crate) fn project_agent_event_live(
    transcript: &mut [TranscriptItem],
    event: &SdkEvent,
) -> bool {
    let owned_tool_call = event
        .payload
        .get("parent_tool_call_id")
        .and_then(Value::as_str)
        .map(str::to_string);
    if let Some(tool_call_id) = owned_tool_call {
        let Some(panel) = find_panel_live(transcript, &tool_call_id) else {
            return false;
        };
        return panel.apply_agent_event(event);
    }
    // Completed/failed events carry no tool call id: match by member agent_id.
    let Some(agent_id) = event.payload.get("agent_id").and_then(Value::as_str) else {
        return false;
    };
    for item in transcript.iter_mut().rev() {
        if let TranscriptKind::SwarmPanel(panel) = &mut item.kind
            && panel
                .members
                .iter()
                .any(|member| member.agent_id.as_deref() == Some(agent_id))
        {
            return panel.apply_agent_event(event);
        }
    }
    false
}

pub(crate) fn project_tool_call_replay(
    out: &mut Vec<(TranscriptKind, String)>,
    id: &str,
    args: &Value,
) {
    if find_panel_replay(out, id).is_some() {
        return;
    }
    let panel = SwarmProgress::from_tool_args(id, args);
    out.push((TranscriptKind::SwarmPanel(Box::new(panel)), String::new()));
}

pub(crate) fn project_swarm_event_replay(
    out: &mut Vec<(TranscriptKind, String)>,
    event: &SdkEvent,
) -> bool {
    let tool_call_id = event
        .payload
        .get("tool_call_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    if event.kind == "swarm_started" && find_panel_replay(out, tool_call_id).is_none() {
        let panel = SwarmProgress::from_tool_args(tool_call_id, &Value::Null);
        out.push((TranscriptKind::SwarmPanel(Box::new(panel)), String::new()));
    }
    let Some(panel) = find_panel_replay(out, tool_call_id) else {
        return false;
    };
    match event.kind.as_str() {
        "swarm_started" => panel.apply_started(&event.payload),
        "swarm_item" => panel.apply_item(&event.payload),
        "swarm_completed" => panel.apply_completed(&event.payload),
        _ => return false,
    }
    true
}

pub(crate) fn project_tool_result_replay(
    out: &mut [(TranscriptKind, String)],
    call_id: &str,
    output: &str,
    is_error: bool,
) -> bool {
    let Some(panel) = find_panel_replay(out, call_id) else {
        return false;
    };
    panel.apply_tool_result(output, is_error);
    true
}

pub(crate) fn project_agent_event_replay(
    out: &mut [(TranscriptKind, String)],
    event: &SdkEvent,
) -> bool {
    let owned_tool_call = event
        .payload
        .get("parent_tool_call_id")
        .and_then(Value::as_str)
        .map(str::to_string);
    if let Some(tool_call_id) = owned_tool_call {
        let Some(panel) = find_panel_replay(out, &tool_call_id) else {
            return false;
        };
        return panel.apply_agent_event(event);
    }
    let Some(agent_id) = event.payload.get("agent_id").and_then(Value::as_str) else {
        return false;
    };
    for (kind, _) in out.iter_mut().rev() {
        if let TranscriptKind::SwarmPanel(panel) = kind
            && panel
                .members
                .iter()
                .any(|member| member.agent_id.as_deref() == Some(agent_id))
        {
            return panel.apply_agent_event(event);
        }
    }
    false
}

/// Route an ephemeral child event into the owning swarm panel. Returns false
/// when no panel owns the agent id (caller routes it to a single Agent card).
pub(crate) fn project_child_event_live(
    transcript: &mut [TranscriptItem],
    payload: &Value,
    now_ms: u64,
) -> bool {
    let Some(agent_id) = payload.get("agent_id").and_then(Value::as_str) else {
        return false;
    };
    let kind = payload.get("kind").and_then(Value::as_str).unwrap_or("");
    let inner = payload.get("payload").unwrap_or(&Value::Null);
    for item in transcript.iter_mut().rev() {
        let TranscriptKind::SwarmPanel(panel) = &mut item.kind else {
            continue;
        };
        if !panel
            .members
            .iter()
            .any(|member| member.agent_id.as_deref() == Some(agent_id))
        {
            continue;
        }
        match kind {
            "assistant_delta" => {
                let delta = inner
                    .get("text")
                    .and_then(Value::as_str)
                    .or_else(|| inner.get("thinking").and_then(Value::as_str));
                if let Some(delta) = delta {
                    panel.append_agent_delta(agent_id, delta, now_ms);
                }
            }
            // Old swarm panel ignores turn.step.started and keeps the latest
            // model text; only tool.call.started advances the bar ticks.
            "tool_call" => {
                if let Some(calls) = inner.get("calls").and_then(Value::as_array) {
                    for (pos, call) in calls.iter().enumerate() {
                        let call_id = call
                            .get("id")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("{agent_id}:call-{pos}"));
                        panel.record_agent_tool_call(agent_id, &call_id, now_ms);
                    }
                }
            }
            _ => {}
        }
        return true;
    }
    false
}

/// Route an ephemeral child event to the owning swarm panel, falling back to
/// the matching single Agent card.
pub(crate) fn route_child_event_live(
    transcript: &mut [TranscriptItem],
    payload: &Value,
    now_ms: u64,
) {
    if !project_child_event_live(transcript, payload, now_ms) {
        crate::subagent_card::project_child_event_live(transcript, payload, now_ms);
    }
}

/// Mark active swarm panels cancelled when the user cancels/finishes a turn.
pub(crate) fn cancel_active_swarms_live(transcript: &mut [TranscriptItem]) {
    let now = crate::now_ms();
    for item in transcript.iter_mut().rev() {
        let TranscriptKind::SwarmPanel(panel) = &mut item.kind else {
            continue;
        };
        if !panel.is_active() {
            continue;
        }
        panel.mark_tool_call_ended();
        panel.mark_active_cancelled(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::TranscriptItem;
    use crate::swarm_panel_model::SwarmPhase;

    fn event(kind: &str, payload: Value) -> SdkEvent {
        SdkEvent {
            seq: 1,
            kind: kind.into(),
            ts: 0,
            session_id: "s".into(),
            agent_id: "main".into(),
            payload,
            hash: String::new(),
        }
    }

    #[test]
    fn projects_child_delta_and_cancels_active_members() {
        let mut transcript: Vec<TranscriptItem> = Vec::new();
        project_tool_call_live(
            &mut transcript,
            "call_swarm",
            &serde_json::json!({
                "description": "Review files",
                "prompt_template": "Review {{item}}",
                "items": ["src/a.ts", "src/b.ts"]
            }),
        );
        assert!(project_agent_event_live(
            &mut transcript,
            &event(
                "agent_spawned",
                serde_json::json!({
                    "agent_id": "agent-1",
                    "parent_tool_call_id": "call_swarm",
                    "swarm_index": 1
                }),
            )
        ));
        let delta = serde_json::json!({
            "agent_id": "agent-1", "kind": "assistant_delta",
            "payload": {"text": "Inspecting src/a.ts"}
        });
        project_child_event_live(&mut transcript, &delta, crate::now_ms());
        let TranscriptKind::SwarmPanel(panel) = &transcript[0].kind else {
            panic!("panel expected");
        };
        assert_eq!(panel.members[0].latest_text, "Inspecting src/a.ts");
        assert_eq!(panel.members[0].running_label(), "Inspecting src/a.ts");
        assert_eq!(panel.members[0].phase, SwarmPhase::Running);
        assert_eq!(panel.members[0].ticks, 1);

        let call = serde_json::json!({
            "agent_id": "agent-1", "kind": "tool_call",
            "payload": {"calls": [{"id": "c1", "name": "Read"}]}
        });
        project_child_event_live(&mut transcript, &call, crate::now_ms());
        let TranscriptKind::SwarmPanel(panel) = &transcript[0].kind else {
            panic!("panel expected");
        };
        assert_eq!(panel.members[0].ticks, 2);
        assert_eq!(panel.members[0].latest_text, "Inspecting src/a.ts");

        cancel_active_swarms_live(&mut transcript);
        let TranscriptKind::SwarmPanel(panel) = &transcript[0].kind else {
            panic!("panel expected");
        };
        assert!(panel.force_aborted);
        assert!(!panel.tool_active);
        assert_eq!(panel.members[0].phase, SwarmPhase::Cancelled);
        assert_eq!(
            panel.members[0].cancelled_label.as_deref(),
            Some("Inspecting src/a.ts")
        );
    }
}
