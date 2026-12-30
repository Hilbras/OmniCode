//! Synthetic task completion notifications and WaitFor dedupe (spec 0020b).

use std::sync::Arc;

use omnicode_sdk::Harness;
use omnicode_sdk::task_runtime::{deliver_task_notifications, session_task_manager};
use omnicode_sdk::tools::{TaskKind, TaskPort, TaskSpec};

fn shell_task(command: &str) -> TaskSpec {
    TaskSpec {
        program: "/bin/bash".into(),
        args: vec!["-c".into(), command.into()],
        cwd: std::env::temp_dir(),
        description: "notify task".into(),
        timeout_ms: None,
        on_update: None,
        done_tx: None,
        kind: TaskKind::Process,
        owner_turn: Some(1),
        output_path: None,
        detached: true,
        sandbox_launch: None,
        env: None,
        keep_alive: None,
    }
}

#[test]
fn terminal_task_notification_is_delivered_once_and_injected_as_synthetic_user_message() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let harness = Harness::open(&home).unwrap();
    let handle = harness.create_session("notify").unwrap();
    let config = omnicode_config::Config::default();
    let manager = session_task_manager(&handle, &config);
    let id = manager.start(shell_task("printf notified-output")).unwrap();
    let done = manager.wait(&id, 3_000).unwrap();
    assert!(done.status.is_terminal());
    let delivered = deliver_task_notifications(&handle, &manager);
    assert_eq!(delivered.len(), 1);
    let event = &delivered[0];
    assert_eq!(event.kind, "prompt_submitted");
    assert_eq!(event.payload["synthetic"], true);
    assert_eq!(event.payload["source"], "task");
    assert_eq!(event.payload["task_id"], "task-1");
    assert_eq!(event.payload["status"], "completed");
    let text = event.payload["text"].as_str().unwrap();
    assert!(text.contains("<notification"), "{text}");
    assert!(text.contains("task_id: task-1"), "{text}");
    assert!(text.contains("status: completed"), "{text}");
    assert!(text.contains("output_path: "), "{text}");
    assert!(text.contains("notified-output"), "{text}");
    // Delivered flag suppresses repeats.
    assert!(deliver_task_notifications(&handle, &manager).is_empty());
    // The synthetic prompt is a durable user row for the next model turn.
    let history = omnicode_sdk::runtime::history_from_events(&handle.events().unwrap());
    let history_text = serde_json::to_string(&history).unwrap();
    assert!(history_text.contains("task_id: task-1"), "{history_text}");
}

#[tokio::test]
async fn wait_for_report_suppresses_completion_notification() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let harness = Harness::open(&home).unwrap();
    let handle = harness.create_session("wait-dedupe").unwrap();
    let config = omnicode_config::Config::default();
    let manager = session_task_manager(&handle, &config);
    let id = manager.start(shell_task("printf wait-output")).unwrap();
    let _ = manager.wait(&id, 3_000);
    let registry = Arc::new(omnicode_sdk::tools::builtins::registry());
    let ctx = omnicode_sdk::tools::ToolContext::new(dir.path()).with_task_port(manager.clone());
    let result = omnicode_sdk::tools::Scheduler::new()
        .run_one(
            &registry,
            &omnicode_sdk::tools::contract::CallRequest {
                call_id: "w".into(),
                name: "WaitFor".into(),
                args: serde_json::json!({"timeout": 1, "task_id": id}),
            },
            &ctx,
        )
        .await;
    assert!(!result.is_error, "{}", result.content);
    assert!(
        result.content.contains("wait_status: completed"),
        "{}",
        result.content
    );
    assert!(result.content.contains("wait-output"), "{}", result.content);
    // WaitFor reported the result: no duplicate synthetic notification.
    assert!(deliver_task_notifications(&handle, &manager).is_empty());
    let events = handle.events().unwrap();
    assert!(
        !events
            .iter()
            .any(|e| e.kind == "prompt_submitted" && e.payload["synthetic"] == true)
    );
}
