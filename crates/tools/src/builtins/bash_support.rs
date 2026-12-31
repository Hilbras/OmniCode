//! Bash helper functions: sandbox preparation, timeout parsing, formatting.

use std::path::PathBuf;

use serde_json::Value;

use crate::contract::{ToolContext, ToolResult};
use crate::limits::{
    BASH_BG_DEFAULT_TIMEOUT_MS, BASH_BG_MAX_TIMEOUT_MS, BASH_FG_TIMEOUT_MS, BASH_MAX_TIMEOUT_MS,
    BASH_OUTPUT_CAPTURE_BYTES,
};
use crate::task_port::{TaskSnapshot, TaskStatus};

const DEFAULT_SHELL: &str = "/bin/bash";

pub(super) struct Prepared {
    pub program: String,
    pub args: Vec<String>,
    pub sandbox_reason: Option<String>,
    pub launch: Option<omnicode_sandbox::SandboxLaunch>,
    pub env: Option<Vec<(String, String)>>,
    pub keep_alive: Option<std::sync::Arc<dyn std::any::Any + Send + Sync>>,
}

pub(super) fn foreground_result(
    snap: &TaskSnapshot,
    sandbox_reason: Option<&str>,
    label: &str,
) -> ToolResult {
    let body = render_foreground_body(snap, sandbox_reason);
    match snap.status {
        TaskStatus::TimedOut => {
            ToolResult::err(format!("Command killed by timeout ({label})\n{body}"))
        }
        TaskStatus::Killed | TaskStatus::Stopped => {
            ToolResult::err(format!("Interrupted by user\n{body}"))
        }
        TaskStatus::Completed => ToolResult::ok(body),
        TaskStatus::Pending | TaskStatus::Failed | TaskStatus::Running => {
            let mut result = ToolResult::ok(body);
            result.is_error = true;
            result
        }
    }
}

pub(super) fn render_foreground_body(snap: &TaskSnapshot, sandbox_reason: Option<&str>) -> String {
    let code = snap.exit_code.unwrap_or(-1);
    let mut body = String::new();
    if let Some(reason) = sandbox_reason {
        body.push_str(&format!("[sandbox] {reason}\n"));
    }
    body.push_str(&format!("exit_code: {code}\n"));
    let stdout = clip(&snap.stdout);
    if !stdout.is_empty() {
        body.push_str(&format!("stdout:\n{stdout}\n"));
    }
    let stderr = clip(&snap.stderr);
    if !stderr.is_empty() {
        body.push_str(&format!("stderr:\n{stderr}\n"));
    }
    body
}

pub(super) fn foreground_output(snap: &TaskSnapshot) -> String {
    let mut out = String::new();
    let stdout = clip(&snap.stdout);
    if !stdout.is_empty() {
        out.push_str(&format!("stdout:\n{stdout}\n"));
    }
    let stderr = clip(&snap.stderr);
    if !stderr.is_empty() {
        out.push_str(&format!("stderr:\n{stderr}\n"));
    }
    out
}

pub(super) fn background_result(
    task_id: &str,
    pid: u32,
    description: &str,
    status: &str,
    scenario: &str,
    sandbox_reason: Option<&str>,
    foreground_output: Option<&str>,
) -> String {
    let mut out =
        format!("task_id: {task_id}\npid: {pid}\ndescription: {description}\nstatus: {status}\n");
    if let Some(reason) = sandbox_reason {
        out.push_str(&format!("sandbox: {reason}\n"));
    }
    out.push_str("automatic_notification: true\n");
    if scenario == "foreground_detached" {
        out.push_str(
            "next_step: The task now runs in the background. You will be automatically notified \
             when it completes — do NOT wait, poll, or call TaskOutput on it; continue with your \
             current work.\n",
        );
    } else {
        out.push_str(
            "next_step: The completion arrives automatically in a later turn — do NOT wait, poll, \
             or call TaskOutput on it; continue with your current work.\n",
        );
        out.push_str("next_step: Use TaskStop only if the task must be cancelled.\n");
    }
    out.push_str("human_shell_hint: The task is visible in the background-task panel.");
    if let Some(tail) = foreground_output
        && !tail.is_empty()
    {
        out.push_str("\n\nforeground_output:\n");
        out.push_str(tail.trim_end());
    }
    out
}

pub(super) fn resolve_cwd(args: &Value, ctx: &ToolContext) -> Result<PathBuf, String> {
    let Some(raw) = args.get("cwd").and_then(|v| v.as_str()) else {
        return Ok(ctx.cwd.clone());
    };
    if let Some(policy) = &ctx.path_policy {
        match policy.check(raw) {
            crate::path_policy::PathVerdict::HardDenied => {
                return Err(format!("path '{raw}' is blocked by hard-deny policy"));
            }
            crate::path_policy::PathVerdict::Sensitive => {
                return Err(format!("cwd '{raw}' is a sensitive location"));
            }
            _ => {}
        }
    }
    let path = ctx.guard_path(raw)?;
    if !path.is_dir() {
        return Err(format!("\"{raw}\" is not a directory."));
    }
    Ok(path)
}

pub(super) fn parse_timeout(
    args: &Value,
    background: bool,
    ctx: &ToolContext,
) -> Result<Option<u64>, String> {
    let value = args.get("timeout").or_else(|| args.get("timeout_ms"));
    let cap = if background {
        BASH_BG_MAX_TIMEOUT_MS
    } else {
        BASH_MAX_TIMEOUT_MS
    };
    let kind = if background {
        "background"
    } else {
        "foreground"
    };
    let Some(value) = value else {
        if background {
            return Ok(background_default_timeout(ctx));
        }
        return Ok(Some(BASH_FG_TIMEOUT_MS));
    };
    let ms = value
        .as_i64()
        .ok_or_else(|| "timeout must be an integer number of milliseconds".to_string())?;
    if ms <= 0 {
        return Err("timeout must be a positive number of milliseconds".to_string());
    }
    if ms as u64 > cap {
        return Err(format!("timeout must be <= {cap} ms ({kind})"));
    }
    Ok(Some(ms as u64))
}

/// Configured background default timeout (`bash_bg_timeout_ms` fact; null =
/// none; absent = legacy 600 s).
pub(super) fn background_default_timeout(ctx: &ToolContext) -> Option<u64> {
    match ctx.facts.get("bash_bg_timeout_ms") {
        Some(Value::Null) => None,
        Some(value) => value.as_u64().or(Some(BASH_BG_DEFAULT_TIMEOUT_MS)),
        None => Some(BASH_BG_DEFAULT_TIMEOUT_MS),
    }
}

pub(super) fn auto_background(ctx: &ToolContext) -> bool {
    if let Some(flag) = ctx
        .facts
        .get("bash_auto_background")
        .and_then(|v| v.as_bool())
    {
        return flag;
    }
    match std::env::var("OMNICODE_BASH_AUTO_BACKGROUND") {
        Ok(value) => !matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        Err(_) => true,
    }
}

pub(super) fn foreground_description(command: &str) -> String {
    let line = command.lines().next().unwrap_or(command).trim();
    if line.chars().count() > 80 {
        format!("{}…", line.chars().take(79).collect::<String>())
    } else {
        line.to_string()
    }
}

pub(super) fn format_timeout_label(ms: u64) -> String {
    if ms.is_multiple_of(1000) {
        format!("{}s", ms / 1000)
    } else {
        format!("{ms}ms")
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn prepare_command(
    ctx: &ToolContext,
    command: &str,
    allowed_hosts: Option<Vec<String>>,
) -> Result<Prepared, ToolResult> {
    let mut proxy_env: Option<Vec<(String, String)>> = None;
    let mut keep_alive: Option<std::sync::Arc<dyn std::any::Any + Send + Sync>> = None;
    if let Some(hosts) = allowed_hosts.filter(|hosts| !hosts.is_empty()) {
        if let Some(settings) = ctx.sandbox.as_deref()
            && settings.is_enabled()
            && !settings.network_shared
        {
            return Err(ToolResult::err(
                omnicode_sandbox::host_restriction_denial_message(&hosts),
            ));
        }
        let allow_private = hosts.iter().any(|raw| {
            let host = omnicode_egress::normalize_host(raw);
            host == "localhost"
                || host.ends_with(".localhost")
                || host
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(omnicode_egress::is_private_ip)
        });
        let mut config = omnicode_egress::BrokerConfig::new(hosts.clone())
            .with_allow_private_network(allow_private);
        for credential in &ctx.egress_credentials {
            config = config.with_credential(credential.clone());
        }
        let broker = match omnicode_egress::RunningBroker::start(config) {
            Ok(broker) => broker,
            Err(_) => {
                return Err(ToolResult::err(
                    omnicode_sandbox::host_restriction_denial_message(&hosts),
                ));
            }
        };
        let env = broker.proxy_env();
        let base: Vec<(String, String)> = std::env::vars().collect();
        proxy_env = Some(omnicode_egress::child_env_with_proxy(&base, &env));
        keep_alive = Some(std::sync::Arc::new(broker));
    }
    let mut prepared = match ctx.sandbox.as_deref() {
        Some(settings) if settings.is_enabled() => {
            let workspace = ctx
                .path_policy
                .as_ref()
                .map(|p| p.workspace_root().to_path_buf())
                .unwrap_or_else(|| ctx.cwd.clone());
            let mut policy = omnicode_sandbox::SandboxPolicy::new(workspace, ctx.cwd.clone());
            policy.deny_read_paths = settings.deny_read_paths.clone();
            policy.cgroup_limits = settings.cgroup_limits;
            let probe =
                omnicode_sandbox::probe_linux(omnicode_sandbox::probe::DEFAULT_PROBE_TIMEOUT_MS);
            let prepared = omnicode_sandbox::prepare(omnicode_sandbox::PrepareRequest {
                mode: settings.mode,
                policy,
                availability: &probe.bwrap,
                preferred_backend: settings.backend.as_deref(),
                network_shared: settings.network_shared,
                write_roots: settings.write_roots.clone(),
                command_line: command,
                shell_path: DEFAULT_SHELL,
                allowed_hosts: None,
                probe: Some(&probe),
            });
            match prepared {
                omnicode_sandbox::SandboxPreparation::Sandbox(plan) => Prepared {
                    program: plan.command,
                    args: plan.args,
                    sandbox_reason: None,
                    launch: plan.linux.map(|launch| *launch),
                    env: None,
                    keep_alive: None,
                },
                omnicode_sandbox::SandboxPreparation::Direct { reason } => Prepared {
                    program: DEFAULT_SHELL.into(),
                    args: vec!["-c".into(), command.into()],
                    sandbox_reason: reason,
                    launch: None,
                    env: None,
                    keep_alive: None,
                },
                omnicode_sandbox::SandboxPreparation::Denied { message } => {
                    return Err(ToolResult::err(message));
                }
            }
        }
        _ => Prepared {
            program: DEFAULT_SHELL.into(),
            args: vec!["-c".into(), command.into()],
            sandbox_reason: None,
            launch: None,
            env: None,
            keep_alive: None,
        },
    };
    prepared.env = proxy_env;
    prepared.keep_alive = keep_alive;
    Ok(prepared)
}

pub(super) fn clip(s: &str) -> String {
    if s.len() <= BASH_OUTPUT_CAPTURE_BYTES {
        return s.to_string();
    }
    let mut end = BASH_OUTPUT_CAPTURE_BYTES;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n[truncated]", &s[..end])
}
