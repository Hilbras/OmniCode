//! Background task tool tests (spec 0020a/b).

mod tasks_common;

use tasks_common::*;

use omnicode_tools::TaskStatus;
use omnicode_tools::builtins::registry;
use serde_json::json;

#[tokio::test]
async fn task_list_filters_limits_and_formats() {
    let port = FakeTaskPort::with(vec![
        snap("task-1", TaskStatus::Running, "sleeper", None),
        snap("task-2", TaskStatus::Completed, "quick", None),
        snap("task-3", TaskStatus::Failed, "bad", None),
    ]);
    let ctx = ctx_with(port);
    let default = tool("TaskList").execute(json!({}), &ctx).await;
    assert!(!default.is_error, "{}", default.content);
    let text = as_text(&default);
    assert!(text.starts_with("active_background_tasks: 1"), "{text}");
    assert!(text.contains("task_id: task-1"), "{text}");
    assert!(!text.contains("task-2"), "{text}");
    assert!(text.contains("Wall time: "), "{text}");
    assert!(text.contains("status: running"), "{text}");
    assert!(text.contains("kind: process"), "{text}");
    assert!(text.contains("description: sleeper"), "{text}");
    assert!(text.contains("command: echo task-1"), "{text}");
    assert_eq!(default.metadata.as_ref().unwrap()["tasks"], 1);

    let all = tool("TaskList")
        .execute(json!({"active_only": false, "limit": 2}), &ctx)
        .await;
    let text = as_text(&all);
    assert!(text.starts_with("background_tasks: 2"), "{text}");
    assert!(text.contains("task-1") && text.contains("task-2") && !text.contains("task-3"));

    let empty_port = FakeTaskPort::with(vec![]);
    let empty = tool("TaskList")
        .execute(json!({}), &ctx_with(empty_port))
        .await;
    assert!(
        as_text(&empty).contains("No background tasks found."),
        "{}",
        empty.content
    );
    for limit in [0, 101, -1] {
        let bad = tool("TaskList")
            .execute(json!({"limit": limit}), &ctx)
            .await;
        assert!(bad.is_error);
        assert!(bad.content.contains("between 1 and 100"), "{}", bad.content);
    }
}

#[tokio::test]
async fn task_output_preview_newest_32kb_and_hints() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("task-1.log");
    let mut content = "A".repeat(40_000);
    content.push_str("TAILEND");
    std::fs::write(&log, &content).unwrap();
    let path = log.display().to_string();
    let port = FakeTaskPort::with(vec![snap(
        "task-1",
        TaskStatus::Completed,
        "big output",
        Some(path.clone()),
    )]);
    let ctx = ctx_with(port);
    let result = tool("TaskOutput")
        .execute(json!({"task_id": "task-1"}), &ctx)
        .await;
    assert!(!result.is_error, "{}", result.content);
    let text = as_text(&result);
    assert!(text.contains("retrieval_status: success"), "{text}");
    assert!(text.contains("output_path: "), "{text}");
    assert!(
        text.contains(&format!("[Truncated. Full output: {path}]")),
        "{text}"
    );
    assert!(text.contains("[output]"), "{text}");
    assert!(text.trim_end().ends_with("TAILEND"), "{text}");
    let preview = text.split("[output]\n").nth(1).unwrap();
    assert!(
        preview.len() <= 32 * 1024 + 16,
        "preview too big: {}",
        preview.len()
    );
    assert_eq!(result.metadata.as_ref().unwrap()["output_path"], path);

    // Small file shows complete-output hint and no truncation.
    let small = dir.path().join("small.log");
    std::fs::write(&small, "hello log").unwrap();
    let port2 = FakeTaskPort::with(vec![snap(
        "task-2",
        TaskStatus::Completed,
        "small",
        Some(small.display().to_string()),
    )]);
    let small_res = tool("TaskOutput")
        .execute(json!({"task_id": "task-2"}), &ctx_with(port2))
        .await;
    let text = as_text(&small_res);
    assert!(
        text.contains("preview above is the complete output"),
        "{text}"
    );
    assert!(text.contains("hello log"), "{text}");

    // Fallback to captured streams when no output path.
    let mut stream_snap = snap("task-3", TaskStatus::Running, "stream", None);
    stream_snap.stdout = "stdout text".into();
    stream_snap.stderr = "stderr text".into();
    let port3 = FakeTaskPort::with(vec![stream_snap]);
    let stream_res = tool("TaskOutput")
        .execute(json!({"task_id": "task-3"}), &ctx_with(port3))
        .await;
    let text = as_text(&stream_res);
    assert!(text.contains("retrieval_status: not_ready"), "{text}");
    assert!(
        text.contains("stdout text") && text.contains("stderr text"),
        "{text}"
    );

    let missing = tool("TaskOutput").execute(json!({}), &ctx).await;
    assert!(missing.is_error && missing.content.contains("missing 'task_id'"));
    let unknown = tool("TaskOutput")
        .execute(json!({"task_id": "nope"}), &ctx)
        .await;
    assert!(unknown.is_error);
    assert_eq!(unknown.content, "Task not found: nope");
}

#[tokio::test]
async fn task_stop_running_and_terminal_safe() {
    let port = FakeTaskPort::with(vec![
        snap("task-1", TaskStatus::Running, "sleeper", None),
        snap("task-2", TaskStatus::Completed, "done", None),
    ]);
    let ctx = ctx_with(port.clone());
    let stopped = tool("TaskStop")
        .execute(
            json!({"task_id": "task-1", "reason": "no longer needed"}),
            &ctx,
        )
        .await;
    assert!(!stopped.is_error, "{}", stopped.content);
    let text = as_text(&stopped);
    assert!(text.contains("task_id: task-1"), "{text}");
    assert!(text.contains("status: stopped"), "{text}");
    assert!(text.contains("reason: no longer needed"), "{text}");
    assert!(text.contains("Wall time: "), "{text}");
    assert_eq!(
        port.stop_reasons.lock().unwrap().as_slice(),
        &[("task-1".to_string(), Some("no longer needed".to_string()))]
    );

    let terminal = tool("TaskStop")
        .execute(json!({"task_id": "task-2"}), &ctx)
        .await;
    assert!(!terminal.is_error);
    let text = as_text(&terminal);
    assert!(text.contains("status: completed"), "{text}");
    assert!(
        text.contains("reason: Task already in terminal state"),
        "{text}"
    );
    assert_eq!(port.stop_reasons.lock().unwrap().len(), 1);

    let unknown = tool("TaskStop")
        .execute(json!({"task_id": "nope"}), &ctx)
        .await;
    assert!(unknown.is_error);
    assert_eq!(unknown.content, "Task not found: nope");
    let missing = tool("TaskStop").execute(json!({}), &ctx).await;
    assert!(missing.is_error);
}

#[tokio::test]
async fn wait_for_timeout_is_not_error_and_completed_includes_output() {
    let port = FakeTaskPort::with(vec![snap("task-1", TaskStatus::Running, "sleeper", None)]);
    let ctx = ctx_with(port.clone());
    // Nothing running -> immediate no_tasks.
    let idle_port = FakeTaskPort::with(vec![snap("done", TaskStatus::Completed, "d", None)]);
    let idle = tool("WaitFor")
        .execute(json!({"timeout": 5}), &ctx_with(idle_port.clone()))
        .await;
    assert!(!idle.is_error, "{}", idle.content);
    assert!(
        idle.content.contains("wait_status: no_tasks"),
        "{}",
        idle.content
    );
    assert!(idle_port.wait_calls.lock().unwrap().is_empty());

    // Timeout returns still-running snapshots as a successful result.
    let running = snap("task-1", TaskStatus::Running, "sleeper", None);
    port.set_wait_result(vec![running.clone()]);
    let timed = tool("WaitFor").execute(json!({"timeout": 2}), &ctx).await;
    assert!(!timed.is_error, "{}", timed.content);
    let text = as_text(&timed);
    assert!(text.contains("wait_status: timed_out"), "{text}");
    assert!(text.contains("timeout is not an error"), "{text}");
    assert!(
        text.contains("[still_running]") && text.contains("task-1"),
        "{text}"
    );
    assert_eq!(port.wait_calls.lock().unwrap()[0], (2_000, None));

    // Completed task_id returns finished record + output preview.
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("task-9.log");
    std::fs::write(&log, "finished output").unwrap();
    let done = snap(
        "task-9",
        TaskStatus::Completed,
        "finished",
        Some(log.display().to_string()),
    );
    let done_port = FakeTaskPort::with(vec![done.clone()]);
    done_port.set_wait_result(vec![done]);
    let completed = tool("WaitFor")
        .execute(
            json!({"timeout": 1, "task_id": "task-9"}),
            &ctx_with(done_port),
        )
        .await;
    assert!(!completed.is_error, "{}", completed.content);
    let text = as_text(&completed);
    assert!(text.contains("wait_status: completed"), "{text}");
    assert!(text.contains("task_id: task-9"), "{text}");
    assert!(
        text.contains("[finished]") && text.contains("status: completed"),
        "{text}"
    );
    assert!(
        text.contains("[output]") && text.contains("finished output"),
        "{text}"
    );

    // Specific running task that times out.
    port.set_wait_result(vec![running]);
    let specific = tool("WaitFor")
        .execute(json!({"timeout": 1, "task_id": "task-1"}), &ctx)
        .await;
    assert!(!specific.is_error);
    assert!(as_text(&specific).contains("wait_status: timed_out"));

    // Validation matrix.
    let unknown = tool("WaitFor")
        .execute(json!({"timeout": 1, "task_id": "nope"}), &ctx)
        .await;
    assert!(unknown.is_error);
    assert_eq!(unknown.content, "Task not found: nope");
    for (args, needle) in [
        (json!({}), "missing 'timeout'"),
        (json!({"timeout": 0}), "between 1 and 90"),
        (json!({"timeout": 91}), "between 1 and 90"),
        (json!({"timeout": "fast"}), "integer"),
    ] {
        let res = tool("WaitFor").execute(args, &ctx).await;
        assert!(
            res.is_error && res.content.contains(needle),
            "{}",
            res.content
        );
    }
}

#[test]
fn task_tool_metadata_policy_flags() {
    let reg = registry();
    for name in ["TaskList", "TaskOutput", "WaitFor"] {
        let meta = &reg.resolve(name).unwrap().meta;
        assert!(meta.read_only, "{name} should be read-only");
        assert_eq!(meta.side_effect, omnicode_tools::SideEffect::None);
    }
    let stop = &reg.resolve("TaskStop").unwrap().meta;
    assert!(!stop.read_only);
    assert!(stop.destructive);
    assert_eq!(stop.side_effect, omnicode_tools::SideEffect::External);
}
