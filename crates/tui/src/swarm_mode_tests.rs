//! Unit tests for swarm task-entry state (old engine `TurnEnded` auto-exit).

use std::path::Path;

use omnicode_config::PermissionMode;

use crate::app::{App, TranscriptKind};
use crate::state::AppState;

fn app_in(dir: &Path) -> App {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let state = AppState::load(home, work);
    App::new(state)
}

fn markers(app: &App) -> Vec<String> {
    app.transcript
        .iter()
        .filter_map(|item| match &item.kind {
            TranscriptKind::SwarmMarker { label, .. } => Some(label.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn manual_swarm_toggle_is_not_ended_by_turn_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.state.permission_mode = PermissionMode::Auto;
    app.dispatch_slash("/swarm on");
    assert!(app.state.swarm_mode);
    assert!(!app.swarm_task_entry);
    assert_eq!(markers(&app), ["Swarm activated"]);
    app.finish_swarm_task_entry();
    assert!(app.state.swarm_mode);
    assert_eq!(markers(&app), ["Swarm activated"]);
}

#[test]
fn task_entry_arms_then_ends_once_with_ended_marker() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.state.permission_mode = PermissionMode::Auto;
    app.state.model_alias = "local/test-model".into();
    app.dispatch_slash("/swarm Ship feature X");
    assert!(app.state.swarm_mode);
    assert!(app.swarm_task_entry);
    assert_eq!(markers(&app), ["Swarm activated"]);
    app.finish_swarm_task_entry();
    assert!(!app.state.swarm_mode);
    assert!(!app.swarm_task_entry);
    assert_eq!(markers(&app), ["Swarm activated", "Swarm ended"]);
    // A second turn end must not duplicate the marker.
    app.finish_swarm_task_entry();
    assert_eq!(markers(&app).len(), 2);
}

#[test]
fn already_on_task_sends_without_arming_or_ending_manual_mode() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.state.permission_mode = PermissionMode::Auto;
    app.state.model_alias = "local/test-model".into();
    app.dispatch_slash("/swarm on");
    app.dispatch_slash("/swarm Ship feature X");
    assert!(app.state.swarm_mode);
    assert!(!app.swarm_task_entry);
    assert_eq!(markers(&app), ["Swarm activated", "Swarm activated"]);
    app.finish_swarm_task_entry();
    assert!(app.state.swarm_mode);
    assert_eq!(markers(&app), ["Swarm activated", "Swarm activated"]);
}

#[test]
fn manual_prompt_task_choice_arms_task_entry_and_mode_choice_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.state.permission_mode = PermissionMode::Manual;
    app.state.model_alias = "local/test-model".into();
    app.finish_swarm_choice("never_ask", Some("Ship feature X".into()), true);
    assert_eq!(app.state.permission_mode, PermissionMode::Yolo);
    assert!(app.state.swarm_mode);
    assert!(app.swarm_task_entry);
    assert_eq!(markers(&app), ["Swarm activated"]);

    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.state.permission_mode = PermissionMode::Manual;
    app.finish_swarm_choice("ask_when_needed", None, true);
    assert_eq!(app.state.permission_mode, PermissionMode::Auto);
    assert!(app.state.swarm_mode);
    assert!(!app.swarm_task_entry);
    assert_eq!(markers(&app), ["Swarm activated"]);
}
