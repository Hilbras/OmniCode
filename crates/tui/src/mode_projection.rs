//! Event projections for secondary TUI mode surfaces: `NotifyUser` updates,
//! loop-guard confirmations and `ExitPlanMode` plan boxes.

use omnicode_sdk::events::SdkEvent;

use crate::agent_turn_live::truncate_preview;
use crate::app::{App, TranscriptKind};
use crate::loop_confirm::{LoopConfirm, LoopKind};

pub(crate) fn project_notify_user(app: &mut App, event: &SdkEvent) {
    let Some(message) = event
        .payload
        .get("message")
        .and_then(|v| v.as_str())
        .filter(|m| !m.trim().is_empty())
    else {
        return;
    };
    let agent_id = event.agent_id.as_str();
    let label = app.transcript.iter().find_map(|item| match &item.kind {
        TranscriptKind::Subagent(card) if card.agent_id == agent_id => {
            Some(card.subagent_type.clone())
        }
        _ => None,
    });
    app.notify_panel.upsert(agent_id, label.as_deref(), message);
}

pub(crate) fn project_reminder_injected(app: &mut App, event: &SdkEvent) {
    let source = event
        .payload
        .get("source")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if app.turn_number == 0
        || app.pending_loop_confirm.is_some()
        || !matches!(source, "text_loop" | "repeat_breaker")
    {
        return;
    }
    let kind = if source == "repeat_breaker" {
        LoopKind::ResultStagnation
    } else {
        LoopKind::TextLoop
    };
    let detail = event
        .payload
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    app.pending_loop_confirm = Some(LoopConfirm::new(kind, detail, app.turn_number));
}

/// Route an ephemeral child `notify_user` event into the Updates panel.
/// Returns true when the event was a notify update (and was consumed).
pub(crate) fn project_child_notify(app: &mut App, payload: &serde_json::Value) -> bool {
    let kind = payload.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    if kind != "notify_user" {
        return false;
    }
    let Some(message) = payload
        .get("payload")
        .and_then(|p| p.get("message"))
        .and_then(|m| m.as_str())
        .filter(|m| !m.trim().is_empty())
    else {
        return true;
    };
    let agent_id = payload
        .get("agent_id")
        .and_then(|v| v.as_str())
        .unwrap_or("agent");
    let label = app.transcript.iter().find_map(|item| match &item.kind {
        TranscriptKind::Subagent(card) if card.agent_id == agent_id => {
            Some(card.subagent_type.clone())
        }
        _ => None,
    });
    app.notify_panel.upsert(agent_id, label.as_deref(), message);
    true
}

pub(crate) fn project_exit_plan_result(app: &mut App, output: &str, is_error: bool) {
    if !is_error {
        if let Some(plan) = crate::plan_box::parse_exit_plan_output(output) {
            app.add_transcript(TranscriptKind::PlanBox(Box::new(plan)), String::new());
        } else {
            let preview = truncate_preview(output, 400);
            app.add_transcript(TranscriptKind::Info, format!("ExitPlanMode: {preview}"));
        }
    } else {
        let preview = truncate_preview(output, 400);
        app.add_transcript(TranscriptKind::Error, format!("ExitPlanMode: {preview}"));
    }
}
