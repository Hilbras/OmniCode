//! SDK external-hooks integration tests (spec 0024a): UserPromptSubmit,
//! PreToolUse/PostToolUse, session lifecycle and turn events.

mod hooks_support;

use hooks_support::{mock_provider, sse_text, sse_tool_call, temp_home, write_config};
use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn user_prompt_submit_block_skips_model_call_and_records_decision() {
    let (_dir, home, work) = temp_home();
    unsafe { std::env::set_var("OMNICODE_SDK_HOOKS_KEY_A", "sk-local") };
    let (base, bodies) = mock_provider(vec![sse_text("should not be called")]).await;
    let hooks = r#"
[[hooks]]
event = "UserPromptSubmit"
matcher = "forbidden"
command = "printf 'blocked by policy' >&2; exit 2"
timeout = 5
"#;
    write_config(&home, &base, hooks, "OMNICODE_SDK_HOOKS_KEY_A");
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("hook block").unwrap();
    let turn = handle.prompt("forbidden request").unwrap();
    assert!(
        bodies.lock().unwrap().is_empty(),
        "blocked prompt must not call the model"
    );
    let decisions: Vec<_> = turn
        .events
        .iter()
        .filter(|e| e.kind == "hook_decision")
        .collect();
    assert_eq!(decisions.len(), 1, "{:?}", turn.events);
    assert_eq!(decisions[0].payload["event"], "UserPromptSubmit");
    assert_eq!(decisions[0].payload["action"], "block");
    assert_eq!(decisions[0].payload["reason"], "blocked by policy");
    let reminders: Vec<_> = turn
        .events
        .iter()
        .filter(|e| e.kind == "reminder_injected")
        .collect();
    assert_eq!(reminders.len(), 1, "{:?}", turn.events);
    assert_eq!(reminders[0].payload["source"], "hook_result");
    assert!(
        reminders[0].payload["text"]
            .as_str()
            .unwrap()
            .contains("<hook_result hook_event=\"UserPromptSubmit\">\nblocked by policy")
    );
    // Only the prompt and the hook events were recorded.
    assert!(
        !turn.events.iter().any(|e| e.kind == "assistant_message"),
        "{:?}",
        turn.events
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn user_prompt_submit_context_is_injected_and_model_runs() {
    let (_dir, home, work) = temp_home();
    unsafe { std::env::set_var("OMNICODE_SDK_HOOKS_KEY_B", "sk-local") };
    let (base, bodies) = mock_provider(vec![sse_text("answer")]).await;
    let hooks = r#"
[[hooks]]
event = "UserPromptSubmit"
matcher = "hello"
command = "printf 'branch: main'"
timeout = 5
"#;
    write_config(&home, &base, hooks, "OMNICODE_SDK_HOOKS_KEY_B");
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("hook context").unwrap();
    let turn = handle.prompt("hello there").unwrap();
    assert_eq!(bodies.lock().unwrap().len(), 1, "model must run");
    let reminders: Vec<_> = turn
        .events
        .iter()
        .filter(|e| {
            e.kind == "reminder_injected" && e.payload["source"] == "user_prompt_submit_hook"
        })
        .collect();
    assert_eq!(reminders.len(), 1, "{:?}", turn.events);
    assert!(
        reminders[0].payload["text"]
            .as_str()
            .unwrap()
            .contains("<hook_result hook_event=\"UserPromptSubmit\">\nbranch: main")
    );
    assert!(turn.events.iter().any(|e| e.kind == "assistant_message"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pre_tool_use_block_and_post_tool_use_failure_through_sdk() {
    let (_dir, home, work) = temp_home();
    unsafe { std::env::set_var("OMNICODE_SDK_HOOKS_KEY_C", "sk-local") };
    let marker = work.join("marker");
    let (base, _bodies) = mock_provider(vec![
        sse_tool_call(
            "b1",
            "Bash",
            serde_json::json!({"command": format!("touch {}", marker.display())}),
        ),
        sse_text("done"),
    ])
    .await;
    let hooks = format!(
        r#"
[[hooks]]
event = "PreToolUse"
matcher = "Bash"
command = "printf 'blocked by hook' >&2; exit 2"
timeout = 5

[[hooks]]
event = "PostToolUseFailure"
matcher = "Bash"
command = "printf 'failure seen' >> {}"
timeout = 5
"#,
        work.join("failure.log").display()
    );
    write_config(&home, &base, &hooks, "OMNICODE_SDK_HOOKS_KEY_C");
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("hook tool").unwrap();
    let turn = handle.prompt("run tool").unwrap();
    assert!(!marker.exists(), "blocked command must not run");
    assert!(
        turn.events.iter().any(|e| e.kind == "tool_result"
            && e.payload["is_error"] == true
            && e.payload["output"] == "blocked by hook"),
        "{:?}",
        turn.events
    );
    assert!(
        turn.events.iter().any(|e| e.kind == "hook_decision"
            && e.payload["event"] == "PreToolUse"
            && e.payload["action"] == "block"),
        "{:?}",
        turn.events
    );
    assert!(
        turn.events
            .iter()
            .any(|e| e.kind == "hook_decision" && e.payload["event"] == "PostToolUseFailure"),
        "{:?}",
        turn.events
    );
    let log = std::fs::read_to_string(work.join("failure.log")).unwrap_or_default();
    assert!(log.contains("failure seen"), "log={log:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn session_start_resume_turn_started_and_session_end_hooks() {
    let (_dir, home, work) = temp_home();
    unsafe { std::env::set_var("OMNICODE_SDK_HOOKS_KEY_D", "sk-local") };
    let (base, _bodies) = mock_provider(vec![sse_text("ok")]).await;
    let log = work.join("hooks.log");
    let hooks = format!(
        r#"
[[hooks]]
event = "SessionStart"
matcher = "startup"
command = "printf 'start\\n' >> {log}"
timeout = 5

[[hooks]]
event = "SessionStart"
matcher = "resume"
command = "printf 'resume\\n' >> {log}"
timeout = 5

[[hooks]]
event = "TurnStarted"
matcher = "user"
command = "printf 'turn\\n' >> {log}"
timeout = 5

[[hooks]]
event = "SessionEnd"
matcher = "exit"
command = "printf 'end\\n' >> {log}"
timeout = 5
"#,
        log = log.display()
    );
    write_config(&home, &base, &hooks, "OMNICODE_SDK_HOOKS_KEY_D");
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("hook lifecycle").unwrap();
    let turn = handle.prompt("hi").unwrap();
    assert!(
        turn.events
            .iter()
            .any(|e| e.kind == "hook_decision" && e.payload["event"] == "TurnStarted"),
        "{:?}",
        turn.events
    );
    handle.end_session().unwrap();
    let _resumed = harness.get_session(&handle.id()).unwrap();
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(text.contains("start"), "log={text:?}");
    assert!(text.contains("turn"), "log={text:?}");
    assert!(text.contains("end"), "log={text:?}");
    assert!(text.contains("resume"), "log={text:?}");
}
