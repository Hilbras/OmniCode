//! `/subagents` page tests (spec 0019d).

use omnicode_tui::App;
use omnicode_tui::keys::{key_char, key_enter, key_escape};
use omnicode_tui::state::AppState;

fn app_in(dir: &std::path::Path) -> App {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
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
fn subagents_page_lists_discovered_profiles_and_scopes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.handle_key(&key_enter()); // trust
    let agents = app.state.work_dir.join(".omnicode/agents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::write(
        agents.join("reviewer.md"),
        "---\ndescription: Reviews code changes\nwhenToUse: For code reviews\n---\nReview body\n",
    )
    .unwrap();
    for ch in "/subagents".chars() {
        app.handle_key(&key_char(ch));
    }
    app.handle_key(&key_enter());
    assert!(app.page.is_some(), "subagents page should open");
    let lines = render(&mut app);
    assert!(lines.contains("Subagents"), "{lines}");
    assert!(lines.contains("reviewer"), "{lines}");
    assert!(lines.contains("[project]"), "{lines}");
    assert!(lines.contains("Reviews code changes"), "{lines}");
    assert!(lines.contains("For code reviews"), "{lines}");
    assert!(lines.contains("coder"), "{lines}");
    assert!(lines.contains("[builtin]"), "{lines}");
    // Read-only page: Enter keeps it open, Esc closes.
    app.handle_key(&key_enter());
    assert!(app.page.is_some());
    app.handle_key(&key_escape());
    assert!(app.page.is_none());
}

#[test]
fn subagents_slash_command_is_registered() {
    let cmd = omnicode_tui::commands::find("subagents").expect("subagents command");
    assert_eq!(cmd.name, "subagents");
    assert!(cmd.description.to_lowercase().contains("subagent"));
}
