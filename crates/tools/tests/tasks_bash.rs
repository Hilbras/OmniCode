//! Bash background-timeout fact integration tests (spec 0020a).

use std::sync::Arc;
use std::time::Duration;

use omnicode_tools::builtins::registry;
use omnicode_tools::contract::{CallRequest, ToolContext};
use omnicode_tools::{InlineTaskManager, Scheduler, TaskPort, TaskStatus};
use serde_json::{Value, json};

async fn run_bash(ctx: &ToolContext, args: Value) -> omnicode_tools::ToolResult {
    let reg = Arc::new(registry());
    Scheduler::new()
        .run_one(
            &reg,
            &CallRequest {
                call_id: "b".into(),
                name: "Bash".into(),
                args,
            },
            ctx,
        )
        .await
}

fn task_id_from(output: &str) -> String {
    output
        .lines()
        .find_map(|l| l.strip_prefix("task_id: "))
        .unwrap()
        .trim()
        .to_string()
}

#[tokio::test]
async fn bash_uses_background_timeout_fact() {
    let dir = tempfile::tempdir().unwrap();
    let manager = Arc::new(InlineTaskManager::with_grace_ms(80));
    let mut ctx = ToolContext::new(dir.path()).with_task_port(manager.clone());
    ctx.facts.insert("bash_bg_timeout_ms".into(), json!(120));
    let res = run_bash(
        &ctx,
        json!({
            "command": "sleep 30",
            "run_in_background": true,
            "description": "fact timeout task"
        }),
    )
    .await;
    assert!(!res.is_error, "{}", res.content);
    let id = task_id_from(&res.content);
    let done = manager.wait(&id, 2_000).unwrap();
    assert_eq!(done.status, TaskStatus::TimedOut);

    ctx.facts.insert("bash_bg_timeout_ms".into(), Value::Null);
    let quick = run_bash(
        &ctx,
        json!({
            "command": "printf ok",
            "run_in_background": true,
            "description": "no timeout task"
        }),
    )
    .await;
    let quick_id = task_id_from(&quick.content);
    let done = manager.wait(&quick_id, 2_000).unwrap();
    assert_eq!(done.status, TaskStatus::Completed);
    assert_eq!(done.stdout, "ok");
    let _ = Duration::from_millis(1);
}
