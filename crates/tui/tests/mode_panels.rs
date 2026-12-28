//! TUI mode-surface tests: Updates panel, goal queue manager, PlanBox,
//! loop confirmation, background-agent cards, BTW panel, task/activity viewer.

mod common;

use std::time::Duration;

use common::{app_with, screen, serve, sse, type_line, wait_until};
use omnicode_sdk::events::SdkEvent;
use omnicode_tui::App;
use omnicode_tui::TranscriptKind;
use omnicode_tui::app::TranscriptItem;
use omnicode_tui::keys::{key_char, key_ctrl, key_down, key_enter, key_escape, key_up};
use omnicode_tui::state::AppState;
use omnicode_tui::transcript::SubagentCard;
use serde_json::{Value, json};

fn event(kind: &str, agent_id: &str, payload: Value) -> SdkEvent {
    SdkEvent {
        seq: 1,
        kind: kind.to_string(),
        ts: 1,
        session_id: "s-1".to_string(),
        agent_id: agent_id.to_string(),
        payload,
        hash: String::new(),
    }
}

fn local_app(dir: &std::path::Path) -> App {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let mut app = App::new(AppState::load(home, work));
    app.handle_key(&key_enter());
    assert!(app.state.trusted);
    app
}

fn render(app: &App) -> String {
    app.render_lines(100, 36)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect()
}

#[test]
fn updates_panel_collects_main_and_child_updates_and_keys_focus() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = local_app(dir.path());
    // A child subagent card so the Updates channel gets its profile label.
    let card = SubagentCard::from_spawn_payload(&json!({
        "agent_id": "a-2",
        "subagent_type": "explore",
        "description": "map files"
    }))
    .unwrap();
    app.transcript.push(TranscriptItem {
        kind: TranscriptKind::Subagent(card),
        text: String::new(),
    });
    app.project_event_for_test(&event(
        "notify_user",
        "main",
        json!({"message": "Main **update**"}),
    ));
    app.project_ephemeral_for_test(&event(
        "child_event",
        "main",
        json!({
            "agent_id": "a-2",
            "kind": "notify_user",
            "payload": {"message": "Child progress"}
        }),
    ));
    assert_eq!(app.notify_panel.entries().len(), 2);
    let text = render(&app);
    assert!(text.contains("Updates"), "{text}");
    assert!(text.contains("Child progress"), "{text}");
    assert!(text.contains("explore"), "{text}");

    app.handle_key(&key_ctrl('n'));
    assert!(app.notify_panel.is_focused());
    app.handle_key(&key_up());
    app.handle_key(&key_down());
    app.handle_key(&key_escape());
    assert!(!app.notify_panel.is_focused());
}

#[test]
fn loop_confirmation_dialog_navigates_and_selects() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = local_app(dir.path());
    app.turn_number = 2;
    app.project_event_for_test(&event(
        "reminder_injected",
        "main",
        json!({"source": "text_loop", "text": "Repeated text detected."}),
    ));
    assert!(app.pending_loop_confirm.is_some());
    let text = render(&app);
    assert!(text.contains("Agent looks stuck"), "{text}");
    assert!(
        text.contains("The agent keeps emitting the same text."),
        "{text}"
    );
    assert!(text.contains("Continue the turn"), "{text}");
    // Esc continues without stopping.
    app.handle_key(&key_escape());
    assert!(app.pending_loop_confirm.is_none());

    app.project_event_for_test(&event(
        "reminder_injected",
        "main",
        json!({"source": "repeat_breaker", "text": "tool repeated"}),
    ));
    let text = render(&app);
    assert!(text.contains("repeating the same tool call"), "{text}");
    // Down + Enter selects Stop and closes the dialog.
    app.handle_key(&key_down());
    app.handle_key(&key_enter());
    assert!(app.pending_loop_confirm.is_none());
}

#[test]
fn exit_plan_mode_result_renders_plan_box_not_generic_card() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = local_app(dir.path());
    app.project_event_for_test(&event(
        "tool_call",
        "main",
        json!({"calls": [{"id": "c1", "name": "ExitPlanMode", "args": {}}]}),
    ));
    assert!(
        !app.transcript
            .iter()
            .any(|i| matches!(&i.kind, TranscriptKind::Tool(card) if card.name == "ExitPlanMode"))
    );
    app.project_event_for_test(&event(
        "tool_result",
        "main",
        json!({
            "call_id": "c1",
            "name": "ExitPlanMode",
            "is_error": false,
            "output": "Plan mode deactivated.\nPlan saved to: /tmp/session/plan.md\n\n## Approved Plan:\n# Ship it\n\n- step one\n"
        }),
    ));
    assert!(
        app.transcript
            .iter()
            .any(|i| matches!(&i.kind, TranscriptKind::PlanBox(_)))
    );
    let text = render(&app);
    assert!(text.contains("plan: plan.md"), "{text}");
    assert!(text.contains("Ship it"), "{text}");
    assert!(text.contains("step one"), "{text}");
}

#[test]
fn background_agent_lifecycle_renders_status_cards() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = local_app(dir.path());
    let spawn = json!({
        "agent_id": "a-9",
        "subagent_type": "explore",
        "description": "scan code",
        "model": {"provider": "p", "model": "m", "effort": "high"},
        "background": true
    });
    app.project_event_for_test(&event("agent_spawned", "main", spawn));
    let text = render(&app);
    assert!(
        text.contains("explore agent started in background"),
        "{text}"
    );
    app.project_event_for_test(&event(
        "agent_completed",
        "main",
        json!({"agent_id": "a-9", "subagent_type": "explore", "description": "scan code"}),
    ));
    let text = render(&app);
    assert!(
        text.contains("explore agent completed in background"),
        "{text}"
    );
    let cards = app
        .transcript
        .iter()
        .filter(|i| matches!(&i.kind, TranscriptKind::BackgroundAgent(_)))
        .count();
    assert_eq!(cards, 2);
}

#[test]
fn goal_queue_manager_reorders_edits_and_deletes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = local_app(dir.path());
    app.state.session_id = Some("s-1".into());
    let home = app.state.home.clone();
    omnicode_sdk::goal_queue::append_queue_item(&home, "s-1", "First goal").unwrap();
    omnicode_sdk::goal_queue::append_queue_item(&home, "s-1", "Second goal").unwrap();
    type_line(&mut app, "/goal next manage");
    app.handle_key(&key_enter());
    let text = render(&app);
    assert!(text.contains("Upcoming goals"), "{text}");
    assert!(text.contains("First goal"), "{text}");
    assert!(text.contains("Second goal"), "{text}");
    // Move Second above First.
    app.handle_key(&key_down());
    app.handle_key(&key_char(' '));
    app.handle_key(&key_up());
    app.handle_key(&key_char(' '));
    let goals = omnicode_sdk::goal_queue::read_queue(&home, "s-1").unwrap();
    assert_eq!(goals[0].objective, "Second goal");
    // Edit selected (Second) and save.
    app.handle_key(&key_char('e'));
    for _ in 0.."Second goal".len() {
        app.handle_key(&omnicode_tui::keys::key_backspace());
    }
    type_line(&mut app, "Updated goal");
    app.handle_key(&key_enter());
    let goals = omnicode_sdk::goal_queue::read_queue(&home, "s-1").unwrap();
    assert_eq!(goals[0].objective, "Updated goal");
    // Delete selected; Esc closes the page.
    app.handle_key(&key_char('d'));
    assert_eq!(
        omnicode_sdk::goal_queue::read_queue(&home, "s-1")
            .unwrap()
            .len(),
        1
    );
    app.handle_key(&key_escape());
    assert!(app.page.is_none());
}

#[test]
fn btw_panel_streams_answer_closes_with_escape() {
    let env_name = "OMNICODE_TUI_BTW_PANEL_KEY";
    unsafe { std::env::set_var(env_name, "sk-test") };
    let answer = sse(&[json!({
        "choices": [{"delta": {"content": "side answer"}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 4, "completion_tokens": 2}
    })]);
    let base = serve(vec![answer]);
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_with(dir.path(), &base, "yolo", env_name);
    type_line(&mut app, "/btw why does it fail?");
    app.handle_key(&key_enter());
    assert!(app.btw_panel.is_some(), "btw panel opens immediately");
    let done = wait_until(&mut app, Duration::from_secs(10), |a| {
        a.btw_panel
            .as_ref()
            .is_some_and(|panel| !panel.is_running())
    });
    assert!(done, "btw worker did not finish");
    let text = screen(&app);
    assert!(text.contains(" BTW "), "{text}");
    assert!(text.contains("Q: why does it fail?"), "{text}");
    assert!(text.contains("side answer"), "{text}");
    app.handle_key(&key_escape());
    assert!(app.btw_panel.is_none());
}

#[test]
fn tasks_page_opens_agent_activity_viewer_for_agent_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = local_app(dir.path());
    app.state.session_id = Some("s-1".into());
    let tasks = app.state.home.join("sessions/s-1/tasks");
    std::fs::create_dir_all(&tasks).unwrap();
    let record = json!({
        "id": "task-1",
        "session": "s-1",
        "agent": "agent-1",
        "kind": "agent",
        "status": "running",
        "description": "map code",
        "started_at": 1_000,
        "detached": true
    });
    std::fs::write(tasks.join("task-1.json"), record.to_string()).unwrap();
    let mut card = SubagentCard::from_spawn_payload(&json!({
        "agent_id": "agent-1",
        "subagent_type": "explore",
        "description": "map code",
        "model": {"provider": "p", "model": "m", "effort": "high"}
    }))
    .unwrap();
    card.activity_text = "Looking at the repository".into();
    app.transcript.push(TranscriptItem {
        kind: TranscriptKind::Subagent(card),
        text: String::new(),
    });
    type_line(&mut app, "/tasks");
    app.handle_key(&key_enter());
    assert!(screen(&app).contains("TASK BROWSER"));
    app.handle_key(&key_enter());
    let viewer = render(&app);
    assert!(viewer.contains("Agent activity"), "{viewer}");
    assert!(viewer.contains("map code"), "{viewer}");
    assert!(viewer.contains("Looking at the repository"), "{viewer}");
    app.handle_key(&key_escape());
    assert!(render(&app).contains("TASK BROWSER"));
}

#[test]
fn task_filter_toggle_switches_all_and_active() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = local_app(dir.path());
    app.state.session_id = Some("s-1".into());
    let tasks = app.state.home.join("sessions/s-1/tasks");
    std::fs::create_dir_all(&tasks).unwrap();
    for (id, status) in [("task-1", "running"), ("task-2", "completed")] {
        let record = json!({
            "id": id, "session": "s-1", "agent": "main", "kind": "process",
            "status": status, "description": id, "started_at": 1_000, "detached": true
        });
        std::fs::write(tasks.join(format!("{id}.json")), record.to_string()).unwrap();
    }
    type_line(&mut app, "/tasks");
    app.handle_key(&key_enter());
    let all = render(&app);
    assert!(
        all.contains("filter=ALL") && all.contains("2 total"),
        "{all}"
    );
    app.handle_key(&omnicode_tui::keys::key_tab());
    let active = render(&app);
    assert!(active.contains("filter=ACTIVE"), "{active}");
    assert!(active.contains("1 total"), "{active}");
    assert!(active.contains("task-1"), "{active}");
    assert!(!active.contains("task-2"), "{active}");
}
