//! `AgentSwarm` execution: bounded ramp scheduler (5 immediate, then one every
//! 700 ms), optional concurrency cap, per-task timeout override, durable item
//! events and ordered result rows.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use tokio::task::{JoinError, JoinSet};

use crate::builtins::swarm_args::{DEFAULT_SUBAGENT_TYPE, SwarmArgs, SwarmKind, SwarmTaskSpec};
use crate::builtins::swarm_result::{SwarmRow, completed_payload, item_payload, started_payload};
use crate::contract::{ToolContext, ToolUpdate, UpdateKind};
use crate::ports::{SubagentOutcome, SubagentPort, SubagentRequest};

const INITIAL_LAUNCH_LIMIT: usize = 5;
const INITIAL_LAUNCH_INTERVAL_MS: u64 = 700;

pub struct SwarmExecOptions {
    pub timeout_ms: Option<u64>,
    pub max_concurrency: Option<usize>,
}

fn record(ctx: &ToolContext, kind: &str, payload: serde_json::Value) {
    if let Some(port) = &ctx.swarm_port {
        let _ = port.record_event(kind, payload);
    }
}

fn build_request(
    spec: &SwarmTaskSpec,
    args: &SwarmArgs,
    profile_name: &str,
    ctx: &ToolContext,
    timeout_ms: Option<u64>,
) -> SubagentRequest {
    let description_name = if spec.kind == SwarmKind::Resume {
        "subagent"
    } else {
        profile_name
    };
    let description = format!("{} #{} ({description_name})", args.description, spec.index);
    let (subagent_type, resume, model) = match spec.kind {
        SwarmKind::Resume => (None, spec.agent_id.clone(), None),
        SwarmKind::Spawn => (args.subagent_type.clone(), None, args.model.clone()),
    };
    SubagentRequest {
        prompt: spec.prompt.clone(),
        description,
        subagent_type,
        resume,
        run_in_background: false,
        model,
        images: Vec::new(),
        timeout_ms,
        parent_tool_call_id: Some(ctx.tool_call_id.clone()),
        swarm_index: Some(spec.index),
        swarm_item: spec.item.clone(),
    }
}

fn row_from_result(spec: SwarmTaskSpec, result: Result<SubagentOutcome, String>) -> SwarmRow {
    match result {
        Ok(outcome) if outcome.status == "completed" => {
            SwarmRow::completed(spec, outcome.agent_id, outcome.result)
        }
        Ok(outcome) if outcome.status == "stopped" => {
            SwarmRow::aborted(spec, Some(outcome.agent_id), "started")
        }
        Ok(outcome) => {
            let error = if outcome.result.trim().is_empty() {
                format!("subagent ended with status '{}'", outcome.status)
            } else {
                outcome.result
            };
            SwarmRow::failed(spec, Some(outcome.agent_id), error, None)
        }
        Err(err) => {
            let lower = err.to_ascii_lowercase();
            if lower.contains("timeout") || lower.contains("timed out") {
                SwarmRow::failed(spec, None, "Subagent timed out.".into(), None)
            } else if lower.contains("cancel") || lower.contains("aborted") {
                SwarmRow::aborted(spec, None, "started")
            } else {
                SwarmRow::failed(spec, None, err, None)
            }
        }
    }
}

type SwarmJoin = Result<(u32, Result<SubagentOutcome, String>), JoinError>;

fn apply_join(
    ctx: &ToolContext,
    specs: &[SwarmTaskSpec],
    results: &mut [Option<SwarmRow>],
    joined: Option<SwarmJoin>,
) {
    let Some(joined) = joined else {
        return;
    };
    let row = match joined {
        Ok((index, result)) => {
            let Some(spec) = specs.get(index.saturating_sub(1) as usize).cloned() else {
                return;
            };
            row_from_result(spec, result)
        }
        Err(err) => {
            let Some(pos) = results.iter().position(Option::is_none) else {
                return;
            };
            let spec = specs[pos].clone();
            SwarmRow::failed(spec, None, format!("swarm task panicked: {err}"), None)
        }
    };
    let pos = row.spec.index.saturating_sub(1) as usize;
    let state = row.status;
    record(
        ctx,
        "swarm_item",
        item_payload(&ctx.tool_call_id, &row.spec, state, Some(&row)),
    );
    if let Some(slot) = results.get_mut(pos) {
        *slot = Some(row);
    }
    let done = results.iter().filter(|row| row.is_some()).count();
    ctx.emit(ToolUpdate {
        kind: UpdateKind::Status,
        text: format!("AgentSwarm: {done}/{} finished", results.len()),
        percent: None,
    });
}

/// Run every swarm task and return rows in original index order.
pub async fn execute_swarm(
    ctx: &ToolContext,
    args: SwarmArgs,
    port: Arc<dyn SubagentPort>,
    options: SwarmExecOptions,
) -> Vec<SwarmRow> {
    let specs = args.tasks.clone();
    record(
        ctx,
        "swarm_started",
        started_payload(&ctx.tool_call_id, &args),
    );
    let profile_name = args
        .subagent_type
        .clone()
        .unwrap_or_else(|| DEFAULT_SUBAGENT_TYPE.to_string());
    let mut results: Vec<Option<SwarmRow>> = (0..specs.len()).map(|_| None).collect();
    let mut pending: VecDeque<SwarmTaskSpec> = args.tasks.clone().into();
    let mut active: JoinSet<(u32, Result<SubagentOutcome, String>)> = JoinSet::new();
    let cap = options.max_concurrency.filter(|cap| *cap > 0);
    let mut launched = 0usize;
    let mut next_launch: Option<tokio::time::Instant> = None;

    loop {
        loop {
            if pending.is_empty() || cap.is_some_and(|limit| active.len() >= limit) {
                break;
            }
            let now = tokio::time::Instant::now();
            let ramp_ok =
                launched < INITIAL_LAUNCH_LIMIT || next_launch.is_some_and(|at| now >= at);
            if !ramp_ok {
                break;
            }
            let Some(spec) = pending.pop_front() else {
                break;
            };
            record(
                ctx,
                "swarm_item",
                item_payload(&ctx.tool_call_id, &spec, "running", None),
            );
            let request = build_request(&spec, &args, &profile_name, ctx, options.timeout_ms);
            let port = port.clone();
            active.spawn(async move {
                let result = port.spawn(request).await;
                (spec.index, result)
            });
            launched += 1;
            if launched >= INITIAL_LAUNCH_LIMIT {
                next_launch = Some(
                    tokio::time::Instant::now() + Duration::from_millis(INITIAL_LAUNCH_INTERVAL_MS),
                );
            }
        }
        if pending.is_empty() && active.is_empty() {
            break;
        }
        if active.is_empty() {
            if let Some(at) = next_launch {
                tokio::time::sleep_until(at).await;
            }
            continue;
        }
        let waiting_ramp = !pending.is_empty()
            && cap.is_none_or(|limit| active.len() < limit)
            && launched >= INITIAL_LAUNCH_LIMIT;
        let future_launch = waiting_ramp
            .then_some(next_launch)
            .flatten()
            .filter(|at| *at > tokio::time::Instant::now());
        if let Some(at) = future_launch {
            tokio::select! {
                joined = active.join_next() => {
                    apply_join(ctx, &specs, &mut results, joined);
                }
                _ = tokio::time::sleep_until(at) => {}
            }
        } else {
            let joined = active.join_next().await;
            apply_join(ctx, &specs, &mut results, joined);
        }
    }

    let rows: Vec<SwarmRow> = results
        .into_iter()
        .enumerate()
        .map(|(pos, row)| {
            row.unwrap_or_else(|| SwarmRow::aborted(specs[pos].clone(), None, "not_started"))
        })
        .collect();
    record(
        ctx,
        "swarm_completed",
        completed_payload(&ctx.tool_call_id, &rows),
    );
    rows
}
