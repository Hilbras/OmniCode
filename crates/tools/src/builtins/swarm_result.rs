//! `AgentSwarm` result rows, XML rendering and durable event payloads.

use serde_json::{Value, json};

use super::swarm_args::{SwarmArgs, SwarmKind, SwarmTaskSpec};

#[derive(Debug, Clone)]
pub struct SwarmRow {
    pub spec: SwarmTaskSpec,
    pub agent_id: Option<String>,
    pub status: &'static str,
    pub state: Option<&'static str>,
    pub result: String,
    pub error: Option<String>,
    pub stop_reason: Option<String>,
}

impl SwarmRow {
    pub fn completed(spec: SwarmTaskSpec, agent_id: String, result: String) -> Self {
        Self {
            spec,
            agent_id: Some(agent_id),
            status: "completed",
            state: None,
            result,
            error: None,
            stop_reason: None,
        }
    }

    pub fn failed(
        spec: SwarmTaskSpec,
        agent_id: Option<String>,
        error: String,
        state: Option<&'static str>,
    ) -> Self {
        Self {
            spec,
            agent_id,
            status: "failed",
            state,
            result: String::new(),
            error: Some(error),
            stop_reason: None,
        }
    }

    pub fn aborted(spec: SwarmTaskSpec, agent_id: Option<String>, state: &'static str) -> Self {
        Self {
            spec,
            agent_id,
            status: "aborted",
            state: Some(state),
            result: String::new(),
            error: Some("Aborted by the user".into()),
            stop_reason: Some("aborted".into()),
        }
    }

    pub fn body(&self) -> &str {
        if self.status == "completed" {
            &self.result
        } else {
            self.error.as_deref().unwrap_or("unknown error")
        }
    }
}

pub fn counts(rows: &[SwarmRow]) -> (usize, usize, usize) {
    let completed = rows.iter().filter(|r| r.status == "completed").count();
    let failed = rows.iter().filter(|r| r.status == "failed").count();
    let aborted = rows.iter().filter(|r| r.status == "aborted").count();
    (completed, failed, aborted)
}

fn summary(completed: usize, failed: usize, aborted: usize) -> String {
    let mut parts = Vec::new();
    if completed > 0 {
        parts.push(format!("completed: {completed}"));
    }
    if failed > 0 {
        parts.push(format!("failed: {failed}"));
    }
    if aborted > 0 {
        parts.push(format!("aborted: {aborted}"));
    }
    parts.join(", ")
}

fn escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Render the old `<agent_swarm_result>` document (body intentionally raw).
pub fn render_results(rows: &[SwarmRow]) -> String {
    let (completed, failed, aborted) = counts(rows);
    let should_hint = rows
        .iter()
        .any(|row| row.status != "completed" || row.stop_reason.is_some())
        && rows.iter().any(|row| row.agent_id.is_some());
    let mut lines = vec![
        "<agent_swarm_result>".to_string(),
        format!("<summary>{}</summary>", summary(completed, failed, aborted)),
    ];
    if should_hint {
        lines.push(
            "<resume_hint>Call AgentSwarm with resume_agent_ids using the agent_id values in this result to continue unfinished work.</resume_hint>"
                .to_string(),
        );
    }
    for row in rows {
        let mode = if row.spec.kind == SwarmKind::Resume {
            " mode=\"resume\""
        } else {
            ""
        };
        let agent_id = row
            .agent_id
            .as_deref()
            .map(|id| format!(" agent_id=\"{}\"", escape_attr(id)))
            .unwrap_or_default();
        let item = row
            .spec
            .item
            .as_deref()
            .map(|value| format!(" item=\"{}\"", escape_attr(value)))
            .unwrap_or_default();
        let state = row
            .state
            .map(|state| format!(" state=\"{}\"", escape_attr(state)))
            .unwrap_or_default();
        let stop_reason = row
            .stop_reason
            .as_deref()
            .map(|reason| format!(" stop_reason=\"{}\"", escape_attr(reason)))
            .unwrap_or_default();
        lines.push(format!(
            "<subagent{mode}{agent_id}{item}{state} outcome=\"{}\"{stop_reason}>{}</subagent>",
            row.status,
            row.body()
        ));
    }
    lines.push("</agent_swarm_result>".to_string());
    lines.join("\n")
}

pub fn started_payload(tool_call_id: &str, args: &SwarmArgs) -> Value {
    let members: Vec<Value> = args
        .tasks
        .iter()
        .map(|task| {
            json!({
                "index": task.index,
                "kind": if task.kind == SwarmKind::Resume { "resume" } else { "spawn" },
                "item": task.item,
                "agent_id": task.agent_id,
                "state": "queued",
            })
        })
        .collect();
    json!({
        "tool_call_id": tool_call_id,
        "description": args.description,
        "subagent_type": args.subagent_type.as_deref().unwrap_or(super::swarm_args::DEFAULT_SUBAGENT_TYPE),
        "model": args.model,
        "total": args.tasks.len(),
        "members": members,
    })
}

pub fn item_payload(
    tool_call_id: &str,
    spec: &SwarmTaskSpec,
    state: &str,
    row: Option<&SwarmRow>,
) -> Value {
    let mut payload = json!({
        "tool_call_id": tool_call_id,
        "index": spec.index,
        "item": spec.item,
        "agent_id": row.and_then(|r| r.agent_id.clone()).or_else(|| spec.agent_id.clone()),
        "state": state,
    });
    if let Some(row) = row {
        if let Some(error) = &row.error {
            payload["error"] = json!(error);
        }
        if let Some(reason) = &row.stop_reason {
            payload["stop_reason"] = json!(reason);
        }
        if !row.result.is_empty() {
            let preview: String = row.result.chars().take(2000).collect();
            payload["result_preview"] = json!(preview);
        }
    }
    payload
}

pub fn completed_payload(tool_call_id: &str, rows: &[SwarmRow]) -> Value {
    let (completed, failed, aborted) = counts(rows);
    json!({
        "tool_call_id": tool_call_id,
        "total": rows.len(),
        "completed": completed,
        "failed": failed,
        "aborted": aborted,
    })
}
