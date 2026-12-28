//! Goal UI tests: footer badge, status box, completion copy, lifecycle
//! markers and projection/graceful errors.

use omnicode_config::PermissionMode;
use omnicode_sdk::events::SdkEvent;
use omnicode_sdk::tools::goal::{GoalSnapshot, GoalState, GoalStatus};
use omnicode_tui::App;
use omnicode_tui::goal_ui::{
    format_stop_row, goal_badge_parts, goal_completion_text, goal_panel_title, lifecycle_marker,
};
use omnicode_tui::keys::{key_char, key_down, key_enter, key_up};
use omnicode_tui::state::AppState;
use omnicode_tui::theme::Palette;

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

fn footer(app: &App) -> String {
    let palette = Palette::dark();
    let mut all = String::new();
    for i in 0..3 {
        for line in omnicode_tui::footer::footer_lines_at(&app.state, 160, &palette, i * 10_000) {
            all.push_str(
                &line
                    .spans
                    .iter()
                    .map(|s| s.content.clone())
                    .collect::<String>(),
            );
            all.push('\n');
        }
    }
    all
}

fn type_line(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(&key_char(c));
    }
}

fn goal() -> GoalState {
    GoalState::new("g1", "Ship it")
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
fn footer_goal_badge_shows_for_live_goal_and_hides_for_complete() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    assert!(!footer(&app).contains("[goal"));
    let mut state = goal();
    state.turns_used = 7;
    state.wall_clock_resumed_at = None;
    state.wall_clock_ms = 245_000;
    app.state.goal = Some(state);
    let f = footer(&app);
    assert!(f.contains("[goal"), "{f}");
    assert!(f.contains("active"), "{f}");
    assert!(f.contains("4m"), "{f}");
    assert!(f.contains("7 turns"), "{f}");
    // Turn budget shows used/limit.
    let mut state = goal();
    state.turns_used = 7;
    state.budget_limits.turn_budget = Some(20);
    app.state.goal = Some(state);
    assert!(footer(&app).contains("7/20 turns"), "{}", footer(&app));
    // Paused and blocked show; complete hides.
    let mut state = goal();
    state.status = GoalStatus::Paused;
    app.state.goal = Some(state);
    assert!(footer(&app).contains("paused"), "{}", footer(&app));
    let mut state = goal();
    state.status = GoalStatus::Blocked;
    app.state.goal = Some(state);
    assert!(footer(&app).contains("blocked"), "{}", footer(&app));
    let mut state = goal();
    state.status = GoalStatus::Complete;
    app.state.goal = Some(state);
    assert!(!footer(&app).contains("[goal"), "{}", footer(&app));
}

#[test]
fn goal_badge_parts_and_stop_row_and_completion_copy() {
    let mut state = goal();
    state.turns_used = 7;
    state.wall_clock_resumed_at = None;
    state.wall_clock_ms = 245_000;
    let (status, label, _) = goal_badge_parts(Some(&state), 245_000).unwrap();
    assert_eq!(status, GoalStatus::Active);
    assert!(label.contains("active"));
    assert!(label.contains("4m"));
    assert!(label.contains("7 turns"));
    // Live elapsed continues from resumed_at.
    let mut live = goal();
    live.wall_clock_resumed_at = Some(1_000);
    live.wall_clock_ms = 0;
    let (_, label, _) = goal_badge_parts(Some(&live), 4_000).unwrap();
    assert!(label.contains("3s"), "{label}");
    assert!(goal_badge_parts(None, 0).is_none());
    let mut complete = goal();
    complete.status = GoalStatus::Complete;
    assert!(goal_badge_parts(Some(&complete), 0).is_none());

    // Snapshot helpers.
    let snap: GoalSnapshot = state.snapshot(245_000);
    assert_eq!(goal_panel_title(GoalStatus::Active), " Goal · active ");
    assert_eq!(goal_panel_title(GoalStatus::Complete), " Goal · complete ");
    assert!(format_stop_row(&snap).is_none());
    let mut budget = snap.clone();
    budget.budget.turn_budget = Some(20);
    let stop = format_stop_row(&budget).unwrap();
    assert!(stop.contains("after 20 turns (7/20)"), "{stop}");
    let mut complete_state = state.clone();
    complete_state.terminal_reason = Some("all done".into());
    complete_state.set_status(
        GoalStatus::Complete,
        Some("all done".into()),
        0,
        omnicode_sdk::tools::goal::GoalActor::Model,
    );
    let complete_snap = complete_state.snapshot(0);
    let text = goal_completion_text(&complete_snap);
    assert!(text.contains("✓ Goal complete — all done."), "{text}");
    assert!(text.contains("Worked 7 turns"), "{text}");
}

#[test]
fn projection_handles_lifecycle_markers_and_completion_card() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    // Goal set from /goal already prints its marker; projection is silent.
    app.project_event_for_test(&ev(
        "goal_set",
        serde_json::json!({"goal": goal(), "actor": "user"}),
    ));
    assert!(app.state.goal.is_some());
    // Paused marker via projection (user actor).
    let mut paused = goal();
    paused.status = GoalStatus::Paused;
    paused.terminal_reason = Some("Paused after agent closed".into());
    app.project_event_for_test(&ev(
        "goal_updated",
        serde_json::json!({"goal": paused, "actor": "runtime"}),
    ));
    let s = screen(&app);
    assert!(s.contains("Goal paused after agent closed"), "{s}");
    // Completion card and state clear.
    let mut complete = goal();
    complete.status = GoalStatus::Complete;
    complete.terminal_reason = Some("all done".into());
    app.project_event_for_test(&ev(
        "goal_updated",
        serde_json::json!({"goal": complete, "actor": "model"}),
    ));
    assert!(app.state.goal.is_none());
    let s = screen(&app);
    assert!(s.contains("✓ Goal complete — all done."), "{s}");
}

#[test]
fn lifecycle_marker_copy_matches_old_rules() {
    assert_eq!(
        lifecycle_marker(
            GoalStatus::Paused,
            Some("Paused after interruption"),
            Some("runtime")
        )
        .unwrap(),
        "Goal paused due to user's interruption"
    );
    assert_eq!(
        lifecycle_marker(GoalStatus::Paused, None, Some("user")).unwrap(),
        "Goal paused by the user."
    );
    assert_eq!(
        lifecycle_marker(GoalStatus::Paused, None, Some("model")).unwrap(),
        "Goal paused by the agent."
    );
    assert_eq!(
        lifecycle_marker(
            GoalStatus::Paused,
            Some("Paused after agent closed"),
            Some("runtime")
        )
        .unwrap(),
        "Goal paused after agent closed"
    );
    assert_eq!(
        lifecycle_marker(GoalStatus::Paused, Some("stop here"), Some("runtime")).unwrap(),
        "Goal paused: stop here"
    );
    assert_eq!(
        lifecycle_marker(GoalStatus::Paused, None, None).unwrap(),
        "Goal paused"
    );
    assert_eq!(
        lifecycle_marker(GoalStatus::Active, None, Some("user")).unwrap(),
        "Goal resumed by the user."
    );
    assert_eq!(
        lifecycle_marker(GoalStatus::Active, None, Some("model")).unwrap(),
        "Goal resumed by the agent."
    );
    assert_eq!(
        lifecycle_marker(GoalStatus::Active, None, None).unwrap(),
        "Goal resumed"
    );
    assert_eq!(
        lifecycle_marker(GoalStatus::Blocked, None, None).unwrap(),
        "Goal blocked"
    );
    assert!(lifecycle_marker(GoalStatus::Complete, None, None).is_none());
}

#[test]
fn goal_create_in_manual_mode_opens_start_permission_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.state.model_alias = "local/test-model".into();
    app.state.permission_mode = PermissionMode::Manual;
    type_line(&mut app, "/goal Ship feature X");
    app.handle_key(&key_enter());
    let s = screen(&app);
    assert!(s.contains("Start a goal with approvals on?"), "{s}");
    assert!(s.contains("Switch to Never Ask and start"), "{s}");
    assert!(s.contains("Start in Always Ask"), "{s}");
    assert!(s.contains("Do not start"), "{s}");
    // Esc cancels and restores the command into the draft.
    app.handle_key(&omnicode_tui::keys::key_escape());
    assert!(app.page.is_none());
    assert_eq!(app.draft, "/goal Ship feature X");
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Goal not started."))
    );
    // Reopen and pick "Start in Always Ask" (2 downs).
    app.draft.clear();
    app.cursor = 0;
    type_line(&mut app, "/goal Ship feature X");
    app.handle_key(&key_enter());
    app.handle_key(&key_down());
    app.handle_key(&key_down());
    app.handle_key(&key_enter());
    assert!(app.page.is_none());
}

#[test]
fn goal_status_panel_box_and_goal_set_marker_render() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.add_transcript(omnicode_tui::TranscriptKind::GoalSet, "");
    let s = screen(&app);
    assert!(s.contains("● Goal set"), "{s}");
    let snap = goal().snapshot(0);
    app.add_transcript(omnicode_tui::TranscriptKind::GoalPanel(Box::new(snap)), "");
    let s = screen(&app);
    assert!(s.contains("╭ Goal · active"), "{s}");
    assert!(s.contains("│ ▌ Ship it"), "{s}");
    assert!(s.contains("╰"), "{s}");
}

#[test]
fn goal_pause_and_cancel_without_session_errors_gracefully() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    type_line(&mut app, "/goal pause");
    app.handle_key(&key_enter());
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("No goal to pause.")),
        "{:?}",
        app.transcript
    );
    type_line(&mut app, "/goal cancel");
    app.handle_key(&key_enter());
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("No goal to cancel.")),
        "{:?}",
        app.transcript
    );
    type_line(&mut app, "/goal resume");
    app.handle_key(&key_enter());
    // No model configured → LLM not set message.
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("LLM not set") || t.text.contains("No goal to resume.")),
        "{:?}",
        app.transcript
    );
    // Up key still works after goal commands.
    app.handle_key(&key_up());
    app.handle_key(&key_char('x'));
    assert!(app.draft.contains('x'));
}
