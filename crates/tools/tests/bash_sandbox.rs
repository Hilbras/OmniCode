//! Bash tool sandbox + hosts behavior: required refuses when no backend is
//! usable, auto falls back with the old `[sandbox]` note, a `hosts` amendment
//! refuses the command, and a sandboxed run cannot write outside the
//! workspace.

use std::sync::Arc;

use omnicode_sandbox::{SandboxMode, SandboxSettings};
use omnicode_tools::{CallRequest, ToolContext, builtins::registry, scheduler::Scheduler};
use serde_json::json;

fn ctx_with(dir: &std::path::Path, settings: SandboxSettings) -> ToolContext {
    ToolContext::new(dir).with_sandbox(Arc::new(settings))
}

#[tokio::test]
async fn required_mode_refuses_when_pinned_backend_is_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let r = registry();
    let sched = Scheduler::new();
    // A pin on a backend that is not wired makes the selection refuse.
    let ctx = ctx_with(
        dir.path(),
        SandboxSettings {
            mode: SandboxMode::Required,
            backend: Some("seatbelt".into()),
            network_shared: false,
            write_roots: None,
            deny_read_paths: Vec::new(),
            cgroup_limits: Default::default(),
        },
    );
    let res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "1".into(),
                name: "Bash".into(),
                args: json!({"command": "printf hi"}),
            },
            &ctx,
        )
        .await;
    assert!(res.is_error, "{}", res.content);
    assert!(
        res.content.contains("OMNICODE_SANDBOX_MODE=required"),
        "{}",
        res.content
    );
    assert!(
        res.content.contains("preferred sandbox backend seatbelt"),
        "{}",
        res.content
    );
}

#[tokio::test]
async fn auto_mode_falls_back_to_direct_with_sandbox_note() {
    let dir = tempfile::tempdir().unwrap();
    let r = registry();
    let sched = Scheduler::new();
    let ctx = ctx_with(
        dir.path(),
        SandboxSettings {
            mode: SandboxMode::Auto,
            backend: Some("seatbelt".into()),
            network_shared: false,
            write_roots: None,
            deny_read_paths: Vec::new(),
            cgroup_limits: Default::default(),
        },
    );
    let res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "1".into(),
                name: "Bash".into(),
                args: json!({"command": "printf fallback"}),
            },
            &ctx,
        )
        .await;
    assert!(!res.is_error, "{}", res.content);
    assert!(res.content.starts_with("[sandbox] "), "{}", res.content);
    assert!(res.content.contains("fallback"), "{}", res.content);
}

#[tokio::test]
async fn hosts_amendment_refuses_the_command_without_proxy_path() {
    let dir = tempfile::tempdir().unwrap();
    let r = registry();
    let sched = Scheduler::new();
    // Network-isolated sandbox cannot reach the loopback broker -> old refusal.
    let mut ctx = ctx_with(
        dir.path(),
        SandboxSettings {
            mode: SandboxMode::Auto,
            backend: None,
            network_shared: false,
            write_roots: None,
            deny_read_paths: Vec::new(),
            cgroup_limits: Default::default(),
        },
    );
    ctx.allowed_hosts = Some(vec!["api.example.com".into()]);
    let res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "1".into(),
                name: "Bash".into(),
                args: json!({"command": "printf should-not-run"}),
            },
            &ctx,
        )
        .await;
    assert!(res.is_error);
    assert!(res.content.contains("Command not run"), "{}", res.content);
    assert!(res.content.contains("api.example.com"), "{}", res.content);
    assert!(!res.content.contains("should-not-run"), "{}", res.content);
}

#[tokio::test]
async fn hosts_amendment_runs_through_broker_when_proxy_path_available() {
    let dir = tempfile::tempdir().unwrap();
    let r = registry();
    let sched = Scheduler::new();
    let mut ctx = ToolContext::new(dir.path());
    ctx.allowed_hosts = Some(vec!["api.example.com".into()]);
    let res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "1".into(),
                name: "Bash".into(),
                args: json!({"command": "printf '%s' \"$HTTPS_PROXY\""}),
            },
            &ctx,
        )
        .await;
    assert!(!res.is_error, "{}", res.content);
    assert!(
        res.content.contains("http://omnicode:") && res.content.contains("@127.0.0.1:"),
        "{}",
        res.content
    );
}

#[tokio::test]
async fn sandboxed_run_writes_inside_workspace_but_not_outside() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let outside_file = outside.path().join("escaped.txt");
    let r = registry();
    let sched = Scheduler::new();
    let ctx = ctx_with(
        dir.path(),
        SandboxSettings {
            mode: SandboxMode::Auto,
            backend: Some("bwrap".into()),
            network_shared: false,
            write_roots: None,
            deny_read_paths: Vec::new(),
            cgroup_limits: Default::default(),
        },
    );
    // Inside the workspace: the write works.
    let inside = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "1".into(),
                name: "Bash".into(),
                args: json!({"command": "touch inside.txt && echo ok"}),
            },
            &ctx,
        )
        .await;
    if inside.content.contains("OMNICODE_SANDBOX_MODE=required")
        || inside.content.starts_with("[sandbox]")
    {
        // bwrap unavailable on this host: the direct fallback still proves the
        // tool path; the sandbox boundary case is covered by the crate tests.
        return;
    }
    assert!(inside.content.contains("ok"), "{}", inside.content);
    assert!(dir.path().join("inside.txt").exists());
    // Outside the workspace: the host tempdir is not bound at all, so the
    // write cannot land there (the sandbox only sees its own /tmp tmpfs).
    let outside_res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "2".into(),
                name: "Bash".into(),
                args: json!({"command": format!("touch {}", outside_file.display())}),
            },
            &ctx,
        )
        .await;
    assert!(
        !outside_file.exists(),
        "sandboxed command must not write outside the workspace: {}",
        outside_res.content
    );
    // A read-only system bind refuses writes outright.
    let ro_res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "3".into(),
                name: "Bash".into(),
                args: json!({"command": "touch /etc/omnicode-sandbox-escape"}),
            },
            &ctx,
        )
        .await;
    assert!(
        ro_res.content.contains("Read-only file system"),
        "{}",
        ro_res.content
    );
    assert!(!std::path::Path::new("/etc/omnicode-sandbox-escape").exists());
}

#[tokio::test]
async fn sandboxed_landlock_run_writes_workspace_but_not_outside() {
    if !omnicode_sandbox::probe_landlock().available {
        eprintln!("skipping landlock Bash test: probe reports unavailable");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let outside_file = outside.path().join("escaped.txt");
    let r = registry();
    let sched = Scheduler::new();
    let ctx = ctx_with(
        dir.path(),
        SandboxSettings {
            mode: SandboxMode::Required,
            backend: Some("landlock".into()),
            network_shared: true,
            write_roots: None,
            deny_read_paths: Vec::new(),
            cgroup_limits: Default::default(),
        },
    );
    let inside = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "1".into(),
                name: "Bash".into(),
                args: json!({"command": "touch inside.txt && echo ok"}),
            },
            &ctx,
        )
        .await;
    assert!(!inside.is_error, "{}", inside.content);
    assert!(inside.content.contains("ok"), "{}", inside.content);
    assert!(dir.path().join("inside.txt").exists());

    let outside_res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "2".into(),
                name: "Bash".into(),
                args: json!({"command": format!("touch {}", outside_file.display())}),
            },
            &ctx,
        )
        .await;
    assert!(outside_res.is_error, "{}", outside_res.content);
    assert!(
        !outside_file.exists(),
        "landlock sandbox must not write outside workspace: {}",
        outside_res.content
    );

    let ro_res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "3".into(),
                name: "Bash".into(),
                args: json!({"command": "touch /etc/omnicode-sandbox-landlock-escape"}),
            },
            &ctx,
        )
        .await;
    assert!(ro_res.is_error, "{}", ro_res.content);
    assert!(!std::path::Path::new("/etc/omnicode-sandbox-landlock-escape").exists());
}

#[tokio::test]
async fn landlock_deny_read_paths_blocks_reading_secret() {
    if !omnicode_sandbox::probe_landlock().available {
        eprintln!("skipping landlock deny-read test: probe reports unavailable");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let secret = dir.path().join("secret.txt");
    std::fs::write(&secret, "TOPSECRET").unwrap();
    std::fs::write(dir.path().join("allowed.txt"), "ALLOWED").unwrap();
    let r = registry();
    let sched = Scheduler::new();
    let ctx = ctx_with(
        dir.path(),
        SandboxSettings {
            mode: SandboxMode::Required,
            backend: Some("landlock".into()),
            network_shared: true,
            write_roots: None,
            deny_read_paths: vec![secret.to_string_lossy().to_string()],
            cgroup_limits: Default::default(),
        },
    );
    let res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "1".into(),
                name: "Bash".into(),
                args: json!({"command": "cat allowed.txt && cat secret.txt"}),
            },
            &ctx,
        )
        .await;
    assert!(res.is_error, "{}", res.content);
    assert!(res.content.contains("ALLOWED"), "{}", res.content);
    assert!(res.content.contains("Permission denied"), "{}", res.content);
    assert!(!res.content.contains("TOPSECRET"), "{}", res.content);
}
