//! End-to-end live single Agent turn: the dedicated old-style card is created
//! from live lifecycle events, child deltas fill its window, and no generic
//! Agent tool card is rendered beside it.

mod common;

use std::time::Duration;

use common::{app_with, screen, serve, sse, type_line, wait_until};
use omnicode_tui::TranscriptKind;
use omnicode_tui::keys::key_enter;

#[test]
fn live_agent_turn_renders_single_subagent_card_without_duplicate_tool_card() {
    let env_name = "OMNICODE_TUI_AGENT_LIVE_KEY";
    unsafe { std::env::set_var(env_name, "sk-test") };
    let args = serde_json::json!({
        "description": "Inspect project files",
        "prompt": "inspect the project",
        "run_in_background": false
    })
    .to_string();
    let parent_call = sse(&[
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_agent","function":{"name":"Agent","arguments":args}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":8,"completion_tokens":4}}),
    ]);
    let child = sse(&[
        serde_json::json!({"choices":[{"delta":{"content":"child reply"},"finish_reason":"stop"}],"usage":{"prompt_tokens":4,"completion_tokens":3}}),
    ]);
    let parent_final = sse(&[
        serde_json::json!({"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}],"usage":{"prompt_tokens":12,"completion_tokens":2}}),
    ]);
    let base = serve(vec![parent_call, child, parent_final]);
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_with(dir.path(), &base, "yolo", env_name);
    type_line(&mut app, "delegate");
    app.handle_key(&key_enter());
    let done = wait_until(&mut app, Duration::from_secs(10), |a| !a.is_turn_active());
    assert!(done, "turn did not finish: {:?}", app.transcript);

    let cards: Vec<_> = app
        .transcript
        .iter()
        .filter_map(|item| match &item.kind {
            TranscriptKind::Subagent(card) => Some(card),
            _ => None,
        })
        .collect();
    assert_eq!(cards.len(), 1, "{:?}", app.transcript);
    assert_eq!(cards[0].subagent_type, "coder");
    assert_eq!(cards[0].activity_text, "child reply");
    assert_eq!(cards[0].summary, "child reply");
    assert_eq!(cards[0].model.as_deref(), Some("test-model"));
    assert_eq!(cards[0].effort.as_deref(), Some("medium"));
    assert!(
        !app.transcript
            .iter()
            .any(|item| matches!(&item.kind, TranscriptKind::Tool(card) if card.name == "Agent")),
        "no generic Agent tool card: {:?}",
        app.transcript
    );
    let rendered = screen(&app);
    assert!(
        rendered.contains("Coder Agent Completed (Inspect project files)"),
        "{rendered}"
    );
    assert!(
        rendered.contains("test-model · medium · 0 tools"),
        "{rendered}"
    );
    assert!(rendered.contains("│ child reply"), "{rendered}");
}
