//! `/add-dir` and `/restore` TUI commands (spec 0023a).

use std::fs;

use omnicode_sdk::history::{HistoryStore, TurnRecorder};
use omnicode_sdk::{MAIN_AGENT, SessionStore};
use omnicode_tui::App;
use omnicode_tui::state::AppState;

fn screen(app: &App) -> String {
    app.render_lines(110, 44)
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
fn add_dir_command_persists_path_and_lists_it() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    let extra = dir.path().join("extra");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&extra).unwrap();
    fs::write(
        home.join("config.toml"),
        "[model]\nprovider = \"anthropic\"\n",
    )
    .unwrap();
    let mut app = App::new(AppState::load(home, work.clone()));
    app.handle_key(&omnicode_tui::keys::key_enter());
    assert!(omnicode_tui::commands::find("add-dir").is_some());
    assert!(omnicode_tui::commands::find("restore").is_some());

    app.dispatch_slash("/add-dir ../extra");
    let text = screen(&app);
    assert!(text.contains("Added workspace directory"), "{text}");
    let local = fs::read_to_string(work.join(".omnicode/local.toml")).unwrap();
    assert!(local.contains("additional_dirs"), "{local}");
    app.dispatch_slash("/add-dir list");
    let text = screen(&app);
    assert!(text.contains("extra"), "{text}");
}

#[test]
fn restore_command_gates_flag_and_restores_history() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    // Disabled by default.
    fs::write(
        home.join("config.toml"),
        "[model]\nprovider = \"anthropic\"\n",
    )
    .unwrap();
    let mut app = App::new(AppState::load(home.clone(), work.clone()));
    app.handle_key(&omnicode_tui::keys::key_enter());
    app.dispatch_slash("/restore");
    let text = screen(&app);
    assert!(text.contains("Restore is disabled"), "{text}");
    drop(app);

    // Enable the flag and seed one recorded turn.
    fs::write(
        home.join("config.toml"),
        "[experimental]\nfile_restore = true\n[model]\nprovider = \"anthropic\"\n",
    )
    .unwrap();
    let store = SessionStore::open(&home).unwrap();
    let meta = store
        .create_in("history", &work.display().to_string())
        .unwrap();
    let file = work.join("notes.txt");
    fs::write(&file, "before\n").unwrap();
    let history = HistoryStore::for_session(&home, &meta.id);
    let recorder = TurnRecorder::new(history, 1, &work);
    recorder.before_write(&file.to_string_lossy()).unwrap();
    fs::write(&file, "after\n").unwrap();
    recorder.finish().unwrap();

    let mut app = App::new(AppState::load(home, work.clone()));
    app.handle_key(&omnicode_tui::keys::key_enter());
    app.state.session_id = Some(meta.id.clone());
    app.dispatch_slash("/restore 1");
    assert_eq!(fs::read_to_string(&file).unwrap(), "before\n");
    let text = screen(&app);
    assert!(text.contains("Restored turn 1"), "{text}");
    let events = SessionStore::open(store.home())
        .unwrap()
        .records(&meta.id, MAIN_AGENT)
        .unwrap();
    assert!(events.iter().any(|event| event.kind == "file_restored"));
}
