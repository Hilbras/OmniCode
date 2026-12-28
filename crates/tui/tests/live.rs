//! TUI live-turn tests: streaming updates, interactive approval, cancel and
//! animation state against a local mock OpenAI-compatible SSE server.

mod common;

use std::time::Duration;

use common::{app_with, screen, serve, sse, type_line, wait_until};
use omnicode_tui::keys::{key_ctrl, key_enter, key_up};
use omnicode_tui::motion::{ActivityMode, SpinnerStyle};
use omnicode_tui::state::AppState;

#[test]
fn live_turn_streams_deltas_shows_activity_and_finishes() {
    let env_name = "OMNICODE_TUI_LIVE_KEY_1";
    unsafe { std::env::set_var(env_name, "sk-test") };
    let step = sse(&[
        serde_json::json!({"choices":[{"delta":{"reasoning_content":"pondering"}}]}),
        serde_json::json!({"choices":[{"delta":{"content":"Hello "}}]}),
        serde_json::json!({"choices":[{"delta":{"content":"world"},"finish_reason":"stop"}],"usage":{"prompt_tokens":3,"completion_tokens":2}}),
    ]);
    let base = serve(vec![step]);
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_with(dir.path(), &base, "auto", env_name);
    type_line(&mut app, "hi");
    app.handle_key(&key_enter());
    assert!(app.is_turn_active(), "turn should start asynchronously");
    assert_eq!(app.activity, ActivityMode::Waiting);

    // Activity pane renders a moon spinner + working tip while waiting.
    app.tick(0);
    let waiting = screen(&app);
    assert!(
        waiting.contains("Tip:"),
        "activity pane should show a working tip: {waiting}"
    );
    assert!(
        omnicode_tui::motion::MOON_FRAMES
            .iter()
            .any(|f| waiting.contains(f)),
        "moon spinner frame expected: {waiting}"
    );

    let done = wait_until(&mut app, Duration::from_secs(5), |a| !a.is_turn_active());
    assert!(done, "turn did not finish: {:?}", app.transcript);
    let lines = screen(&app);
    assert!(lines.contains("Hello world"), "{lines}");
    assert!(lines.contains("pondering"), "{lines}");
    assert_eq!(app.activity, ActivityMode::Hidden);
}

#[test]
fn live_turn_approval_page_allows_bash_and_continues() {
    let env_name = "OMNICODE_TUI_LIVE_KEY_2";
    unsafe { std::env::set_var(env_name, "sk-test") };
    let step1 = sse(&[
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"Bash","arguments":"{\"command\":\"printf tui-approved\"}"}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":4,"completion_tokens":2}}),
    ]);
    let step2 = sse(&[
        serde_json::json!({"choices":[{"delta":{"content":"Command approved and ran."},"finish_reason":"stop"}],"usage":{"prompt_tokens":6,"completion_tokens":3}}),
    ]);
    let base = serve(vec![step1, step2]);
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_with(dir.path(), &base, "auto", env_name);
    type_line(&mut app, "run printf");
    app.handle_key(&key_enter());

    let asked = wait_until(&mut app, Duration::from_secs(5), |a| {
        a.pending_approval.is_some()
    });
    assert!(asked, "approval page never appeared: {:?}", app.transcript);
    let lines = screen(&app);
    assert!(lines.contains("Run this command?"), "{lines}");
    assert!(lines.contains("Approve once"), "{lines}");
    assert!(lines.contains("Approve for this session"), "{lines}");
    assert!(lines.contains("Reject with feedback"), "{lines}");
    assert!(lines.contains("printf tui-approved"), "{lines}");

    // Default selection is Reject (index 2); Up twice → Approve once.
    app.handle_key(&key_up());
    app.handle_key(&key_up());
    app.handle_key(&key_enter());
    assert!(app.pending_approval.is_none());
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Approved once"))
    );

    let done = wait_until(&mut app, Duration::from_secs(5), |a| !a.is_turn_active());
    assert!(done, "turn did not finish: {:?}", app.transcript);
    let lines = screen(&app);
    assert!(lines.contains("tui-approved"), "{lines}");
    assert!(lines.contains("Command approved and ran."), "{lines}");
}

#[test]
fn live_turn_ctrl_c_cancels_running_command() {
    let env_name = "OMNICODE_TUI_LIVE_KEY_3";
    unsafe { std::env::set_var(env_name, "sk-test") };
    let step1 = sse(&[
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_slow","function":{"name":"Bash","arguments":"{\"command\":\"sleep 10\"}"}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":4,"completion_tokens":2}}),
    ]);
    let base = serve(vec![step1]);
    let dir = tempfile::tempdir().unwrap();
    // yolo = Never Ask, so Bash starts immediately without an approval prompt.
    let mut app = app_with(dir.path(), &base, "yolo", env_name);
    type_line(&mut app, "sleep");
    app.handle_key(&key_enter());

    // Wait until the tool call is running (activity becomes Tool).
    let running = wait_until(&mut app, Duration::from_secs(5), |a| {
        a.activity == ActivityMode::Tool
    });
    assert!(running, "tool never started: {:?}", app.transcript);
    let lines = screen(&app);
    assert!(
        lines.contains("Working")
            || omnicode_tui::motion::MOON_FRAMES
                .iter()
                .any(|f| lines.contains(f)),
        "activity pane should be visible: {lines}"
    );

    // Ctrl+C cancels the active turn immediately.
    app.handle_key(&key_ctrl('c'));
    assert!(!app.is_turn_active(), "turn should be cleared on cancel");
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Turn cancelled.")),
        "{:?}",
        app.transcript
    );
    assert!(
        !app.exit,
        "Ctrl+C while running cancels, it should not exit"
    );
}

#[test]
fn spinner_and_footer_tip_animate_over_time() {
    let palette = omnicode_tui::theme::Palette::dark();
    // Activity pane: braille frame advances every 80 ms.
    let a =
        omnicode_tui::motion::activity_lines(ActivityMode::Thinking, Some("tip"), 0, &palette, 80);
    let b =
        omnicode_tui::motion::activity_lines(ActivityMode::Thinking, Some("tip"), 80, &palette, 80);
    let text = |lines: &[ratatui::text::Line<'static>]| {
        lines
            .iter()
            .flat_map(|l| l.spans.iter())
            .map(|s| s.content.clone())
            .collect::<String>()
    };
    assert!(text(&a).contains(SpinnerStyle::Braille.frames()[0]));
    assert!(text(&b).contains(SpinnerStyle::Braille.frames()[1]));
    assert!(text(&a).contains("Working…"));
    // Footer tip differs at t=0 vs t=10s.
    let state = AppState::load(
        std::path::PathBuf::from("/tmp/nonexistent-omnicode-home"),
        std::path::PathBuf::from("/tmp/nonexistent-omnicode-cwd"),
    );
    let footer_text = |now_ms: u64| -> String {
        omnicode_tui::chrome::footer_lines_at(&state, 220, &palette, now_ms)
            .iter()
            .flat_map(|l| l.spans.iter())
            .map(|s| s.content.clone())
            .collect()
    };
    let f0 = footer_text(0);
    let f1 = footer_text(10_000);
    assert_ne!(f0, f1, "footer tip should rotate every 10 s");
}

#[test]
fn live_tool_cards_transition_from_running_to_finished() {
    let env_name = "OMNICODE_TUI_LIVE_KEY_CARD";
    unsafe { std::env::set_var(env_name, "sk-test") };
    let step1 = sse(&[
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_card","function":{"name":"Bash","arguments":"{\"command\":\"printf card-ok\"}"}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":4,"completion_tokens":2}}),
    ]);
    let step2 = sse(&[
        serde_json::json!({"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}],"usage":{"prompt_tokens":6,"completion_tokens":1}}),
    ]);
    let base = serve(vec![step1, step2]);
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_with(dir.path(), &base, "yolo", env_name);
    type_line(&mut app, "run card");
    app.handle_key(&key_enter());
    let done = wait_until(&mut app, Duration::from_secs(5), |a| !a.is_turn_active());
    assert!(done, "turn did not finish: {:?}", app.transcript);
    let lines = screen(&app);
    assert!(lines.contains("Ran a command"), "{lines}");
    assert!(
        lines.contains("card-ok") || lines.contains("exit_code"),
        "{lines}"
    );
}
