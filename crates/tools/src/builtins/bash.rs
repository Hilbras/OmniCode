//! `Bash` — shell execution with timeouts, auto-background, process-group
//! termination, stdin closure and live output (spec 0021c).
//!
//! Sandbox/shell-policy preparation is unchanged: bubblewrap plan when a
//! sandbox backend is available, `[sandbox] <reason>` note on auto fallback,
//! refusal in required mode, and refusal when an exec-policy hosts amendment
//! cannot be enforced.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};

use super::bash_support::{
    Prepared, auto_background, background_default_timeout, background_result,
    foreground_description, foreground_output, foreground_result, format_timeout_label,
    parse_timeout, prepare_command, render_foreground_body, resolve_cwd,
};
use crate::contract::{
    SideEffect, Tool, ToolAccess, ToolAccesses, ToolContext, ToolMeta, ToolResult,
};
use crate::limits::BASH_OUTPUT_CAPTURE_BYTES;
use crate::registry::Registry;
use crate::task_inline::InlineTaskManager;
use crate::task_port::{TaskPort, TaskSnapshot, TaskSpec, TaskStatus};

pub struct BashTool {
    meta: ToolMeta,
}

impl BashTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "Bash",
            "Run a bash command in the working directory. Returns exit code, stdout and stderr. \
             Supports a cwd, a millisecond timeout (foreground default 60s, max 5min; background \
             default 10min, max 24h), run_in_background with a required description, \
             disable_timeout, stdin closed, and auto-backgrounding on foreground timeout. On \
             Windows this tool runs through Git Bash; prefer POSIX paths in commands.",
            json!({
                "type": "object",
                "properties": {
                    "command": {"type": "string", "description": "Shell command to execute"},
                    "cwd": {"type": "string", "description": "Working directory (default: session cwd)"},
                    "timeout": {"type": "integer", "description": "Timeout in milliseconds (foreground default 60000 max 300000; background default 600000 max 86400000)"},
                    "timeout_ms": {"type": "integer", "description": "Legacy alias for timeout"},
                    "run_in_background": {"type": "boolean", "description": "Start as a background task and return its task id"},
                    "description": {"type": "string", "description": "Short task description (required when run_in_background is true)"},
                    "disable_timeout": {"type": "boolean", "description": "Do not apply a timeout (background tasks only)"}
                },
                "required": ["command"]
            }),
        );
        meta.aliases = vec!["bash".into(), "shell".into(), "exec".into()];
        meta.side_effect = SideEffect::All;
        meta.destructive = true;
        meta.max_output_bytes = Some(BASH_OUTPUT_CAPTURE_BYTES + 32 * 1024);
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(BashTool::new()));
}

#[async_trait]
impl Tool for BashTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, _args: &Value) -> ToolAccesses {
        vec![ToolAccess::All]
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(command) = args.get("command").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'command'");
        };
        if command.trim().is_empty() {
            return ToolResult::err("Command cannot be empty.");
        }
        if let Some(policy) = &ctx.path_policy
            && let Some(token) = policy.command_hard_denied(command)
        {
            return ToolResult::err(format!("command touches hard-denied path '{token}'"));
        }
        let allowed_hosts = match &ctx.allowed_hosts {
            Some(hosts) if !hosts.is_empty() => Some(hosts.clone()),
            _ => ctx
                .allowed_hosts_resolver
                .as_ref()
                .and_then(|resolver| resolver(command)),
        };
        let cwd = match resolve_cwd(&args, ctx) {
            Ok(cwd) => cwd,
            Err(e) => return ToolResult::err(e),
        };
        let run_in_background = args
            .get("run_in_background")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let disable_timeout = args
            .get("disable_timeout")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let description = args
            .get("description")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|text| !text.is_empty());
        if run_in_background && description.is_none() {
            return ToolResult::err("description is required when run_in_background is true.");
        }
        let timeout_ms = match parse_timeout(&args, run_in_background, ctx) {
            Ok(ms) => ms,
            Err(e) => return ToolResult::err(e),
        };
        let mut prepared = match prepare_command(ctx, command, allowed_hosts) {
            Ok(prepared) => prepared,
            Err(error) => return error,
        };
        if run_in_background {
            // Background tasks are detached and outlive the spawning turn.
            // bwrap's --die-with-parent is tied to the spawning thread and
            // would kill the task as soon as that thread exits.
            prepared.args.retain(|arg| arg != "--die-with-parent");
        }
        let port: Arc<dyn TaskPort> = match &ctx.task_port {
            Some(port) => port.clone(),
            None => InlineTaskManager::global(),
        };
        let desc = description
            .map(str::to_string)
            .unwrap_or_else(|| foreground_description(command));
        if run_in_background {
            let bg_timeout = if disable_timeout { None } else { timeout_ms };
            let spec = TaskSpec {
                program: prepared.program,
                args: prepared.args,
                cwd,
                description: desc.clone(),
                timeout_ms: bg_timeout,
                on_update: None,
                done_tx: None,
                kind: crate::task_port::TaskKind::Process,
                owner_turn: ctx.facts.get("turn_id").and_then(|v| v.as_u64()),
                output_path: None,
                detached: true,
                sandbox_launch: prepared.launch,
                env: prepared.env,
                keep_alive: prepared.keep_alive,
            };
            let task_id = match port.start(spec) {
                Ok(id) => id,
                Err(e) => return ToolResult::err(e),
            };
            let pid = port.snapshot(&task_id).map(|s| s.pid).unwrap_or(0);
            let output = background_result(
                &task_id,
                pid,
                &desc,
                "running",
                "background_started",
                prepared.sandbox_reason.as_deref(),
                None,
            );
            return ToolResult::ok(output);
        }
        run_foreground(
            port,
            prepared,
            ctx,
            cwd,
            desc,
            command,
            timeout_ms.unwrap_or(crate::limits::BASH_FG_TIMEOUT_MS),
            disable_timeout,
        )
        .await
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_foreground(
    port: Arc<dyn TaskPort>,
    prepared: Prepared,
    ctx: &ToolContext,
    cwd: PathBuf,
    description: String,
    _command: &str,
    timeout_ms: u64,
    disable_timeout: bool,
) -> ToolResult {
    let (tx, mut rx) = tokio::sync::oneshot::channel();
    let on_update = ctx.on_update.as_ref().map(|sink| {
        let sink = sink.clone();
        let call_id = ctx.tool_call_id.clone();
        Arc::new(move |update| sink(&call_id, update))
            as Arc<dyn Fn(crate::contract::ToolUpdate) + Send + Sync>
    });
    let spec = TaskSpec {
        program: prepared.program,
        args: prepared.args,
        cwd,
        description: description.clone(),
        timeout_ms: None,
        on_update,
        done_tx: Some(tx),
        kind: crate::task_port::TaskKind::Process,
        owner_turn: ctx.facts.get("turn_id").and_then(|v| v.as_u64()),
        output_path: None,
        detached: false,
        sandbox_launch: prepared.launch,
        env: prepared.env,
        keep_alive: prepared.keep_alive,
    };
    let task_id = match port.start(spec) {
        Ok(id) => id,
        Err(e) => return ToolResult::err(e),
    };
    let label = format_timeout_label(timeout_ms);
    let snapshot: Option<TaskSnapshot> = tokio::select! {
        biased;
        _ = ctx.cancel.notified() => {
            port.stop(&task_id);
            let snap = port.wait(&task_id, 3_000);
            return ToolResult::err(format!(
                "Interrupted by user\n{}",
                snap.as_ref().map(|s| render_foreground_body(s, prepared.sandbox_reason.as_deref())).unwrap_or_default()
            ));
        }
        result = &mut rx => result.ok(),
        _ = tokio::time::sleep(Duration::from_millis(timeout_ms)) => {
            match port.snapshot(&task_id) {
                Some(s) if s.status != TaskStatus::Running => Some(s),
                _ => None,
            }
        }
    };
    let Some(snap) = snapshot else {
        if auto_background(ctx) {
            let bg_timeout = if disable_timeout {
                None
            } else {
                background_default_timeout(ctx)
            };
            port.set_timeout(&task_id, bg_timeout);
            port.mark_detached(&task_id);
            let current = port.snapshot(&task_id);
            let pid = current.as_ref().map(|s| s.pid).unwrap_or(0);
            let tail = current.as_ref().map(foreground_output).unwrap_or_default();
            let body = background_result(
                &task_id,
                pid,
                &description,
                "running",
                "foreground_detached",
                prepared.sandbox_reason.as_deref(),
                Some(&tail),
            );
            return ToolResult::ok(body);
        }
        port.stop(&task_id);
        let snap = port.wait(&task_id, 3_000);
        let mut message = format!("Command killed by timeout ({label})");
        if let Some(snap) = snap {
            let tail = foreground_output(&snap);
            if !tail.is_empty() {
                message.push('\n');
                message.push_str(&tail);
            }
        }
        return ToolResult::err(message);
    };
    foreground_result(&snap, prepared.sandbox_reason.as_deref(), &label)
}
