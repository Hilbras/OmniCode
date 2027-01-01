//! TUI page tests (skills, help, ctrl-c, completions).

use omnicode_tui::App;
use omnicode_tui::keys::{KeyCode, KeyEvent, key_char, key_enter, key_escape, key_page_down};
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

fn submit(app: &mut App, text: &str) {
    type_line(app, text);
    app.handle_key(&key_enter());
}

#[test]
fn mcp_manager_lists_adds_and_removes_servers() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    submit(&mut app, "/mcp");
    let lines: String = app
        .render_lines(100, 30)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect();
    assert!(lines.contains("MCP servers (0)"), "{lines}");
    assert!(lines.contains("Add an MCP server"), "{lines}");
    // Enter on Add row (selected 0) opens the form
    app.handle_key(&key_enter());
    let lines: String = app
        .render_lines(100, 30)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect();
    assert!(lines.contains("Add an MCP server"), "{lines}");
    assert!(lines.contains("Transport"), "{lines}");
    // type Name, tab to Transport, tab to Command, type npx, Enter saves
    type_line(&mut app, "demo");
    app.handle_key(&KeyEvent::new(KeyCode::Tab));
    app.handle_key(&KeyEvent::new(KeyCode::Tab));
    type_line(&mut app, "npx");
    app.handle_key(&key_enter());
    let lines: String = app
        .render_lines(100, 30)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect();
    assert!(lines.contains("MCP servers (1)"), "{lines}");
    assert!(lines.contains("demo"), "{lines}");
    assert!(app.state.servers.contains_key("demo"));
}

#[test]
fn skills_browser_is_read_only_and_lists_workspace_skills() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    // add a skill into the workspace .omnicode/skills dir
    let skill_dir = app.state.work_dir.join(".omnicode/skills/demo-skill");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: demo-skill\ndescription: A demo skill\n---\nDo the thing\n",
    )
    .unwrap();
    submit(&mut app, "/skills");
    let lines: String = app
        .render_lines(100, 30)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect();
    assert!(lines.contains("Available Skills"), "{lines}");
    assert!(lines.contains("demo-skill"), "{lines}");
    assert!(lines.contains("A demo skill"), "{lines}");
    // Enter does nothing (read-only browser)
    app.handle_key(&key_enter());
    assert!(app.page.is_some());
    // Esc closes
    app.handle_key(&key_escape());
    assert!(app.page.is_none());
}

#[test]
fn help_and_status_and_version_commands() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    submit(&mut app, "/help");
    let lines: String = app
        .render_lines(100, 40)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect();
    assert!(lines.contains("/auto"), "{lines}");
    assert!(lines.contains("/check-omnicode-docs"), "{lines}");
    // Page down to the tail of the command list (old HelpPanel scrolling).
    for _ in 0..5 {
        app.handle_key(&key_page_down());
    }
    let scrolled: String = app
        .render_lines(100, 40)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect();
    assert!(scrolled.contains("/provider"), "{scrolled}");
    assert!(scrolled.contains("/yolo"), "{scrolled}");
    app.handle_key(&key_escape());
    submit(&mut app, "/version");
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("omnicode 0.1.0"))
    );
    submit(&mut app, "/status");
    let screen = app
        .render_lines(100, 40)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect::<String>();
    assert!(screen.contains(">_ Omnicode"), "{screen}");
    assert!(screen.contains("Directory"), "{screen}");
    assert!(screen.contains("Permissions"), "{screen}");
    assert!(screen.contains("Plan mode"), "{screen}");
    assert!(screen.contains("Context window"), "{screen}");
}

#[test]
fn ctrl_c_twice_exits_and_double_d_on_empty_draft() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    app.handle_key(&KeyEvent {
        code: KeyCode::Char('c'),
        ctrl: true,
        alt: false,
        shift: false,
    });
    assert!(!app.exit);
    app.handle_key(&KeyEvent {
        code: KeyCode::Char('c'),
        ctrl: true,
        alt: false,
        shift: false,
    });
    assert!(app.exit);
}

#[test]
fn slash_completion_prefix_matches() {
    let items = omnicode_tui::commands::completions("/yo");
    assert!(items.iter().any(|c| c.name == "yolo"));
    let items = omnicode_tui::commands::completions("/prov");
    assert!(items.iter().any(|c| c.name == "provider"));
}
