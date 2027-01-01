//! Slash completion popup tests (immediate open on `/`, filtering, scroll, Enter,
//! old WrappingSelectList design: no leading `/`, `→` pointer, 2-line wrap).

use omnicode_tui::App;
use omnicode_tui::keys::{KeyCode, KeyEvent, key_char, key_down, key_enter};
use omnicode_tui::state::AppState;

fn app_in(dir: &std::path::Path) -> App {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let state = AppState::load(home, work);
    App::new(state)
}

fn trust(app: &mut App) {
    assert!(app.page.is_some(), "trust gate expected on first run");
    app.handle_key(&key_enter());
    assert!(app.state.trusted, "Enter trusts the folder");
    assert!(app.page.is_none(), "trust gate closes");
}

fn type_line(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(&key_char(c));
    }
}

fn screen(app: &App) -> String {
    app.render_lines(100, 34)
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
fn slash_popup_appears_immediately_and_accepts_with_tab() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    app.handle_key(&key_char('/'));
    let lines = screen(&app);
    // Old popup design: labels without a leading `/`, `→` on the selected row,
    // full-width border rows, and a `(n/total)` scroll counter.
    assert!(
        lines.contains("→ help"),
        "slash popup should list help: {lines}"
    );
    assert!(
        lines.contains("provider") && lines.contains("Manage AI providers"),
        "slash popup should list provider: {lines}"
    );
    assert!(
        lines.contains("yolo") && lines.contains("Ask When Needed mode"),
        "{lines}"
    );
    assert!(lines.contains("(1/56)"), "scroll counter: {lines}");
    assert!(
        !lines.contains("❯ help") && !lines.contains("/help "),
        "old popup has no leading slash and uses →: {lines}"
    );
    // Old wrapping: the long /yolo description wraps to a second, indented line.
    assert!(
        lines.contains("actions, questions, and plans still ask."),
        "description should wrap to a second line: {lines}"
    );
    app.handle_key(&KeyEvent::new(KeyCode::Tab));
    assert!(
        app.draft.starts_with("/help "),
        "first completion is help: {:?}",
        app.draft
    );
    assert!(app.slash_matches.is_empty(), "accept closes popup");
}

#[test]
fn slash_popup_scrolls_to_keep_selection_visible() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    app.handle_key(&key_char('/'));
    for _ in 0..22 {
        app.handle_key(&key_down());
    }
    assert_eq!(app.completion_selected, 22);
    let lines = screen(&app);
    assert!(
        lines.contains("→ exit"),
        "selected row should scroll into view: {lines}"
    );
    assert!(
        !lines.contains("help"),
        "top rows should scroll out: {lines}"
    );
    assert!(lines.contains("(23/56)"), "scroll counter: {lines}");
}

#[test]
fn enter_on_filtered_slash_popup_runs_selected_command() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    type_line(&mut app, "/mod");
    app.handle_key(&key_enter());
    let lines = screen(&app);
    assert!(
        lines.contains("Select a model"),
        "Enter should apply /model completion and open the model picker: {lines}"
    );
    assert!(
        !app.transcript
            .iter()
            .any(|t| t.text.contains("Unknown command")),
        "no unknown-command error expected"
    );
}

#[test]
fn slash_popup_filters_as_command_name_is_typed() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    type_line(&mut app, "/prov");
    assert!(!app.slash_matches.is_empty());
    assert!(
        app.slash_matches
            .iter()
            .all(|c| c.command.name == "provider")
    );
    let lines = screen(&app);
    assert!(
        lines.contains("provider"),
        "filtered popup should show provider: {lines}"
    );
    assert!(!lines.contains("yolo"), "filtered popup should hide yolo");
}

#[test]
fn slash_popup_matches_alias_and_shows_aliases_in_label() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    type_line(&mut app, "/yes");
    let lines = screen(&app);
    assert!(
        lines.contains("yolo (yes)"),
        "alias match should label the aliases: {lines}"
    );
    assert!(lines.contains("Never Ask mode"), "{lines}");
    // Tab completes to the canonical name.
    app.handle_key(&KeyEvent::new(KeyCode::Tab));
    assert_eq!(app.draft, "/yolo ");
}

#[test]
fn slash_popup_shows_argument_hint_before_description() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    type_line(&mut app, "/eff");
    let lines = screen(&app);
    assert!(
        lines.contains("[low|medium|high] — Switch thinking effort"),
        "argument hint should prefix the description: {lines}"
    );
}

#[test]
fn swarm_argument_completions_offer_on_off_and_accept() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    app.state.permission_mode = omnicode_config::PermissionMode::Auto;
    type_line(&mut app, "/swarm ");
    assert_eq!(app.slash_matches.len(), 2, "{:?}", app.slash_matches);
    assert_eq!(app.slash_matches[0].label(), "on");
    assert_eq!(app.slash_matches[1].label(), "off");
    let lines = screen(&app);
    assert!(lines.contains("Turn swarm mode on"), "{lines}");
    assert!(lines.contains("Turn swarm mode off"), "{lines}");
    // Tab replaces the argument token without adding a trailing space.
    app.handle_key(&KeyEvent::new(KeyCode::Tab));
    assert_eq!(app.draft, "/swarm on");
    assert!(app.slash_matches.is_empty());
    // Enter submits the accepted command.
    app.handle_key(&key_enter());
    assert!(app.state.swarm_mode);
    // A typed exact token suppresses the popup so Enter submits normally.
    app.draft.clear();
    app.cursor = 0;
    type_line(&mut app, "/swarm of");
    assert_eq!(app.slash_matches.len(), 1);
    assert_eq!(app.slash_matches[0].label(), "off");
}
