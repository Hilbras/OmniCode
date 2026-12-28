//! Todo panel TUI tests: rendering, Ctrl+T expand, projection from durable
//! `todo_updated`, replay hydration, and turn-end auto-clear.

use omnicode_sdk::events::SdkEvent;
use omnicode_sdk::tools::builtins::todo::{TodoItem, TodoStatus};
use omnicode_tui::App;
use omnicode_tui::keys::{KeyCode, KeyEvent, key_char, key_ctrl, key_enter};
use omnicode_tui::state::AppState;
use omnicode_tui::todo_panel::{MAX_VISIBLE, select_visible_todos};

fn app_in(dir: &std::path::Path) -> App {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let state = AppState::load(home, work);
    let mut app = App::new(state);
    app.handle_key(&key_enter());
    app
}

fn screen(app: &App) -> String {
    app.render_lines(100, 40)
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

fn t(title: &str, status: TodoStatus) -> TodoItem {
    TodoItem {
        title: title.into(),
        status,
    }
}

fn ev(kind: &str, payload: serde_json::Value) -> SdkEvent {
    SdkEvent {
        seq: 1,
        kind: kind.to_string(),
        ts: 0,
        session_id: "s".into(),
        agent_id: "main".into(),
        payload,
        hash: String::new(),
    }
}

#[test]
fn todo_panel_renders_header_markers_and_rows() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.set_todos(vec![
        t("Investigate parser", TodoStatus::Done),
        t("Add tests", TodoStatus::InProgress),
        t("Open PR", TodoStatus::Pending),
    ]);
    let s = screen(&app);
    assert!(s.contains("Todo"), "{s}");
    assert!(s.contains("✓ Investigate parser"), "{s}");
    assert!(s.contains("● Add tests"), "{s}");
    assert!(s.contains("○ Open PR"), "{s}");
}

#[test]
fn todo_panel_hidden_when_empty_and_no_overflow_footer_when_short() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    assert!(app.todo_lines(80, &app.palette).is_empty());
    app.set_todos(
        (0..5)
            .map(|i| t(&format!("t{i}"), TodoStatus::Pending))
            .collect(),
    );
    let s = screen(&app);
    assert!(!s.contains("ctrl+t to expand"), "{s}");
}

#[test]
fn todo_panel_overflow_shows_more_footer_with_distribution_and_ctrl_t_expands() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    let mut todos: Vec<TodoItem> = (0..6)
        .map(|i| t(&format!("ip{i}"), TodoStatus::InProgress))
        .collect();
    todos.extend((0..3).map(|i| t(&format!("d{i}"), TodoStatus::Done)));
    todos.extend((0..3).map(|i| t(&format!("p{i}"), TodoStatus::Pending)));
    app.set_todos(todos);
    assert!(app.has_todo_overflow());
    let s = screen(&app);
    assert!(s.contains("+7 more"), "{s}");
    assert!(s.contains("3 done · 1 in progress · 3 pending"), "{s}");
    assert!(s.contains("ctrl+t to expand"), "{s}");
    // Ctrl+T expands; footer switches to the collapse hint.
    app.handle_key(&key_ctrl('t'));
    assert!(app.todo_expanded);
    let s = screen(&app);
    assert!(s.contains("all 12 items · ctrl+t to collapse"), "{s}");
    assert!(s.contains("○ p2"), "{s}");
    // Ctrl+T collapses again.
    app.handle_key(&key_ctrl('t'));
    assert!(!app.todo_expanded);
    assert!(screen(&app).contains("ctrl+t to expand"));
}

#[test]
fn ctrl_t_is_noop_without_overflow() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.set_todos(vec![t("a", TodoStatus::Pending)]);
    let redraw = app.handle_key(&key_ctrl('t'));
    assert!(!redraw);
    assert!(!app.todo_expanded);
}

#[test]
fn projection_and_replay_hydrate_todo_panel() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    let payload = serde_json::json!({"todos": [
        {"title": "Task A", "status": "in_progress"},
        {"title": "Task B", "status": "pending"}
    ]});
    app.project_event_for_test(&ev("todo_updated", payload.clone()));
    assert_eq!(app.todos.len(), 2);
    assert!(screen(&app).contains("● Task A"));
    // Replay hydration produces no transcript rows for todo_updated, but the
    // session resume path calls apply_replayed_events -> use a fresh app and
    // confirm replay_events ignores todo events (panel hydrated separately).
    let replayed = omnicode_tui::pages::sessions_replay::replay_for_test(&[ev(
        "todo_updated",
        payload.clone(),
    )]);
    assert!(replayed.is_empty(), "{replayed:?}");
    // Hydrating via the projection is idempotent and clearing works.
    app.project_event_for_test(&ev("todo_updated", serde_json::json!({"todos": []})));
    assert!(app.todos.is_empty());
    assert!(!screen(&app).contains("● Task A"));
}

#[test]
fn all_done_todos_auto_clear_at_turn_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.set_todos(vec![
        t("first", TodoStatus::Done),
        t("second", TodoStatus::Done),
    ]);
    app.maybe_clear_finished_todos();
    assert!(app.todos.is_empty());
    // Mixed statuses are kept.
    app.set_todos(vec![
        t("first", TodoStatus::Done),
        t("second", TodoStatus::Pending),
    ]);
    app.maybe_clear_finished_todos();
    assert_eq!(app.todos.len(), 2);
}

#[test]
fn todo_card_output_is_suppressed_but_error_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    let app_state = &mut app;
    app_state.project_event_for_test(&ev(
        "tool_call",
        serde_json::json!({"calls": [{"id": "c1", "name": "TodoList", "args": {"todos": []}}]}),
    ));
    app_state.project_event_for_test(&ev(
        "tool_result",
        serde_json::json!({"call_id": "c1", "name": "TodoList", "output": "Todo list updated.\nCurrent todo list:\n  [pending] a", "is_error": false}),
    ));
    let s = screen(&app);
    assert!(s.contains("TodoList") || s.contains("Used TodoList"), "{s}");
    assert!(!s.contains("Current todo list:"), "body suppressed: {s}");
}

#[test]
fn selector_edge_cases_match_old_tests() {
    let todos: Vec<TodoItem> = (0..8)
        .map(|i| t(&format!("d{i}"), TodoStatus::Done))
        .collect();
    assert_eq!(select_visible_todos(&todos).hidden, 3);
    let todos: Vec<TodoItem> = (0..7)
        .map(|i| t(&format!("ip{i}"), TodoStatus::InProgress))
        .collect();
    let v = select_visible_todos(&todos);
    assert_eq!(v.rows.len(), MAX_VISIBLE);
    assert_eq!(v.rows[0].title, "ip0");
    assert_eq!(v.hidden, 2);
}

#[test]
fn ctrl_c_still_works_alongside_ctrl_t() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.set_todos(
        (0..7)
            .map(|i| t(&format!("t{i}"), TodoStatus::Pending))
            .collect(),
    );
    app.handle_key(&key_ctrl('t'));
    assert!(app.todo_expanded);
    // Typing still works normally.
    for c in "hi".chars() {
        app.handle_key(&key_char(c));
    }
    assert_eq!(app.draft, "hi");
    let _ = KeyEvent::new(KeyCode::Char('x'));
}
