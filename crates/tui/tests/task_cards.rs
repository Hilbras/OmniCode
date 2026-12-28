//! Task completion card projection/replay tests (spec 0020b).

use omnicode_sdk::events::SdkEvent;
use omnicode_tui::state::AppState;
use omnicode_tui::{App, TranscriptKind};

fn event(seq: u64, kind: &str, payload: serde_json::Value) -> SdkEvent {
    SdkEvent {
        seq,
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
fn completion_event_projects_task_card_with_preview() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("task-1.log");
    std::fs::write(&log, "compile ok\nall green\n").unwrap();
    let mut app = app();
    app.project_event_for_test(&event(
        2,
        "task_completed",
        serde_json::json!({
            "task_id": "task-1",
            "kind": "process",
            "status": "completed",
            "exit_code": 0,
            "description": "build project",
            "output_path": log.display().to_string()
        }),
    ));
    assert_eq!(app.transcript.len(), 1);
    match &app.transcript[0].kind {
        TranscriptKind::Task(card) => {
            assert_eq!(card.task_id, "task-1");
            assert_eq!(card.status, "completed");
            assert_eq!(card.exit_code, Some(0));
            assert!(card.preview.contains("compile ok"));
        }
        other => panic!("expected task card, got {other:?}"),
    }
    let lines = render(&mut app);
    assert!(lines.contains("task-1 process"), "{lines}");
    assert!(lines.contains("completed (exit 0)"), "{lines}");
    assert!(lines.contains("build project"), "{lines}");
    assert!(lines.contains("compile ok"), "{lines}");
}

#[test]
fn replay_shows_task_cards_and_skips_synthetic_task_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("task-2.log");
    std::fs::write(&log, "failed output\n").unwrap();
    let events = vec![
        event(
            1,
            "task_created",
            serde_json::json!({"task_id": "task-2", "kind": "process", "status": "running", "description": "run tests"}),
        ),
        event(
            2,
            "task_completed",
            serde_json::json!({
                "task_id": "task-2",
                "kind": "process",
                "status": "failed",
                "exit_code": 1,
                "description": "run tests",
                "output_path": log.display().to_string()
            }),
        ),
        event(
            3,
            "prompt_submitted",
            serde_json::json!({
                "text": "<notification task_id=\"task-2\">",
                "synthetic": true,
                "source": "task"
            }),
        ),
    ];
    let replayed = omnicode_tui::pages::sessions_replay::replay_for_test(&events);
    assert_eq!(replayed.len(), 1, "synthetic prompt hidden; card shown");
    match &replayed[0].0 {
        TranscriptKind::Task(card) => {
            assert_eq!(card.task_id, "task-2");
            assert_eq!(card.status, "failed");
            assert_eq!(card.exit_code, Some(1));
            assert!(card.preview.contains("failed output"));
        }
        other => panic!("expected task card, got {other:?}"),
    }
}
