//! Hook process runner: stdin JSON, isolated process group, timeout
//! SIGTERM → SIGKILL, exit/JSON decision semantics and fail-open errors.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::limits::{KILL_GRACE_MS, MAX_OUTPUT_BYTES};
use crate::types::{HookAction, HookDef, HookResult};

/// Run one hook command with `input` on stdin. `inherit_env` includes the
/// ambient environment; otherwise only a minimal whitelist plus rule env is
/// passed (ambient secrets never leak by default).
pub async fn run_hook(
    def: &HookDef,
    input: &Value,
    default_cwd: &Path,
    inherit_env: bool,
) -> HookResult {
    let cwd = def.cwd.clone().unwrap_or_else(|| default_cwd.to_path_buf());
    let payload = match serde_json::to_vec(input) {
        Ok(bytes) => bytes,
        Err(err) => return HookResult::errored(format!("failed to encode hook input: {err}")),
    };
    let mut command = shell_command(&def.command);
    command
        .current_dir(&cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    apply_env(&mut command, &def.env, inherit_env);
    #[cfg(unix)]
    {
        command.process_group(0);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => return HookResult::errored(format!("failed to spawn hook: {err}")),
    };
    let pid = child.id();
    let mut stdin = child.stdin.take();
    let stdout_task = child
        .stdout
        .take()
        .map(|reader| tokio::spawn(read_capped(reader)));
    let stderr_task = child
        .stderr
        .take()
        .map(|reader| tokio::spawn(read_capped(reader)));
    let write_task = tokio::spawn(async move {
        if let Some(mut stdin) = stdin.take() {
            let _ = stdin.write_all(&payload).await;
            let _ = stdin.shutdown().await;
        }
    });
    let timeout = Duration::from_secs(def.timeout_secs.max(1));
    let wait = child.wait();
    let (status, timed_out) = match tokio::time::timeout(timeout, wait).await {
        Ok(Ok(status)) => (Some(status), false),
        Ok(Err(err)) => {
            write_task.abort();
            let mut result = HookResult::errored(format!("hook wait failed: {err}"));
            result.stdout = collect(stdout_task).await;
            result.stderr = collect(stderr_task).await;
            return result;
        }
        Err(_) => {
            terminate_group(pid);
            // Give the process a brief moment to exit after SIGKILL.
            let status = tokio::time::timeout(Duration::from_secs(2), child.wait())
                .await
                .ok()
                .and_then(|res| res.ok());
            (status, true)
        }
    };
    let _ = write_task.await;
    let stdout = collect(stdout_task).await;
    let stderr = collect(stderr_task).await;
    let exit_code = status.and_then(|status| status.code());
    if timed_out {
        return HookResult {
            action: HookAction::Allow,
            stdout,
            stderr,
            exit_code,
            timed_out: true,
            ..Default::default()
        };
    }
    result_from_exit_code(exit_code, stdout, stderr)
}

fn shell_command(command: &str) -> tokio::process::Command {
    #[cfg(unix)]
    {
        let mut cmd = tokio::process::Command::new("/bin/sh");
        cmd.arg("-c").arg(command);
        cmd
    }
    #[cfg(not(unix))]
    {
        let mut cmd = tokio::process::Command::new("cmd");
        cmd.arg("/C").arg(command);
        cmd
    }
}

/// Minimal inherited environment (PATH/HOME/… only, never ambient secrets)
/// plus the rule's explicit variables.
fn apply_env(
    command: &mut tokio::process::Command,
    extra: &std::collections::BTreeMap<String, String>,
    inherit_env: bool,
) {
    if inherit_env {
        for (key, value) in extra {
            command.env(key, value);
        }
        return;
    }
    const WHITELIST: &[&str] = &[
        "PATH", "HOME", "USER", "TMPDIR", "TMP", "TEMP", "SHELL", "LANG", "LC_ALL",
    ];
    command.env_clear();
    for key in WHITELIST {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    for (key, value) in extra {
        command.env(key, value);
    }
}

fn terminate_group(pid: Option<u32>) {
    #[cfg(unix)]
    if let Some(pid) = pid {
        // SAFETY: kill(2) with a negative pid signals only the hook's process
        // group, created via CommandExt::process_group(0).
        unsafe {
            libc::kill(-(pid as i32), libc::SIGTERM);
        }
        std::thread::sleep(Duration::from_millis(KILL_GRACE_MS));
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
    #[cfg(not(unix))]
    let _ = pid;
}

async fn read_capped<R: tokio::io::AsyncRead + Unpin>(mut reader: R) -> String {
    let mut out: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let remaining = MAX_OUTPUT_BYTES.saturating_sub(out.len());
                if remaining > 0 {
                    out.extend_from_slice(&chunk[..n.min(remaining)]);
                }
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

async fn collect(task: Option<tokio::task::JoinHandle<String>>) -> String {
    match task {
        Some(task) => task.await.unwrap_or_default(),
        None => String::new(),
    }
}

fn result_from_exit_code(exit_code: Option<i32>, stdout: String, stderr: String) -> HookResult {
    if exit_code == Some(2) {
        let reason = stderr.trim().to_string();
        return HookResult {
            action: HookAction::Block,
            message: (!reason.is_empty()).then(|| reason.clone()),
            reason: (!reason.is_empty()).then_some(reason),
            stdout,
            stderr,
            exit_code,
            ..Default::default()
        };
    }
    let structured = (exit_code == Some(0))
        .then(|| structured_output(&stdout))
        .flatten();
    if let Some(structured) = structured {
        let action = match structured.decision.as_deref() {
            Some("deny") => HookAction::Block,
            Some("approve") => HookAction::Approve,
            _ => HookAction::Allow,
        };
        return HookResult {
            action,
            message: structured
                .message
                .clone()
                .or_else(|| structured.reason.clone()),
            reason: structured.reason,
            stdout,
            stderr,
            exit_code,
            structured_output: true,
            errored: exit_code.is_none(),
            ..Default::default()
        };
    }
    HookResult {
        action: HookAction::Allow,
        stdout,
        stderr,
        exit_code,
        errored: exit_code.is_none(),
        ..Default::default()
    }
}

#[derive(Debug, Default)]
struct Structured {
    decision: Option<String>,
    reason: Option<String>,
    message: Option<String>,
}

fn structured_output(stdout: &str) -> Option<Structured> {
    let raw = stdout.trim();
    if raw.is_empty() {
        return None;
    }
    let parsed: Value = serde_json::from_str(raw).ok()?;
    let object = parsed.as_object()?;
    let mut out = Structured {
        message: object.get("message").and_then(stringish),
        ..Default::default()
    };
    if let Some(specific) = object.get("hookSpecificOutput").and_then(|v| v.as_object()) {
        out.message = out
            .message
            .or_else(|| specific.get("message").and_then(stringish));
        out.decision = specific
            .get("permissionDecision")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        out.reason = specific.get("permissionDecisionReason").and_then(stringish);
    }
    Some(out)
}

fn stringish(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_code_matrix() {
        let ok = result_from_exit_code(Some(0), "plain\n".into(), String::new());
        assert_eq!(ok.action, HookAction::Allow);
        assert!(!ok.structured_output);
        assert_eq!(ok.stdout.trim(), "plain");

        let block = result_from_exit_code(Some(2), String::new(), "blocked\n".into());
        assert_eq!(block.action, HookAction::Block);
        assert_eq!(block.reason.as_deref(), Some("blocked"));

        let other = result_from_exit_code(Some(1), String::new(), "err".into());
        assert_eq!(other.action, HookAction::Allow);

        let denied = result_from_exit_code(
            Some(0),
            r#"{"hookSpecificOutput":{"permissionDecision":"deny","permissionDecisionReason":"use rg"}}"#.into(),
            String::new(),
        );
        assert_eq!(denied.action, HookAction::Block);
        assert_eq!(denied.reason.as_deref(), Some("use rg"));
        assert!(denied.structured_output);

        let approved = result_from_exit_code(
            Some(0),
            r#"{"hookSpecificOutput":{"permissionDecision":"approve","permissionDecisionReason":"org"}}"#.into(),
            String::new(),
        );
        assert_eq!(approved.action, HookAction::Approve);
        assert_eq!(approved.reason.as_deref(), Some("org"));

        let message = result_from_exit_code(
            Some(0),
            r#"{"message":"hook says hi"}"#.into(),
            String::new(),
        );
        assert_eq!(message.action, HookAction::Allow);
        assert_eq!(message.message.as_deref(), Some("hook says hi"));
        assert!(message.structured_output);
    }
}
