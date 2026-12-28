//! Background task tools: `TaskList`, `TaskOutput`, `TaskStop` (spec 0020a).

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolContext, ToolMeta, ToolResult};
use crate::limits::{TASK_LIST_DEFAULT_LIMIT, TASK_LIST_MAX_LIMIT};
use crate::registry::Registry;
use crate::task_inline::InlineTaskManager;
use crate::task_port::{TaskPort, TaskSnapshot};

use super::tasks_wait::{format_output_body, format_task_list, format_wall_time};

pub(super) fn task_port(ctx: &ToolContext) -> Arc<dyn TaskPort> {
    match &ctx.task_port {
        Some(port) => port.clone(),
        None => InlineTaskManager::global(),
    }
}

pub struct TaskListTool {
    meta: ToolMeta,
}

impl TaskListTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "TaskList",
            "List background tasks. Parameters: active_only (default true; only unfinished tasks) and limit (1-100, default 20). Returns task id, kind, status, description, wall time, output path and command.",
            json!({
                "type": "object",
                "properties": {
                    "active_only": {"type": "boolean", "description": "List only unfinished tasks (default true)"},
                    "limit": {"type": "integer", "description": "Maximum tasks to return (1-100, default 20)", "minimum": 1, "maximum": 100}
                }
            }),
        );
        meta.aliases = vec!["task_list".into(), "tasks".into()];
        meta.read_only = true;
        meta.concurrent_safe = true;
        meta.side_effect = SideEffect::None;
        Self { meta }
    }
}

impl Default for TaskListTool {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Tool for TaskListTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let active_only = args
            .get("active_only")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let limit = match args.get("limit") {
            None | Some(Value::Null) => TASK_LIST_DEFAULT_LIMIT,
            Some(v) => match v.as_u64() {
                Some(n) if (1..=TASK_LIST_MAX_LIMIT as u64).contains(&n) => n as usize,
                _ => {
                    return ToolResult::err(format!(
                        "limit must be an integer between 1 and {TASK_LIST_MAX_LIMIT}."
                    ));
                }
            },
        };
        let port = task_port(ctx);
        let mut tasks: Vec<TaskSnapshot> = port
            .list()
            .into_iter()
            .filter(|task| !active_only || !task.status.is_terminal())
            .collect();
        tasks.sort_by(|a, b| {
            a.started_at
                .cmp(&b.started_at)
                .then_with(|| a.task_id.cmp(&b.task_id))
        });
        tasks.truncate(limit);
        let mut out = ToolResult::ok(format_task_list(&tasks, active_only));
        out.output = Some(serde_json::to_value(&tasks).unwrap_or(Value::Null));
        out.metadata = Some(json!({"tasks": tasks.len(), "active_only": active_only}));
        out
    }
}

pub struct TaskOutputTool {
    meta: ToolMeta,
}

impl TaskOutputTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "TaskOutput",
            "Return the current status and output of a background task by task_id. Non-blocking: the inline preview shows at most the newest 32 KB; the full log stays on disk and is returned as output_path for paginated Read access. Completion is delivered automatically.",
            json!({
                "type": "object",
                "properties": {
                    "task_id": {"type": "string", "description": "Task id returned by Bash/Agent"}
                },
                "required": ["task_id"]
            }),
        );
        meta.aliases = vec!["task_output".into()];
        meta.read_only = true;
        meta.concurrent_safe = true;
        meta.side_effect = SideEffect::None;
        Self { meta }
    }
}

impl Default for TaskOutputTool {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Tool for TaskOutputTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(task_id) = args
            .get("task_id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return ToolResult::err("missing 'task_id'");
        };
        let port = task_port(ctx);
        let Some(snapshot) = port.snapshot(task_id) else {
            return ToolResult::err(format!("Task not found: {task_id}"));
        };
        let mut out = ToolResult::ok(format_output_body(&snapshot));
        out.output = Some(serde_json::to_value(&snapshot).unwrap_or(Value::Null));
        out.metadata = Some(json!({
            "task_id": snapshot.task_id,
            "status": snapshot.status.as_str(),
            "output_path": snapshot.output_path,
        }));
        out
    }
}

pub struct TaskStopTool {
    meta: ToolMeta,
}

impl TaskStopTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "TaskStop",
            "Stop a running background task (task_id, optional reason; default 'Stopped by TaskStop'). Safe on tasks already in a terminal state. Requires approval.",
            json!({
                "type": "object",
                "properties": {
                    "task_id": {"type": "string", "description": "Task id to stop"},
                    "reason": {"type": "string", "description": "Optional reason (default: Stopped by TaskStop)"}
                },
                "required": ["task_id"]
            }),
        );
        meta.aliases = vec!["task_stop".into(), "kill_task".into()];
        meta.read_only = false;
        meta.destructive = true;
        meta.concurrent_safe = false;
        meta.side_effect = SideEffect::External;
        Self { meta }
    }
}

impl Default for TaskStopTool {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Tool for TaskStopTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(task_id) = args
            .get("task_id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return ToolResult::err("missing 'task_id'");
        };
        let reason = args
            .get("reason")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Stopped by TaskStop")
            .to_string();
        let port = task_port(ctx);
        let Some(before) = port.snapshot(task_id) else {
            return ToolResult::err(format!("Task not found: {task_id}"));
        };
        if before.status.is_terminal() {
            port.mark_reported(task_id);
            let body = format!(
                "Wall time: {}\ntask_id: {}\nstatus: {}\nreason: Task already in terminal state",
                format_wall_time(&before),
                before.task_id,
                before.status.as_str()
            );
            let mut out = ToolResult::ok(body);
            out.output = Some(serde_json::to_value(&before).unwrap_or(Value::Null));
            return out;
        }
        let stopped = port.stop_with_reason(task_id, Some(&reason));
        if !stopped {
            return ToolResult::err(format!("Failed to stop task: {task_id}"));
        }
        let after = port.wait(task_id, 3_000).unwrap_or(before);
        if after.status.is_terminal() {
            port.mark_reported(task_id);
        }
        let body = format!(
            "Wall time: {}\ntask_id: {}\nstatus: {}\nreason: {reason}",
            format_wall_time(&after),
            after.task_id,
            after.status.as_str()
        );
        let mut out = ToolResult::ok(body);
        out.output = Some(serde_json::to_value(&after).unwrap_or(Value::Null));
        out.metadata = Some(json!({
            "task_id": after.task_id,
            "status": after.status.as_str(),
            "reason": reason,
        }));
        out
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(Arc::new(TaskListTool::new()));
    registry.register(Arc::new(TaskOutputTool::new()));
    registry.register(Arc::new(TaskStopTool::new()));
    super::tasks_wait::register(registry);
}
