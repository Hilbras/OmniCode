//! SDK external-hooks lifecycle tests (spec 0024a): compaction and task hooks.

mod hooks_support;

use hooks_support::{mock_provider, sse_text, temp_home, write_config};
use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::tools::TaskPort;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pre_and_post_compact_hooks_fire_around_manual_compaction() {
    let (_dir, home, work) = temp_home();
    unsafe { std::env::set_var("OMNICODE_SDK_HOOKS_KEY_E", "sk-local") };
    let log = work.join("compact.log");
    let (base, _bodies) = mock_provider(vec![
        sse_text("hello answer"),
        sse_text("## Objective\n- keep going\n\n## Work State\n### Active\n- tests"),
    ])
    .await;
    let hooks = format!(
        r#"
[[hooks]]
event = "PreCompact"
matcher = "manual"
command = "printf 'pre\\n' >> {log}"
timeout = 5

[[hooks]]
event = "PostCompact"
matcher = "manual"
command = "printf 'post\\n' >> {log}"
timeout = 5
"#,
        log = log.display()
    );
    write_config(&home, &base, &hooks, "OMNICODE_SDK_HOOKS_KEY_E");
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("hook compact").unwrap();
    handle.prompt("hello").unwrap();
    handle.compact().unwrap();
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(text.contains("pre"), "log={text:?}");
    assert!(text.contains("post"), "log={text:?}");
    let events = handle.events().unwrap();
    let kinds: Vec<&str> = events
        .iter()
        .filter(|e| e.kind == "hook_decision")
        .filter_map(|e| e.payload["event"].as_str())
        .collect();
    assert!(kinds.contains(&"PreCompact"), "{kinds:?}");
    assert!(kinds.contains(&"PostCompact"), "{kinds:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn task_started_and_notification_hooks_fire_from_task_sink() {
    let (_dir, home, work) = temp_home();
    unsafe { std::env::set_var("OMNICODE_SDK_HOOKS_KEY_F", "sk-local") };
    let log = work.join("task.log");
    let (base, _bodies) = mock_provider(vec![]).await;
    let hooks = format!(
        r#"
[[hooks]]
event = "TaskStarted"
matcher = "process"
command = "printf 'started\\n' >> {log}"
timeout = 5

[[hooks]]
event = "Notification"
matcher = "task.completed"
command = "printf 'notified\\n' >> {log}"
timeout = 5
"#,
        log = log.display()
    );
    write_config(&home, &base, &hooks, "OMNICODE_SDK_HOOKS_KEY_F");
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("hook task").unwrap();
    let config = omnicode_config::read_file(&home.join("config.toml"))
        .unwrap()
        .unwrap();
    let manager = omnicode_sdk::task_runtime::session_task_manager(&handle, &config);
    let id = manager
        .start(omnicode_sdk::tools::TaskSpec {
            program: "/bin/bash".into(),
            args: vec!["-c".into(), "printf done".into()],
            cwd: work.clone(),
            description: "hook task".into(),
            timeout_ms: None,
            on_update: None,
            done_tx: None,
            kind: omnicode_sdk::tools::TaskKind::Process,
            owner_turn: Some(1),
            output_path: None,
            detached: true,
            sandbox_launch: None,
            env: None,
            keep_alive: None,
        })
        .unwrap();
    let _ = manager.wait(&id, 3_000);
    // Give the notification sink a moment (it runs synchronously in the
    // process completion thread).
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        if text.contains("started") && text.contains("notified") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(text.contains("started"), "log={text:?}");
    assert!(text.contains("notified"), "log={text:?}");
    let _ = handle;
}
