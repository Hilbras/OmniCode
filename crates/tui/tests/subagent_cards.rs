//! Subagent card projection/replay tests (spec 0019d).

use omnicode_sdk::events::SdkEvent;
use omnicode_tui::state::AppState;
use omnicode_tui::transcript::SubagentStatus;
use omnicode_tui::{App, TranscriptKind};

fn event(kind: &str, payload: serde_json::Value) -> SdkEvent {
    SdkEvent {
        seq: 1,
        kind: kind.into(),
        ts: 0,
        session_id: "s-1".into(),
        agent_id: "main".into(),
        payload,
        hash: String::new(),
    }
}

fn app() -> App {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    // Leak the temp dir so the app outlives it (test process short-lived).
    std::mem::forget(dir);
    App::new(AppState::load(home, work))
}

fn render(app: &mut App) -> String {
    app.render_lines(100, 30)
        .iter()
        .map(|line| {
            let mut text = String::new();
            for span in &line.spans {
                text.push_str(&span.content);
            }
            text.push('\n');
            text
        })
        .collect()
}

#[test]
fn projection_groups_cards_and_updates_background_completion() {
    let mut app = app();
    app.project_event_for_test(&event(
        "agent_spawned",
        serde_json::json!({
            "agent_id": "agent-1", "subagent_type": "coder", "description": "implement feature",
            "role": "orchestrator", "depth": 1, "resumed": false
        }),
    ));
    app.project_event_for_test(&event(
        "agent_spawned",
        serde_json::json!({
            "agent_id": "agent-2", "subagent_type": "explore", "description": "scan repo",
            "role": "leaf", "depth": 1, "resumed": false
        }),
    ));
    assert_eq!(app.transcript.len(), 2);
    let lines = render(&mut app);
    assert!(lines.contains("Running 2 agents (2 running)"), "{lines}");
    assert!(lines.contains("coder · implement feature"), "{lines}");
    assert!(lines.contains("explore · scan repo"), "{lines}");
    assert!(lines.contains("Still working…"), "{lines}");
    assert!(!lines.contains("Subagents ("), "{lines}");

    app.project_event_for_test(&event(
        "agent_completed",
        serde_json::json!({
            "agent_id": "agent-1", "subagent_type": "coder", "description": "implement feature",
            "result_preview": "feature implemented", "stopped": false
        }),
    ));
    app.project_event_for_test(&event(
        "agent_failed",
        serde_json::json!({
            "agent_id": "agent-2", "subagent_type": "explore", "description": "scan repo",
            "error": "model error"
        }),
    ));
    assert_eq!(app.transcript.len(), 2, "completions update existing cards");
    let card1 = match &app.transcript[0].kind {
        TranscriptKind::Subagent(card) => card,
        other => panic!("expected subagent card, got {other:?}"),
    };
    assert_eq!(card1.status, SubagentStatus::Completed);
    assert_eq!(card1.summary, "feature implemented");
    let card2 = match &app.transcript[1].kind {
        TranscriptKind::Subagent(card) => card,
        other => panic!("expected subagent card, got {other:?}"),
    };
    assert_eq!(card2.status, SubagentStatus::Failed);
    assert_eq!(card2.summary, "model error");
    let lines = render(&mut app);
    assert!(lines.contains("2 agents finished"), "{lines}");
    assert!(lines.contains("✓ Completed"), "{lines}");
    assert!(lines.contains("✗ Failed"), "{lines}");
    assert!(lines.contains("Error: model error"), "{lines}");
}

#[test]
fn replay_projects_subagent_cards_and_stopped_status() {
    let events = vec![
        event(
            "agent_spawned",
            serde_json::json!({
                "agent_id": "agent-1", "subagent_type": "coder", "description": "work",
                "role": "orchestrator", "depth": 1
            }),
        ),
        event(
            "agent_completed",
            serde_json::json!({
                "agent_id": "agent-1", "subagent_type": "coder", "description": "work",
                "result_preview": "partial text", "stopped": true
            }),
        ),
    ];
    let replayed = omnicode_tui::pages::sessions_replay::replay_for_test(&events);
    assert_eq!(replayed.len(), 1);
    match &replayed[0].0 {
        TranscriptKind::Subagent(card) => {
            assert_eq!(card.agent_id, "agent-1");
            assert_eq!(card.subagent_type, "coder");
            assert_eq!(card.role, "orchestrator");
            assert_eq!(card.depth, 1);
            assert_eq!(card.status, SubagentStatus::Stopped);
            assert_eq!(card.summary, "partial text");
        }
        other => panic!("expected subagent card, got {other:?}"),
    }
}
