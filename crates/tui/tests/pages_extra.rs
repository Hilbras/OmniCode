//! New TUI pages (spec 0028a): settings, experiments, connectors and editor
//! navigation and key handling.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use omnicode_tui::App;
use omnicode_tui::keys::{key_char, key_down, key_enter, key_escape, key_left, key_tab, key_up};
use omnicode_tui::pages::Page;
use omnicode_tui::state::AppState;

fn app_in(dir: &std::path::Path) -> App {
    let home = dir.join("home");
    let work = dir.join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    fs::write(
        home.join("config.toml"),
        "[model]\nprovider = \"anthropic\"\nmodel = \"anthropic/alpha\"\neffort = \"medium\"\n",
    )
    .unwrap();
    let mut app = App::new(AppState::load(home, work));
    app.handle_key(&key_enter());
    app
}

fn render(app: &App) -> String {
    app.render_lines(110, 40)
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect()
}

#[test]
fn settings_page_switches_tabs_and_clamps_selection() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.dispatch_slash("/config");
    assert!(matches!(app.page, Some(Page::Settings(_))));
    for _ in 0..20 {
        app.handle_key(&key_down());
    }
    let text = render(&app);
    assert!(text.contains("MCP servers"), "{text}");
    app.handle_key(&key_left());
    let text = render(&app);
    assert!(text.contains("[Preferences]"), "{text}");
    for _ in 0..10 {
        app.handle_key(&key_up());
    }
    app.handle_key(&key_tab());
    assert!(render(&app).contains("[Config]"));
    app.handle_key(&key_char('q'));
    assert!(app.page.is_none());
}

#[test]
fn experiments_page_navigates_and_closes_with_q() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.dispatch_slash("/experimental");
    assert!(matches!(app.page, Some(Page::Experiments(_))));
    app.handle_key(&key_down());
    app.handle_key(&key_char('k'));
    let text = render(&app);
    assert!(text.contains("Experiments"), "{text}");
    assert!(text.contains("File restore"), "{text}");
    app.handle_key(&key_char('q'));
    assert!(app.page.is_none());
}

#[test]
fn connectors_page_empty_state_and_navigation() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let mut app = App::new(AppState::load(home, work));
    app.handle_key(&key_enter());
    app.dispatch_slash("/connectors");
    assert!(matches!(app.page, Some(Page::Connectors(_))));
    let text = render(&app);
    assert!(text.contains("Connectors (1)"), "{text}");
    assert!(text.contains("not signed in"), "{text}");
    app.handle_key(&key_down());
    app.handle_key(&key_up());
    app.handle_key(&key_char('q'));
    assert!(app.page.is_none());
}

#[test]
fn editor_page_reports_failing_editor() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    fs::write(
        home.join("config.toml"),
        "[model]\nprovider = \"anthropic\"\n",
    )
    .unwrap();
    let script = dir.path().join("fail.sh");
    fs::write(&script, "#!/bin/sh\nexit 3\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        home.join("tui.toml"),
        format!("editor = \"{}\"\n", script.display()),
    )
    .unwrap();
    let mut app = App::new(AppState::load(home, work));
    app.handle_key(&key_enter());
    app.dispatch_slash("/editor");
    assert!(matches!(app.page, Some(Page::Editor(_))));
    let text = render(&app);
    assert!(text.contains("External Editor"), "{text}");
    assert!(text.contains("fail.sh"), "{text}");
    app.handle_key(&key_enter());
    assert!(app.page.is_none());
    let last = app.transcript.last().unwrap();
    assert!(last.text.contains("Editor failed"), "{}", last.text);
    let _ = key_escape();
}
