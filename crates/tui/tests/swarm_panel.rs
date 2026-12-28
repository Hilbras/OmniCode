//! Live `Agent Swarm` progress panel projection + render tests.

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
    app.handle_key(&key_enter()); // trust gate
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
fn swarm_panel_projects_tool_call_and_updates_members() {
    let events = vec![
        ev(
            1,
            "tool_call",
            serde_json::json!({
                "calls": [{
                    "id": "call_swarm",
                    "name": "AgentSwarm",
                    "args": {
                        "description": "Review changed files",
                        "prompt_template": "Review {{item}}",
                        "items": ["src/a.ts", "src/b.ts"],
                        "subagent_type": "explore"
                    }
                }]
            }),
        ),
        ev(
            2,
            "swarm_started",
            serde_json::json!({
                "tool_call_id": "call_swarm",
                "description": "Review changed files",
                "subagent_type": "explore",
                "total": 2,
                "members": [
                    {"index": 1, "kind": "spawn", "item": "src/a.ts", "state": "queued"},
                    {"index": 2, "kind": "spawn", "item": "src/b.ts", "state": "queued"}
                ]
            }),
        ),
        ev(
            3,
            "agent_spawned",
            serde_json::json!({
                "agent_id": "agent-1",
                "subagent_type": "explore",
                "description": "Review changed files #1 (explore)",
                "parent_tool_call_id": "call_swarm",
                "swarm_index": 1,
                "swarm_item": "src/a.ts",
                "model": {"provider": "local", "model": "k2-cheap", "effort": "medium"}
            }),
        ),
        ev(
            4,
            "agent_completed",
            serde_json::json!({
                "agent_id": "agent-1",
                "subagent_type": "explore",
                "result_preview": "Imports are stable."
            }),
        ),
        ev(
            5,
            "swarm_item",
            serde_json::json!({
                "tool_call_id": "call_swarm",
                "index": 2,
                "item": "src/b.ts",
                "agent_id": "agent-2",
                "state": "failed",
                "error": "Agent timed out"
            }),
        ),
        ev(
            6,
            "swarm_completed",
            serde_json::json!({
                "tool_call_id": "call_swarm",
                "completed": 1,
                "failed": 1,
                "aborted": 0,
                "total": 2
            }),
        ),
        ev(
            7,
            "tool_result",
            serde_json::json!({
                "call_id": "call_swarm",
                "name": "AgentSwarm",
                "is_error": false,
                "output": "<agent_swarm_result>\n<summary>completed: 1, failed: 1</summary>\n<subagent agent_id=\"agent-1\" item=\"src/a.ts\" outcome=\"completed\">Imports are stable.</subagent>\n<subagent agent_id=\"agent-2\" item=\"src/b.ts\" outcome=\"failed\">Agent timed out</subagent>\n</agent_swarm_result>"
            }),
        ),
    ];
    let app = app_with(&events);
    let rendered = screen(&app, 100);
    assert!(
        rendered.contains("Agent Swarm ─ Review changed files"),
        "{rendered}"
    );
    assert!(rendered.contains("k2-cheap · medium"), "{rendered}");
    assert!(rendered.contains("Completed."), "{rendered}");
    assert!(rendered.contains("✓ Imports are stable."), "{rendered}");
    assert!(rendered.contains("✗ Agent timed out"), "{rendered}");
    // Swarm children stay inside the panel instead of becoming separate cards.
    assert!(!rendered.contains("Subagents ("), "{rendered}");
    // Tool card for AgentSwarm is replaced by the panel.
    assert!(!rendered.contains("Using AgentSwarm"), "{rendered}");
}

#[test]
fn swarm_panel_tool_call_only_shows_queued_rows_and_working_status() {
    let events = vec![ev(
        1,
        "tool_call",
        serde_json::json!({
            "calls": [{
                "id": "call_swarm",
                "name": "AgentSwarm",
                "args": {
                    "description": "Review files",
                    "prompt_template": "Review {{item}}",
                    "items": ["src/a.ts", "src/b.ts"]
                }
            }]
        }),
    )];
    let app = app_with(&events);
    let rendered = screen(&app, 100);
    assert!(
        rendered.contains("Agent Swarm ─ Review files"),
        "{rendered}"
    );
    assert!(rendered.contains("001 Queued…"), "{rendered}");
    assert!(rendered.contains("002 Queued…"), "{rendered}");
    assert!(rendered.contains("Working…"), "{rendered}");
}

#[test]
fn swarm_panel_handles_error_result_and_marks_active_members_aborted() {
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
                        "items": ["src/a.ts", "src/b.ts"]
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
                "is_error": true,
                "output": "Aborted by the user"
            }),
        ),
    ];
    let app = app_with(&events);
    let rendered = screen(&app, 100);
    assert!(rendered.contains("Aborted."), "{rendered}");
    assert!(rendered.contains("⊘ Aborted."), "{rendered}");
}

#[test]
fn child_deltas_and_tool_ticks_update_running_cell_and_spinner_moves() {
    let events = vec![
        ev(
            1,
            "tool_call",
            serde_json::json!({
                "calls": [{
                    "id": "call_swarm",
                    "name": "AgentSwarm",
                    "args": {
                        "description": "Review changed files",
                        "prompt_template": "Review {{item}}",
                        "items": ["src/a.ts", "src/b.ts"]
                    }
                }]
            }),
        ),
        ev(
            2,
            "agent_spawned",
            serde_json::json!({
                "agent_id": "agent-1",
                "parent_tool_call_id": "call_swarm",
                "swarm_index": 1,
                "swarm_item": "src/a.ts",
                "model": {"provider": "local", "model": "k2-cheap", "effort": "medium"}
            }),
        ),
    ];
    let mut app = app_with(&events);
    app.now_ms = 0;
    app.project_ephemeral_for_test(&ev(
        0,
        "child_event",
        serde_json::json!({
            "agent_id": "agent-1",
            "kind": "tool_call",
            "payload": {"calls": [{"id": "c1", "name": "Read"}]}
        }),
    ));
    app.project_ephemeral_for_test(&ev(
        0,
        "child_event",
        serde_json::json!({
            "agent_id": "agent-1",
            "kind": "assistant_delta",
            "payload": {"text": "Inspecting src/a.ts"}
        }),
    ));
    // turn_step must not clear the latest model line (old panel ignores it).
    app.project_ephemeral_for_test(&ev(
        0,
        "child_event",
        serde_json::json!({
            "agent_id": "agent-1",
            "kind": "turn_step",
            "payload": {"step": 2}
        }),
    ));
    app.activity = omnicode_tui::motion::ActivityMode::Tool;
    let rendered = screen(&app, 100);
    assert!(rendered.contains(" 001 ["), "{rendered}");
    assert!(rendered.contains("Inspecting src/a.ts"), "{rendered}");
    assert!(rendered.contains("k2-cheap · medium"), "{rendered}");
    // Active swarm moves the moon spinner into the status line.
    assert!(rendered.contains("🌑 Working…"), "{rendered}");
    assert!(!rendered.contains("  Working…\n  ━"), "{rendered}");

    // Two tool ticks => braille bar has 2 dots (⣄ instead of empty ⣀).
    app.project_ephemeral_for_test(&ev(
        0,
        "child_event",
        serde_json::json!({
            "agent_id": "agent-1",
            "kind": "tool_call",
            "payload": {"calls": [{"id": "c2", "name": "Grep"}]}
        }),
    ));
    let rendered = screen(&app, 100);
    assert!(rendered.contains("⣄"), "{rendered}");
}
