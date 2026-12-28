//! TUI live queue/steer tests against a local mock provider.

mod common;

use std::time::Duration;

use common::{app_with, screen, serve, sse, type_line, wait_until};
use omnicode_tui::keys::key_enter;
use omnicode_tui::motion::ActivityMode;

#[test]
fn queued_message_while_turn_runs_drains_after_turn_ends() {
    let env_name = "OMNICODE_TUI_LIVE_KEY_Q";
    unsafe { std::env::set_var(env_name, "sk-test") };
    let step1 = sse(&[
        serde_json::json!({"choices":[{"delta":{"content":"first reply"},"finish_reason":"stop"}],"usage":{"prompt_tokens":3,"completion_tokens":2}}),
    ]);
    let step2 = sse(&[
        serde_json::json!({"choices":[{"delta":{"content":"second reply"},"finish_reason":"stop"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    ]);
    let base = serve(vec![step1, step2]);
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_with(dir.path(), &base, "yolo", env_name);
    type_line(&mut app, "first prompt");
    app.handle_key(&key_enter());
    // While the first turn runs, submit a second prompt → it queues.
    type_line(&mut app, "second prompt");
    app.handle_key(&key_enter());
    let queued_screen = screen(&app);
    if app.is_turn_active() {
        assert!(
            queued_screen.contains("queued") || queued_screen.contains("↑ to edit"),
            "{queued_screen}"
        );
    }
    // Wait until both turns finished and the queue drained.
    let done = wait_until(&mut app, Duration::from_secs(8), |a| {
        !a.is_turn_active() && a.queued_messages.is_empty()
    });
    assert!(done, "queued message never drained: {:?}", app.transcript);
    let lines = screen(&app);
    assert!(lines.contains("first reply"), "{lines}");
    assert!(lines.contains("second reply"), "{lines}");
    let user_lines: Vec<&str> = app
        .transcript
        .iter()
        .filter(|t| t.kind == omnicode_tui::TranscriptKind::User)
        .map(|t| t.text.as_str())
        .collect();
    assert_eq!(user_lines, vec!["first prompt", "second prompt"]);
}

#[test]
fn ctrl_s_steers_queue_and_draft_into_running_turn() {
    use omnicode_tui::keys::key_ctrl;
    let env_name = "OMNICODE_TUI_LIVE_KEY_STEER";
    unsafe { std::env::set_var(env_name, "sk-test") };
    // Request 1: slow tool call (bash sleep 1) so the turn is still running.
    let step1 = sse(&[
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_slow","function":{"name":"Bash","arguments":"{\"command\":\"sleep 1\"}"}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":4,"completion_tokens":2}}),
    ]);
    // Request 2 (after the steer): the model sees the steered text.
    let step2 = sse(&[
        serde_json::json!({"choices":[{"delta":{"content":"steered reply"},"finish_reason":"stop"}],"usage":{"prompt_tokens":6,"completion_tokens":2}}),
    ]);
    let base = serve(vec![step1, step2]);
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_with(dir.path(), &base, "yolo", env_name);
    type_line(&mut app, "start");
    app.handle_key(&key_enter());
    let running = wait_until(&mut app, Duration::from_secs(5), |a| {
        a.activity == ActivityMode::Tool
    });
    assert!(running, "tool never started: {:?}", app.transcript);
    // Queue a message and type a draft, then Ctrl-S.
    type_line(&mut app, "queued steer");
    app.handle_key(&key_enter());
    type_line(&mut app, "draft steer");
    app.handle_key(&key_ctrl('s'));
    assert!(app.queued_messages.is_empty(), "queue should be steered");
    assert!(app.draft.is_empty(), "draft should be steered and cleared");
    let done = wait_until(&mut app, Duration::from_secs(8), |a| !a.is_turn_active());
    assert!(done, "turn did not finish: {:?}", app.transcript);
    let lines = screen(&app);
    assert!(lines.contains("steered reply"), "{lines}");
    let has_steer_events = app
        .transcript
        .iter()
        .any(|t| t.kind == omnicode_tui::TranscriptKind::User && t.text == "queued steer");
    assert!(
        has_steer_events,
        "steered message should appear in transcript: {:?}",
        app.transcript
    );
}
