//! Bash parity tests (spec 0021c): timeouts, stdin EOF, cwd, auto-background,
//! SIGTERM→grace→SIGKILL process-group kill, background timeout, live updates.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use omnicode_tools::contract::{CallRequest, ToolContext, ToolUpdate, UpdateKind};
use omnicode_tools::{InlineTaskManager, Registry, Scheduler, TaskPort, TaskStatus, builtins};
use serde_json::{Value, json};

fn registry() -> Arc<Registry> {
    Arc::new(builtins::registry())
}

async fn bash(
    sched: &Scheduler,
    registry: &Arc<Registry>,
    ctx: &ToolContext,
    args: Value,
) -> omnicode_tools::ToolResult {
    sched
        .run_one(
            registry,
            &CallRequest {
                call_id: "b".into(),
                name: "Bash".into(),
                args,
            },
            ctx,
        )
        .await
}

fn task_id(output: &str) -> String {
    output
        .lines()
        .find_map(|line| line.strip_prefix("task_id: "))
        .expect("task_id line")
        .trim()
        .to_string()
}

fn pid_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn wait_gone(pid: u32) -> bool {
    for _ in 0..40 {
        if !pid_alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[tokio::test]
async fn bash_basic_stdin_cwd_and_timeout_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let sched = Scheduler::new();
    let registry = registry();
    let ctx = ToolContext::new(dir.path());

    let ok = bash(&sched, &registry, &ctx, json!({"command": "printf hi"})).await;
    assert!(!ok.is_error, "{}", ok.content);
    assert!(ok.content.contains("exit_code: 0"), "{}", ok.content);
    assert!(
        ok.content.contains("stdout:") && ok.content.contains("hi"),
        "{}",
        ok.content
    );

    let failed = bash(
        &sched,
        &registry,
        &ctx,
        json!({"command": "printf bad >&2; exit 3"}),
    )
    .await;
    assert!(failed.is_error, "{}", failed.content);
    assert!(
        failed.content.contains("exit_code: 3"),
        "{}",
        failed.content
    );
    assert!(failed.content.contains("stderr:") && failed.content.contains("bad"));

    // stdin is closed at EOF: `cat` exits immediately instead of hanging.
    let started = Instant::now();
    let stdin = bash(
        &sched,
        &registry,
        &ctx,
        json!({"command": "cat", "timeout": 5000}),
    )
    .await;
    assert!(!stdin.is_error, "{}", stdin.content);
    assert!(stdin.content.contains("exit_code: 0"), "{}", stdin.content);
    assert!(started.elapsed() < Duration::from_secs(4));

    std::fs::create_dir_all(dir.path().join("sub")).unwrap();
    let cwd = bash(
        &sched,
        &registry,
        &ctx,
        json!({"command": "pwd", "cwd": "sub"}),
    )
    .await;
    assert!(!cwd.is_error, "{}", cwd.content);
    assert!(
        cwd.content
            .contains(&dir.path().join("sub").to_string_lossy().to_string()),
        "{}",
        cwd.content
    );
    let bad_cwd = bash(
        &sched,
        &registry,
        &ctx,
        json!({"command": "pwd", "cwd": "nope"}),
    )
    .await;
    assert!(
        bad_cwd.is_error && bad_cwd.content.contains("not a directory"),
        "{}",
        bad_cwd.content
    );

    for (args, needle) in [
        (json!({"command": "echo x", "timeout": 0}), "positive"),
        (
            json!({"command": "echo x", "timeout": 400_000}),
            "<= 300000",
        ),
        (
            json!({"command": "echo x", "timeout_ms": 400_000}),
            "<= 300000",
        ),
        (
            json!({"command": "echo x", "run_in_background": true}),
            "description is required",
        ),
        (json!({"command": "   "}), "empty"),
    ] {
        let res = bash(&sched, &registry, &ctx, args).await;
        assert!(
            res.is_error && res.content.contains(needle),
            "{}",
            res.content
        );
    }
    let desc = registry.resolve("Bash").unwrap().meta.description.clone();
    assert!(desc.contains("Git Bash"), "{desc}");
}

#[tokio::test]
async fn foreground_timeout_auto_backgrounds_and_keeps_task_id() {
    let dir = tempfile::tempdir().unwrap();
    let manager = Arc::new(InlineTaskManager::with_grace_ms(100));
    let ctx = ToolContext::new(dir.path()).with_task_port(manager.clone());
    let sched = Scheduler::new();
    let registry = registry();

    let started = Instant::now();
    let res = bash(
        &sched,
        &registry,
        &ctx,
        json!({"command": "printf start; sleep 0.8; printf done", "timeout": 120}),
    )
    .await;
    let elapsed = started.elapsed();
    assert!(!res.is_error, "{}", res.content);
    assert!(res.content.contains("task_id: task-1"), "{}", res.content);
    assert!(res.content.contains("status: running"), "{}", res.content);
    assert!(
        res.content.contains("The task now runs in the background"),
        "{}",
        res.content
    );
    assert!(
        res.content.contains("foreground_output:"),
        "{}",
        res.content
    );
    assert!(res.content.contains("start"), "{}", res.content);
    assert!(
        elapsed < Duration::from_millis(700),
        "returned too late: {elapsed:?}"
    );
    let id = task_id(&res.content);
    assert_eq!(manager.snapshot(&id).unwrap().status, TaskStatus::Running);

    let finished = manager.wait(&id, 3_000).unwrap();
    assert_eq!(finished.status, TaskStatus::Completed);
    assert_eq!(finished.stdout, "startdone");
}

#[tokio::test]
async fn foreground_timeout_kills_process_group_with_sigkill_after_grace() {
    let dir = tempfile::tempdir().unwrap();
    let manager = Arc::new(InlineTaskManager::with_grace_ms(200));
    let mut ctx = ToolContext::new(dir.path()).with_task_port(manager.clone());
    ctx.facts
        .insert("bash_auto_background".into(), json!(false));
    let pidfile = dir.path().join("child.pid");
    let command = format!(
        "trap '' TERM; sleep 30 & echo $! > {}; wait",
        pidfile.display()
    );
    let sched = Scheduler::new();
    let registry = registry();
    let started = Instant::now();
    let res = bash(
        &sched,
        &registry,
        &ctx,
        json!({"command": command, "timeout": 120}),
    )
    .await;
    let elapsed = started.elapsed();
    assert!(res.is_error, "{}", res.content);
    assert!(
        res.content.contains("Command killed by timeout (120ms)"),
        "{}",
        res.content
    );
    assert!(
        elapsed >= Duration::from_millis(200),
        "SIGKILL escalation did not wait for grace: {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(5),
        "kill took too long: {elapsed:?}"
    );
    let child_pid: u32 = std::fs::read_to_string(&pidfile)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(
        wait_gone(child_pid),
        "grandchild process {child_pid} survived"
    );
    let tasks = manager.list();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].status, TaskStatus::Killed);
    assert_eq!(tasks[0].task_id, "task-1");
}

#[tokio::test]
async fn background_task_timeout_and_disable_timeout() {
    let dir = tempfile::tempdir().unwrap();
    let manager = Arc::new(InlineTaskManager::with_grace_ms(100));
    let ctx = ToolContext::new(dir.path()).with_task_port(manager.clone());
    let sched = Scheduler::new();
    let registry = registry();

    let res = bash(
        &sched,
        &registry,
        &ctx,
        json!({
            "command": "sleep 30",
            "run_in_background": true,
            "description": "sleeper",
            "timeout": 200
        }),
    )
    .await;
    assert!(!res.is_error, "{}", res.content);
    let id = task_id(&res.content);
    let pid = manager.snapshot(&id).unwrap().pid;
    let done = manager.wait(&id, 3_000).unwrap();
    assert_eq!(done.status, TaskStatus::TimedOut);
    assert!(
        wait_gone(pid),
        "timed-out background process {pid} survived"
    );

    let quick = bash(
        &sched,
        &registry,
        &ctx,
        json!({
            "command": "printf bg",
            "run_in_background": true,
            "description": "quick",
            "disable_timeout": true
        }),
    )
    .await;
    assert!(!quick.is_error, "{}", quick.content);
    let quick_id = task_id(&quick.content);
    let quick_done = manager.wait(&quick_id, 2_000).unwrap();
    assert_eq!(quick_done.status, TaskStatus::Completed);
    assert_eq!(quick_done.stdout, "bg");
}

#[tokio::test]
async fn live_stdout_stderr_updates_reach_tool_card_callback() {
    let dir = tempfile::tempdir().unwrap();
    let updates: Arc<Mutex<Vec<ToolUpdate>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = updates.clone();
    let mut ctx = ToolContext::new(dir.path());
    ctx.on_update = Some(Arc::new(move |_call_id, update| {
        sink.lock().unwrap().push(update);
    }));
    let sched = Scheduler::new();
    let registry = registry();
    let res = bash(
        &sched,
        &registry,
        &ctx,
        json!({
            "command": "printf 'one\\n'; sleep 0.05; printf 'two\\n'; printf 'errline\\n' >&2",
            "timeout": 3000
        }),
    )
    .await;
    assert!(!res.is_error, "{}", res.content);
    assert!(
        res.content.contains("one") && res.content.contains("two"),
        "{}",
        res.content
    );
    assert!(res.content.contains("errline"), "{}", res.content);
    let updates = updates.lock().unwrap();
    let stdout: String = updates
        .iter()
        .filter(|u| u.kind == UpdateKind::Stdout)
        .map(|u| u.text.as_str())
        .collect();
    let stderr: String = updates
        .iter()
        .filter(|u| u.kind == UpdateKind::Stderr)
        .map(|u| u.text.as_str())
        .collect();
    assert!(stdout.contains("one"), "{stdout:?}");
    assert!(stdout.contains("two"), "{stdout:?}");
    assert!(stderr.contains("errline"), "{stderr:?}");
}
