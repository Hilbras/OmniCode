//! `WaitFor` and shared task formatting (spec 0020a).

use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolContext, ToolMeta, ToolResult};
use crate::limits::WAIT_FOR_MAX_TIMEOUT_S;
use crate::registry::Registry;
use crate::task_port::TaskSnapshot;

const OUTPUT_PREVIEW_BYTES: usize = 32 * 1024;

use super::tasks::task_port;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub(super) fn format_wall_time(snapshot: &TaskSnapshot) -> String {
    if snapshot.started_at <= 0 {
        return "unknown".into();
    }
    let end = snapshot.ended_at.unwrap_or_else(now_ms);
    let ms = (end - snapshot.started_at).max(0);
    format!("{:.1}s", ms as f64 / 1000.0)
}

fn format_task_record(snapshot: &TaskSnapshot, retrieval: Option<&str>) -> String {
    let mut lines = vec![format!("Wall time: {}", format_wall_time(snapshot))];
    if let Some(status) = retrieval {
        lines.push(format!("retrieval_status: {status}"));
    }
    lines.push(format!("task_id: {}", snapshot.task_id));
    if !snapshot.description.is_empty() {
        lines.push(format!("description: {}", snapshot.description));
    }
    lines.push(format!("kind: {}", snapshot.kind.as_str()));
    lines.push(format!("status: {}", snapshot.status.as_str()));
    if snapshot.pid > 0 {
        lines.push(format!("pid: {}", snapshot.pid));
    }
    if let Some(code) = snapshot.exit_code {
        lines.push(format!("exit_code: {code}"));
    }
    if let Some(path) = &snapshot.output_path {
        lines.push(format!("output_path: {path}"));
    }
    if let Some(command) = &snapshot.command {
        lines.push(format!("command: {command}"));
    }
    if snapshot.detached {
        lines.push("detached: true".into());
    }
    if let Some(turn) = snapshot.owner_turn {
        lines.push(format!("owner_turn: {turn}"));
    }
    lines.join("\n")
}

pub(super) fn format_task_list(tasks: &[TaskSnapshot], active_only: bool) -> String {
    let label = if active_only {
        "active_background_tasks"
    } else {
        "background_tasks"
    };
    let mut out = format!("{label}: {}", tasks.len());
    if tasks.is_empty() {
        out.push_str("\nNo background tasks found.");
        return out;
    }
    for task in tasks {
        out.push('\n');
        out.push_str("---\n");
        out.push_str(&format_task_record(task, None));
    }
    out
}

fn tail_preview(text: &str) -> (String, bool) {
    if text.len() <= OUTPUT_PREVIEW_BYTES {
        return (text.to_string(), false);
    }
    let mut start = text.len() - OUTPUT_PREVIEW_BYTES;
    while start < text.len() && !text.is_char_boundary(start) {
        start += 1;
    }
    (text[start..].to_string(), true)
}

/// Read the newest 32 KB of a task's log file, falling back to snapshot output.
fn task_preview(snapshot: &TaskSnapshot) -> (String, bool) {
    if let Some(path) = &snapshot.output_path
        && let Ok(mut file) = std::fs::File::open(path)
        && let Ok(metadata) = file.metadata()
    {
        let len = metadata.len();
        if len == 0 {
            // Fall through to captured streams if the log is empty.
        } else if len as usize <= OUTPUT_PREVIEW_BYTES {
            let mut bytes = Vec::new();
            if file.read_to_end(&mut bytes).is_ok() {
                return (String::from_utf8_lossy(&bytes).to_string(), false);
            }
        } else if file
            .seek(SeekFrom::Start(len - OUTPUT_PREVIEW_BYTES as u64))
            .is_ok()
        {
            let mut bytes = vec![0u8; OUTPUT_PREVIEW_BYTES];
            if let Ok(n) = file.read(&mut bytes) {
                bytes.truncate(n);
                return (String::from_utf8_lossy(&bytes).to_string(), true);
            }
        }
    }
    let mut combined = String::new();
    if !snapshot.stdout.is_empty() {
        combined.push_str(&snapshot.stdout);
    }
    if !snapshot.stderr.is_empty() {
        if !combined.is_empty() && !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str(&snapshot.stderr);
    }
    tail_preview(&combined)
}

pub(super) fn format_output_body(snapshot: &TaskSnapshot) -> String {
    let (preview, truncated) = task_preview(snapshot);
    let mut lines = vec![format_task_record(
        snapshot,
        Some(if snapshot.status.is_terminal() {
            "success"
        } else {
            "not_ready"
        }),
    )];
    if truncated {
        match &snapshot.output_path {
            Some(path) => lines.push(format!(
                "Only the last {OUTPUT_PREVIEW_BYTES} bytes are shown above. Use the Read tool with the output_path to page through the full log (parameters: path, line_offset, n_lines).\n[Truncated. Full output: {path}]"
            )),
            None => lines.push(
                "[Truncated. No persisted full log is available for this task.]".into(),
            ),
        }
    } else if let Some(path) = &snapshot.output_path {
        lines.push(format!(
            "The preview above is the complete output. Use the Read tool with the output_path if you need to re-read the full log later: {path}"
        ));
    }
    lines.push(String::new());
    lines.push("[output]".into());
    if preview.trim_end().is_empty() {
        lines.push("[no output available]".into());
    } else {
        lines.push(preview.trim_end().to_string());
    }
    lines.join("\n")
}

fn preview_for_completed(snapshot: &TaskSnapshot) -> String {
    let (preview, truncated) = task_preview(snapshot);
    if preview.trim_end().is_empty() {
        return "[no output available]".into();
    }
    if truncated {
        format!(
            "[Truncated to the last {OUTPUT_PREVIEW_BYTES} bytes]\n{}",
            preview.trim_end()
        )
    } else {
        preview.trim_end().to_string()
    }
}

async fn wait_for_steer(signal: Option<Arc<tokio::sync::Notify>>) {
    match signal {
        Some(notify) => notify.notified().await,
        None => std::future::pending::<()>().await,
    }
}

pub struct WaitForTool {
    meta: ToolMeta,
}

impl WaitForTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "WaitFor",
            "Wait inside the current turn for background tasks to finish. Parameters: timeout (required seconds, max 90) and optional task_id. Without task_id, returns as soon as any task running at call time finishes (or immediately when none are running). A timeout is not an error: it lists the tasks still running.",
            json!({
                "type": "object",
                "properties": {
                    "timeout": {"type": "integer", "description": "Timeout in seconds (required, max 90)", "minimum": 1, "maximum": 90},
                    "task_id": {"type": "string", "description": "Optional specific task to wait for"}
                },
                "required": ["timeout"]
            }),
        );
        meta.aliases = vec!["wait_for".into(), "wait".into()];
        meta.read_only = true;
        meta.concurrent_safe = false;
        meta.side_effect = SideEffect::None;
        Self { meta }
    }
}

impl Default for WaitForTool {
    fn default() -> Self {
        Self::new()
    }
}

fn format_wait_timeout(
    task_id: Option<&str>,
    waited_ms: u64,
    timeout_ms: u64,
    running: &[TaskSnapshot],
) -> String {
    let mut lines = vec!["wait_status: timed_out".to_string()];
    if let Some(id) = task_id {
        lines.push(format!("task_id: {id}"));
    }
    lines.push(format!("waited_ms: {waited_ms}"));
    lines.push(format!("timeout_ms: {timeout_ms}"));
    lines.push(
        "The wait ended before the task finished — a timeout is not an error. Prefer continuing with other work over waiting again; completion arrives via automatic notification."
            .into(),
    );
    if !running.is_empty() {
        lines.push(String::new());
        lines.push("[still_running]".into());
        lines.push(format_task_list(running, true));
    }
    lines.join("\n")
}

fn format_wait_completed(finished: &[TaskSnapshot], waited_ms: u64, timeout_ms: u64) -> String {
    let mut lines = vec!["wait_status: completed".to_string()];
    if let Some(first) = finished.first() {
        lines.push(format!("task_id: {}", first.task_id));
    }
    lines.push(format!("waited_ms: {waited_ms}"));
    lines.push(format!("timeout_ms: {timeout_ms}"));
    for snapshot in finished {
        lines.push(String::new());
        lines.push("[finished]".into());
        lines.push(format_task_record(snapshot, None));
        lines.push("[output]".into());
        lines.push(preview_for_completed(snapshot));
    }
    lines.join("\n")
}

#[async_trait]
impl Tool for WaitForTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(raw_timeout) = args.get("timeout") else {
            return ToolResult::err("missing 'timeout'");
        };
        let Some(timeout) = raw_timeout.as_i64() else {
            return ToolResult::err("timeout must be an integer number of seconds");
        };
        if timeout <= 0 || timeout as u64 > WAIT_FOR_MAX_TIMEOUT_S {
            return ToolResult::err(format!(
                "timeout must be an integer between 1 and {WAIT_FOR_MAX_TIMEOUT_S} seconds."
            ));
        }
        let timeout_ms = timeout as u64 * 1000;
        let task_id = args
            .get("task_id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let port = task_port(ctx);
        if let Some(id) = &task_id {
            if port.snapshot(id).is_none() {
                return ToolResult::err(format!("Task not found: {id}"));
            }
        } else if port.list().iter().all(|task| task.status.is_terminal()) {
            let body = format!(
                "wait_status: no_tasks\nwaited_ms: 0\ntimeout_ms: {timeout_ms}\n\nNo background tasks are running, so there is nothing to wait for. Finished tasks report back via automatic notification."
            );
            return ToolResult::ok(body);
        }
        let started = Instant::now();
        let port_wait = port.clone();
        let wait_id = task_id.clone();
        let wait_future =
            tokio::task::spawn_blocking(move || port_wait.wait_for(timeout_ms, wait_id.as_deref()));
        let steer_signal = ctx.steer_signal.clone();
        let results = tokio::select! {
            biased;
            _ = ctx.cancel.notified() => {
                return ToolResult::ok("wait_status: interrupted\nreason: cancelled\nBackground tasks keep running.");
            }
            _ = wait_for_steer(steer_signal) => {
                return ToolResult::ok("wait_status: interrupted\nreason: steer\nNew input ended this wait early. Read the new input before deciding what to do next. Background tasks have not been stopped; completion still arrives via automatic notification.");
            }
            joined = wait_future => match joined {
                Ok(results) => results,
                Err(err) => return ToolResult::err(format!("Task wait failed: {err}")),
            }
        };
        let waited_ms = started.elapsed().as_millis() as u64;
        if let Some(id) = &task_id {
            let Some(snapshot) = results.into_iter().find(|s| &s.task_id == id) else {
                return ToolResult::err(format!("Task not found: {id}"));
            };
            if snapshot.status.is_terminal() {
                port.mark_reported(id);
                let body =
                    format_wait_completed(std::slice::from_ref(&snapshot), waited_ms, timeout_ms);
                let mut out = ToolResult::ok(body);
                out.output = Some(serde_json::to_value(&snapshot).unwrap_or(Value::Null));
                return out;
            }
            let body = format_wait_timeout(Some(id), waited_ms, timeout_ms, &[snapshot]);
            return ToolResult::ok(body);
        }
        let terminal: Vec<TaskSnapshot> = results
            .iter()
            .filter(|s| s.status.is_terminal())
            .cloned()
            .collect();
        if !terminal.is_empty() {
            for snapshot in &terminal {
                port.mark_reported(&snapshot.task_id);
            }
            let body = format_wait_completed(&terminal, waited_ms, timeout_ms);
            let mut out = ToolResult::ok(body);
            out.output = Some(serde_json::to_value(&terminal).unwrap_or(Value::Null));
            return out;
        }
        let running = if results.is_empty() {
            port.list()
                .into_iter()
                .filter(|s| !s.status.is_terminal())
                .collect()
        } else {
            results
        };
        ToolResult::ok(format_wait_timeout(None, waited_ms, timeout_ms, &running))
    }
}

pub(super) fn register(registry: &mut Registry) {
    registry.register(Arc::new(WaitForTool::new()));
}
