//! `/sessions` picker tests: cards, search, scope toggle, delete confirm,
//! resume replay, `/title`, `/fork` and startup resume/continue.

use omnicode_sdk::{MAIN_AGENT, SessionStore};
use omnicode_tui::App;
use omnicode_tui::keys::{KeyCode, KeyEvent, key_char, key_down, key_enter, key_escape};
use omnicode_tui::state::AppState;

fn home_and_work(dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    (home, work)
}

fn trust(app: &mut App) {
    assert!(app.page.is_some(), "trust gate expected on first run");
    app.handle_key(&key_enter());
    assert!(app.state.trusted);
    assert!(app.page.is_none());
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

fn seed_session(
    home: &std::path::Path,
    work: &std::path::Path,
    title: &str,
    prompt: &str,
) -> String {
    let store = SessionStore::open(home).unwrap();
    let meta = store.create_in(title, &work.display().to_string()).unwrap();
    if !prompt.is_empty() {
        store
            .append_event(
                &meta.id,
                MAIN_AGENT,
                "prompt_submitted",
                serde_json::json!({"text": prompt}),
            )
            .unwrap();
    }
    meta.id
}

#[test]
fn sessions_picker_shows_cards_search_scope_and_delete_confirm() {
    let dir = tempfile::tempdir().unwrap();
    let (home, work) = home_and_work(dir.path());
    let work2 = dir.path().join("other");
    std::fs::create_dir_all(&work2).unwrap();
    let id_a = seed_session(&home, &work, "New Session", "alpha work");
    let id_b = seed_session(&home, &work, "New Session", "beta work");
    let _id_c = seed_session(&home, &work2, "New Session", "gamma work");
    let mut app = App::new(AppState::load(home, work));
    trust(&mut app);
    app.state.session_id = Some(id_b.clone());

    submit(&mut app, "/sessions");
    let s = screen(&app);
    assert!(s.contains("Sessions  (type to search)"), "{s}");
    assert!(
        s.contains("↑↓ navigate · Ctrl+A all · Ctrl+X delete · Enter select · Esc cancel"),
        "{s}"
    );
    // Current session first (most recently updated), beta.
    assert!(s.contains("beta work"), "{s}");
    assert!(s.contains("← current"), "{s}");
    assert!(s.contains("› beta work"), "{s}");
    assert!(s.contains(&id_b), "{s}");
    assert!(s.contains("alpha work"), "{s}");
    // cwd scope hides the other-directory session.
    assert!(!s.contains("gamma work"), "{s}");

    // Type-to-search filters by title: "alpha" → only alpha row.
    type_line(&mut app, "alpha");
    let s = screen(&app);
    assert!(s.contains("Search: alpha"), "{s}");
    assert!(s.contains("alpha work"), "{s}");
    assert!(!s.contains("beta work"), "{s}");
    // Backspace clears one char; Esc clears the query but stays open.
    app.handle_key(&KeyEvent::new(KeyCode::Backspace));
    assert!(screen(&app).contains("Search: alph"));
    app.handle_key(&key_escape());
    assert!(app.page.is_some(), "Esc clears the query first");
    assert!(!screen(&app).contains("Search:"));
    // Esc again closes the picker.
    app.handle_key(&key_escape());
    assert!(app.page.is_none());

    // Reopen, toggle Ctrl+A → all sessions (includes other cwd).
    submit(&mut app, "/sessions");
    app.handle_key(&KeyEvent {
        code: KeyCode::Char('a'),
        ctrl: true,
        alt: false,
        shift: false,
    });
    let s = screen(&app);
    assert!(s.contains("All sessions"), "{s}");
    assert!(s.contains("Ctrl+A current cwd"), "{s}");
    assert!(s.contains("gamma work"), "{s}");
    let _ = id_a;

    // In all-sessions scope the other-cwd session (newest) is first; move
    // down to the current session (beta) before deleting.
    app.handle_key(&key_down());
    // Ctrl+X arms delete for the selected (current) row; n cancels.
    app.handle_key(&KeyEvent {
        code: KeyCode::Char('x'),
        ctrl: true,
        alt: false,
        shift: false,
    });
    let s = screen(&app);
    assert!(s.contains("Delete session \"beta work\"? [y/N]"), "{s}");
    app.handle_key(&key_char('n'));
    assert!(!screen(&app).contains("Delete session"));
    // Ctrl+X then y deletes the session and refreshes the list.
    app.handle_key(&KeyEvent {
        code: KeyCode::Char('x'),
        ctrl: true,
        alt: false,
        shift: false,
    });
    app.handle_key(&key_char('y'));
    let s = screen(&app);
    assert!(!s.contains("Delete session"), "{s}");
    let store = SessionStore::open(&app.state.home).unwrap();
    assert!(store.open_session(&id_b).is_err(), "beta deleted");
    assert!(store.open_session(&id_a).is_ok(), "alpha kept");
}

#[test]
fn selecting_a_session_resumes_and_replays_history() {
    let dir = tempfile::tempdir().unwrap();
    let (home, work) = home_and_work(dir.path());
    let id = seed_session(&home, &work, "New Session", "first prompt text");
    {
        let store = SessionStore::open(&home).unwrap();
        store
            .append_event(
                &id,
                MAIN_AGENT,
                "assistant_message",
                serde_json::json!({"text": "assistant reply text", "thinking": "pondering"}),
            )
            .unwrap();
        store
            .append_event(
                &id,
                MAIN_AGENT,
                "tool_call",
                serde_json::json!({"calls":[{"id":"c1","name":"Bash","args":{"command":"printf hi"}}]}),
            )
            .unwrap();
        store
            .append_event(
                &id,
                MAIN_AGENT,
                "tool_result",
                serde_json::json!({"call_id":"c1","name":"Bash","output":"hi","is_error":false}),
            )
            .unwrap();
    }
    // A newer, different session is current.
    let other = seed_session(&home, &work, "New Session", "other prompt");
    let mut app = App::new(AppState::load(
        dir.path().join("home"),
        dir.path().join("work"),
    ));
    trust(&mut app);
    app.state.session_id = Some(other);

    submit(&mut app, "/sessions");
    // Move down to the older session and select it.
    app.handle_key(&key_down());
    app.handle_key(&key_enter());
    assert!(app.page.is_none());
    assert_eq!(app.state.session_id.as_deref(), Some(id.as_str()));
    let s = screen(&app);
    assert!(s.contains("first prompt text"), "{s}");
    assert!(s.contains("assistant reply text"), "{s}");
    assert!(s.contains("pondering"), "{s}");
    assert!(s.contains("Ran a command"), "{s}");
    assert!(s.contains("printf hi"), "{s}");
    assert!(s.contains(&format!("Resumed session ({id}).")), "{s}");
    assert!(!s.contains("other prompt"), "old transcript cleared: {s}");
}

#[test]
fn title_and_fork_commands_work() {
    let dir = tempfile::tempdir().unwrap();
    let (home, work) = home_and_work(dir.path());
    let mut app = App::new(AppState::load(home.clone(), work.clone()));
    trust(&mut app);
    // Create a session lazily with a prompt, then /title sets a custom title.
    type_line(&mut app, "hello");
    app.handle_key(&key_enter());
    let id = app.state.session_id.clone().expect("session created");
    submit(&mut app, "/title Release notes");
    let store = SessionStore::open(&home).unwrap();
    let meta = store.open_session(&id).unwrap();
    assert_eq!(meta.title, "Release notes");
    assert!(meta.custom_title);
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Session title set to: Release notes"))
    );
    // Bare /title shows the current title.
    submit(&mut app, "/title");
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text == "Session title: Release notes"),
        "{:?}",
        app.transcript
    );
    // /fork creates a copy without switching to it.
    submit(&mut app, "/fork");
    assert_eq!(app.state.session_id.as_deref(), Some(id.as_str()));
    let sessions = store.list().unwrap();
    assert_eq!(sessions.len(), 2, "{sessions:?}");
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Session forked") && t.text.contains("omnicode --resume")),
        "{:?}",
        app.transcript
    );
}

#[test]
fn startup_resume_and_continue_flags_resume_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let (home, work) = home_and_work(dir.path());
    let older = seed_session(&home, &work, "New Session", "older prompt");
    std::thread::sleep(std::time::Duration::from_millis(20));
    let newer = seed_session(&home, &work, "New Session", "newer prompt");

    // --continue resumes the most recent session for the workspace.
    let mut app = App::new(AppState::load(home.clone(), work.clone()));
    app.apply_startup(None, true);
    trust(&mut app);
    assert_eq!(app.state.session_id.as_deref(), Some(newer.as_str()));
    let s = screen(&app);
    assert!(s.contains("newer prompt"), "{s}");
    assert!(s.contains("Resumed session"), "{s}");

    // Trust is remembered: a new App on the same folder skips the gate and
    // applies --resume <id> immediately.
    let mut app2 = App::new(AppState::load(home.clone(), work.clone()));
    assert!(app2.page.is_none(), "trusted folder skips the gate");
    app2.apply_startup(Some(older.clone()), false);
    assert_eq!(app2.state.session_id.as_deref(), Some(older.as_str()));
    assert!(screen(&app2).contains("older prompt"));

    // bare --resume opens the picker: on an untrusted fresh folder after the
    // trust gate; on a trusted folder immediately.
    let dir3 = tempfile::tempdir().unwrap();
    let (home3, work3) = home_and_work(dir3.path());
    seed_session(&home3, &work3, "New Session", "seed prompt");
    let mut app3 = App::new(AppState::load(home3, work3));
    app3.apply_startup(Some(String::new()), false);
    app3.handle_key(&key_enter()); // trust gate → picker replaces it
    assert!(app3.state.trusted);
    assert!(app3.page.is_some(), "picker page open");
    let s = screen(&app3);
    assert!(s.contains("Sessions  (type to search)"), "{s}");

    let mut app4 = App::new(AppState::load(home, work));
    assert!(app4.page.is_none(), "trusted folder skips the gate");
    app4.apply_startup(Some(String::new()), false);
    assert!(app4.page.is_some(), "picker opens immediately when trusted");
}

#[test]
fn resume_from_another_work_dir_prints_the_switch_command() {
    let dir = tempfile::tempdir().unwrap();
    let (home, work) = home_and_work(dir.path());
    let other = dir.path().join("other-project");
    std::fs::create_dir_all(&other).unwrap();
    let id = seed_session(&home, &other, "New Session", "elsewhere prompt");
    let mut app = App::new(AppState::load(home, work));
    trust(&mut app);
    app.state.session_id = None;
    // Switch to all-sessions scope and select the other-cwd session.
    submit(&mut app, "/sessions");
    app.handle_key(&KeyEvent {
        code: KeyCode::Char('a'),
        ctrl: true,
        alt: false,
        shift: false,
    });
    app.handle_key(&key_enter());
    assert!(app.page.is_none());
    assert!(app.state.session_id.is_none(), "did not switch sessions");
    let s = screen(&app);
    assert!(
        s.contains("Current session is in a different working directory."),
        "{s}"
    );
    assert!(s.contains("omnicode --resume"), "{s}");
    assert!(s.contains(&id), "{s}");
}
