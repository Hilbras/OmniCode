//! WaitFor steer/dedupe tests (spec 0020b).

mod tasks_common;

use std::sync::Arc;

use omnicode_tools::contract::ToolContext;
use omnicode_tools::{InlineTaskManager, TaskKind, TaskPort, TaskSpec, TaskStatus};
use serde_json::json;
use tasks_common::*;

#[tokio::test]
async fn wait_for_ends_early_on_steer_signal() {
    let dir = tempfile::tempdir().unwrap();
    let manager = Arc::new(InlineTaskManager::with_grace_ms(80));
    let spec = TaskSpec {
        program: "/bin/bash".into(),
        args: vec!["-c".into(), "sleep 30".into()],
        cwd: dir.path().to_path_buf(),
        description: "steer target".into(),
        timeout_ms: None,
        on_update: None,
        done_tx: None,
        kind: TaskKind::Process,
        owner_turn: None,
        output_path: None,
        detached: true,
        sandbox_launch: None,
        env: None,
        keep_alive: None,
    };
    let id = manager.start(spec).unwrap();
    let signal = Arc::new(tokio::sync::Notify::new());
    let ctx = ToolContext::new(dir.path())
        .with_task_port(manager.clone())
        .with_steer_signal(signal.clone());
    let tool = tool("WaitFor");
    let wait_ctx = ctx.clone();
    let task = tokio::spawn(async move { tool.execute(json!({"timeout": 5}), &wait_ctx).await });
    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    signal.notify_one();
    let result = tokio::time::timeout(std::time::Duration::from_secs(2), task)
        .await
        .expect("wait should end on steer")
        .unwrap();
    assert!(!result.is_error, "{}", result.content);
    assert!(
        result.content.contains("wait_status: interrupted"),
        "{}",
        result.content
    );
    assert!(
        result.content.contains("reason: steer"),
        "{}",
        result.content
    );
    assert!(
        manager
            .snapshot(&id)
            .is_some_and(|s| s.status == TaskStatus::Running)
    );
    manager.stop_with_reason(&id, Some("cleanup"));
}

#[tokio::test]
async fn wait_for_marks_completed_tasks_reported() {
    let done = snap("task-5", TaskStatus::Completed, "done", None);
    let port = FakeTaskPort::with(vec![done.clone()]);
    port.set_wait_result(vec![done]);
    let ctx = ctx_with(port.clone());
    let result = tool("WaitFor")
        .execute(json!({"timeout": 1, "task_id": "task-5"}), &ctx)
        .await;
    assert!(!result.is_error, "{}", result.content);
    assert!(
        port.reported
            .lock()
            .unwrap()
            .iter()
            .any(|id| id == "task-5"),
        "WaitFor should mark reported"
    );
}
