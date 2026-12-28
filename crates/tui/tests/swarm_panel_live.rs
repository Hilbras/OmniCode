//! Live-agent-loop swarm panel tests: terminal result rows and streamed
//! tool-call arguments.

use omnicode_sdk::events::SdkEvent;
use omnicode_tui::App;
use omnicode_tui::keys::key_enter;
use omnicode_tui::state::AppState;

fn ev(seq: u64, kind: &str, payload: serde_json::Value) -> SdkEvent {
    SdkEvent {
        seq,
        kind: kind.into(),
        ts: 0,
        session_id: "s".into(),
        agent_id: "main".into(),
        payload,
        hash: String::new(),
    }
}

fn app_with(events: &[SdkEvent]) -> App {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let mut app = App::new(AppState::load(home, work));
    app.handle_key(&key_enter());
    for (kind, text) in omnicode_tui::pages::sessions_replay::replay_for_test(events) {
        app.add_transcript(kind, text);
    }
    app
}

fn screen(app: &App, width: u16) -> String {
    app.render_lines(width, 44)
        .iter()
        .map(|line| {
            let mut out = String::new();
            for span in &line.spans {
                out.push_str(&span.content);
            }
            out.push('\n');
            out
        })
        .collect()
}

#[test]
fn result_and_terminal_rows_use_old_compact_and_complete_labels() {
    let events = vec![
        ev(
            1,
            "tool_call",
            serde_json::json!({
                "calls": [{
                    "id": "call_swarm",
                    "name": "AgentSwarm",
                    "args": {
                        "description": "Review files",
                        "prompt_template": "Review {{item}}",
                        "items": ["src/a.ts", "src/b.ts", "src/c.ts"]
                    }
                }]
            }),
        ),
        ev(
            2,
            "tool_result",
            serde_json::json!({
                "call_id": "call_swarm",
                "name": "AgentSwarm",
                "is_error": false,
                "output": "<agent_swarm_result>\n<summary>completed: 1, failed: 1, aborted: 1</summary>\n<subagent item=\"src/a.ts\" outcome=\"completed\">  Done   well  </subagent>\n<subagent item=\"src/b.ts\" outcome=\"failed\">Timed out</subagent>\n<subagent item=\"src/c.ts\" outcome=\"aborted\">x</subagent>\n</agent_swarm_result>"
            }),
        ),
    ];
    let app = app_with(&events);
    let rendered = screen(&app, 100);
    // Completed + failed + cancelled rows: result parser applies by tag order.
    assert!(rendered.contains("✓ Done well"), "{rendered}");
    assert!(rendered.contains("✗ Timed out"), "{rendered}");
    assert!(rendered.contains("⊘ Cancelled."), "{rendered}");
    assert!(rendered.contains("Aborted."), "{rendered}");
}

#[test]
fn streamed_arguments_show_prompting_then_tool_call_marks_queued() {
    let mut app = app_with(&[]);
    app.now_ms = 0;
    app.project_ephemeral_for_test(&ev(
        0,
        "tool_call_delta",
        serde_json::json!({
            "id": "call_stream",
            "name": "AgentSwarm",
            "arguments_part": "{\"description\":\"Review files\",\"prompt_template\":\"Review every changed TypeScript file and summarize regressions carefully befor"
        }),
    ));
    let rendered = screen(&app, 100);
    assert!(
        rendered.contains("Agent Swarm ─ Review files"),
        "{rendered}"
    );
    let prompt_line = rendered
        .lines()
        .find(|line| line.contains("Prompting…"))
        .expect("prompting line");
    assert!(
        prompt_line.contains("Review every changed"),
        "{prompt_line}"
    );
    assert!(!rendered.contains("001 "), "{rendered}");

    app.project_ephemeral_for_test(&ev(
        0,
        "tool_call_delta",
        serde_json::json!({
            "id": "call_stream",
            "name": "AgentSwarm",
            "arguments_part": "e reporting\",\"items\":[\"src/a.ts\",\"src/b"
        }),
    ));
    let rendered = screen(&app, 100);
    assert!(rendered.contains("001 src/a.ts"), "{rendered}");
    assert!(rendered.contains("002 src/b"), "{rendered}");
    assert!(rendered.contains("Orchestrating…"), "{rendered}");

    app.project_event_for_test(&ev(
        1,
        "tool_call",
        serde_json::json!({
            "calls": [{
                "id": "call_stream",
                "name": "AgentSwarm",
                "args": {
                    "description": "Review files",
                    "prompt_template": "Review {{item}}",
                    "items": ["src/a.ts", "src/b.ts"]
                }
            }]
        }),
    ));
    let rendered = screen(&app, 100);
    assert_eq!(
        rendered.matches("Agent Swarm ─ Review files").count(),
        1,
        "{rendered}"
    );
    assert!(rendered.contains("001 Queued…"), "{rendered}");
    assert!(rendered.contains("002 Queued…"), "{rendered}");
    assert!(rendered.contains("Working…"), "{rendered}");
}
