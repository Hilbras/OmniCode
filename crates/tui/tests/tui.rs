//! TUI acceptance tests: trust gate, editor, slash dispatch, the five pages.

use omnicode_tui::App;
use omnicode_tui::keys::{KeyCode, KeyEvent, key_char, key_down, key_enter, key_escape, key_up};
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
fn first_run_shows_trust_gate_then_welcome() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    let screen: Vec<String> = app
        .render_lines(100, 30)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
        })
        .collect();
    let joined = screen.join("\n");
    assert!(joined.contains("Trust this folder?"), "{joined}");
    assert!(joined.contains("Trust and continue"));
    assert!(joined.contains("Exit"));
    trust(&mut app);
    let screen2: Vec<String> = app
        .render_lines(100, 30)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
        })
        .collect();
    let joined2 = screen2.join("\n");
    assert!(joined2.contains("Welcome to Omnicode!"), "{joined2}");
    assert!(
        joined2.contains("Run /login or /provider to get started."),
        "{joined2}"
    );
}

#[test]
fn trust_gate_escape_exits() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.handle_key(&key_escape());
    assert!(app.exit);
}

#[test]
fn typing_and_submitting_records_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    type_line(&mut app, "hello world");
    assert_eq!(app.draft, "hello world");
    app.handle_key(&key_enter());
    assert_eq!(app.draft, "");
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("hello world"))
    );
    // An unconfigured home creates the session + records the prompt and tells
    // the user how to add a model instead of erroring.
    assert!(
        app.state.session_id.is_some(),
        "session created on first message"
    );
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("No model configured")),
        "{:?}",
        app.transcript
    );
    let store = app.state.store().unwrap();
    let records = store
        .records(app.state.session_id.as_deref().unwrap(), "main")
        .unwrap();
    assert!(
        records
            .iter()
            .any(|r| r.kind == "prompt_submitted" && r.payload["text"] == "hello world"),
        "{records:?}"
    );
}

#[test]
fn unknown_slash_command_reports_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    submit(&mut app, "/nope");
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Unknown command: /nope"))
    );
}

#[test]
fn yolo_opens_permission_picker_preselected_and_applies() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    submit(&mut app, "/yolo");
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
    assert!(lines.contains("Select permission mode"), "{lines}");
    assert!(lines.contains("Always Ask"));
    assert!(lines.contains("Ask When Needed"));
    assert!(lines.contains("Never Ask"));
    assert!(lines.contains("Never interrupts you; everything runs and is decided automatically."));
    // yolo is pre-selected → Enter selects it (Never Ask).
    app.handle_key(&key_enter());
    assert_eq!(
        app.state.permission_mode,
        omnicode_config::PermissionMode::Yolo
    );
    assert!(app.page.is_none());
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Permission mode: Never Ask"))
    );
    // persisted to config.toml
    let saved = std::fs::read_to_string(app.state.home.join("config.toml")).unwrap();
    assert!(saved.contains("mode = \"yolo\""), "{saved}");
}

#[test]
fn permission_picker_up_down_and_escape() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    submit(&mut app, "/permission");
    // starts on current (auto default) → Up moves to yolo, Up moves to manual
    app.handle_key(&key_up());
    app.handle_key(&key_up());
    app.handle_key(&key_enter());
    assert_eq!(
        app.state.permission_mode,
        omnicode_config::PermissionMode::Manual
    );
    // Esc cancels without change
    submit(&mut app, "/permission");
    app.handle_key(&key_down());
    app.handle_key(&key_escape());
    assert!(app.page.is_none());
    assert_eq!(
        app.state.permission_mode,
        omnicode_config::PermissionMode::Manual
    );
}

#[test]
fn model_picker_lists_models_switches_and_saves() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    submit(&mut app, "/model");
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
    assert!(lines.contains("Select a model"), "{lines}");
    assert!(lines.contains("Anthropic"), "{lines}");
    assert!(lines.contains("Claude Sonnet 4.5"), "{lines}");
    assert!(lines.contains("Thinking"), "{lines}");
    // pick the first model
    app.handle_key(&key_enter());
    let first = app.state.model_alias.clone();
    assert!(first.starts_with("anthropic/"), "{first}");
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Model: anthropic/"))
    );
}

#[test]
fn providers_manager_adds_builtin_and_custom_and_deletes() {
    // Offline: skip the /models discovery call so the add flow is deterministic.
    unsafe { std::env::set_var("OMNICODE_TUI_SKIP_DISCOVERY", "1") };
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    submit(&mut app, "/providers");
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
    assert!(lines.contains(" Providers"), "{lines}");
    assert!(lines.contains("No providers configured."), "{lines}");
    assert!(lines.contains("[ Add New Platform ]"), "{lines}");
    // Enter opens the Add provider source picker (builtin vendors + 3 options).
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
    assert!(lines.contains("Add provider"), "{lines}");
    assert!(lines.contains("Cline"), "{lines}");
    assert!(lines.contains("OpenRouter"), "{lines}");
    // The three non-builtin options live after the vendor list (old order):
    // page to the last page and check them.
    app.handle_key(&KeyEvent::new(KeyCode::Right));
    app.handle_key(&KeyEvent::new(KeyCode::Right));
    let last_page: String = app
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
    assert!(last_page.contains("Custom endpoint"), "{last_page}");
    assert!(
        last_page.contains("Known third-party provider"),
        "{last_page}"
    );
    assert!(
        last_page.contains("Custom registry (api.json)"),
        "{last_page}"
    );
    // Back to the first page and select the first vendor (Cline, old order).
    app.handle_key(&KeyEvent::new(KeyCode::Left));
    app.handle_key(&KeyEvent::new(KeyCode::Left));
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
    assert!(lines.contains("Enter API key for Cline"), "{lines}");
    type_line(&mut app, "sk-test-key");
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
    assert!(
        !lines.contains("sk-test-key"),
        "key must be masked: {lines}"
    );
    assert!(lines.contains("••••"), "masked bullets expected: {lines}");
    // Enter submits the key: provider saved, then the model picker opens scoped.
    app.handle_key(&key_enter());
    assert!(app.state.config.providers.contains_key("cline"));
    assert!(matches!(
        app.page,
        Some(omnicode_tui::pages::Page::Model(_))
    ));
    let creds = std::fs::read_to_string(app.state.home.join("credentials.json")).unwrap();
    assert!(creds.contains("sk-test-key"), "{creds}");
    // Esc closes the model picker, back to transcript.
    app.handle_key(&key_escape());
    assert!(app.page.is_none());
    // Reopen the manager: Cline row exists; delete: D → [y/N] → y.
    submit(&mut app, "/providers");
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
    assert!(lines.contains("Cline"), "{lines}");
    app.handle_key(&key_char('d'));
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
    assert!(
        lines.contains("Delete platform \"Cline\"? [y/N]"),
        "{lines}"
    );
    app.handle_key(&key_char('y'));
    assert!(!app.state.config.providers.contains_key("cline"));
    // Close the manager, then exit.
    app.handle_key(&key_escape());
    assert!(app.page.is_none());
    submit(&mut app, "/exit");
    assert!(app.exit);
}
