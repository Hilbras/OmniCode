//! `Agent` live-control actions: list, steer, stop and continue (spec 0019c).

use serde_json::{Value, json};

use crate::builtins::agent::{optional_str, outcome_result, validate_description};
use crate::contract::{ToolContext, ToolResult};
use crate::ports::{SubagentRequest, SubagentStopResult};

pub(super) async fn list_action(ctx: &ToolContext) -> ToolResult {
    let Some(port) = &ctx.subagent_port else {
        return ToolResult::err(
            "subagents are not available (no host subagent runner configured).",
        );
    };
    let infos = match port.list().await {
        Ok(infos) => infos,
        Err(e) => return ToolResult::err(e),
    };
    let content = if infos.is_empty() {
        "No subagents.".to_string()
    } else {
        infos
            .iter()
            .map(|info| {
                let transcript = info
                    .transcript_path
                    .as_deref()
                    .map(|p| format!(" | transcript: {p}"))
                    .unwrap_or_default();
                format!(
                    "{} [{}] {} (depth {}, {}) — {} | tools: {} | progress: {}{}",
                    info.agent_id,
                    info.status,
                    info.subagent_type,
                    info.depth,
                    info.role,
                    info.description,
                    info.tool_count,
                    info.progress,
                    transcript
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut out = ToolResult::ok(content);
    let count = infos.len();
    out.output = Some(serde_json::to_value(&infos).unwrap_or(Value::Null));
    out.metadata = Some(json!({"subagents": count}));
    out
}

pub(super) async fn steer_action(args: &Value, ctx: &ToolContext) -> ToolResult {
    let Some(port) = &ctx.subagent_port else {
        return ToolResult::err(
            "subagents are not available (no host subagent runner configured).",
        );
    };
    let Some(id) = optional_str(args, "subagent_id") else {
        return ToolResult::err("action='steer' requires 'subagent_id'.");
    };
    let Some(message) = optional_str(args, "message") else {
        return ToolResult::err("action='steer' requires a non-empty 'message'.");
    };
    match port.steer(&id, &message).await {
        Ok(info) => {
            let mut out = ToolResult::ok(format!(
                "Steered {} (status: {}); the message lands at its next tool result.",
                info.agent_id, info.status
            ));
            out.output = Some(serde_json::to_value(&info).unwrap_or(Value::Null));
            out.metadata = Some(json!({"agent_id": info.agent_id, "status": info.status}));
            out
        }
        Err(e) => ToolResult::err(e),
    }
}

pub(super) async fn stop_action(args: &Value, ctx: &ToolContext) -> ToolResult {
    let Some(port) = &ctx.subagent_port else {
        return ToolResult::err(
            "subagents are not available (no host subagent runner configured).",
        );
    };
    let Some(id) = optional_str(args, "subagent_id") else {
        return ToolResult::err("action='stop' requires 'subagent_id'.");
    };
    let stop: SubagentStopResult = match port.stop(&id).await {
        Ok(result) => result,
        Err(e) => return ToolResult::err(e),
    };
    let content = if stop.stopped {
        format!(
            "Stopped {} (status: {}).\n\nPartial result:\n{}",
            stop.info.agent_id, stop.info.status, stop.result
        )
    } else {
        format!(
            "Subagent {} was not running (status: {}).\n\nResult:\n{}",
            stop.info.agent_id, stop.info.status, stop.result
        )
    };
    let mut out = ToolResult::ok(content);
    out.output = Some(serde_json::to_value(&stop).unwrap_or(Value::Null));
    out.metadata = Some(json!({
        "agent_id": stop.info.agent_id,
        "status": stop.info.status,
        "stopped": stop.stopped,
    }));
    out
}

pub(super) async fn continue_action(args: &Value, ctx: &ToolContext) -> ToolResult {
    let Some(port) = &ctx.subagent_port else {
        return ToolResult::err(
            "subagents are not available (no host subagent runner configured).",
        );
    };
    let Some(id) = optional_str(args, "subagent_id") else {
        return ToolResult::err("action='continue' requires 'subagent_id' (a finished child).");
    };
    let Some(message) = optional_str(args, "message") else {
        return ToolResult::err("action='continue' requires a non-empty 'message'.");
    };
    let description =
        optional_str(args, "description").unwrap_or_else(|| "continue subagent task".to_string());
    if let Err(e) = validate_description(&description) {
        return ToolResult::err(e);
    }
    let run_in_background = args
        .get("run_in_background")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let outcome = match port
        .spawn(SubagentRequest {
            prompt: message,
            description,
            subagent_type: None,
            resume: Some(id),
            run_in_background,
            model: None,
            images: Vec::new(),
            ..Default::default()
        })
        .await
    {
        Ok(outcome) => outcome,
        Err(e) => return ToolResult::err(e),
    };
    outcome_result(outcome)
}
