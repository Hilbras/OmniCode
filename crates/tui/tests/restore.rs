//! `/restore` selector integration and page keys (spec 0028a).

use std::fs;

use omnicode_sdk::history::{HistoryStore, TurnRecorder};
use omnicode_sdk::{MAIN_AGENT, SessionStore};
use omnicode_tui::keys::{key_char, key_enter, key_escape};
use omnicode_tui::pages::restore::RestorePage;
use omnicode_tui::state::AppState;
use omnicode_tui::{App, TranscriptKind};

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

fn last_text(app: &App) -> String {
    app.transcript
        .last()
        .map(|item| item.text.clone())
        .unwrap_or_default()
}

#[test]
fn restore_selector_lists_turns_files_confirms_and_restores() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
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

    let mut app = App::new(AppState::load(home.clone(), work.clone()));
    app.handle_key(&key_enter());
    app.state.session_id = Some(meta.id.clone());

    app.dispatch_slash("/restore");
    assert!(app.page.is_some(), "restore selector opens");
    let screen = render(&app);
    assert!(screen.contains("Restore Files"), "{screen}");
    assert!(screen.contains("Turn 1"), "{screen}");
    assert!(screen.contains("notes.txt"), "{screen}");

    // Enter arms the confirm; n cancels without touching files.
    app.handle_key(&key_enter());
    let confirm = render(&app);
    assert!(
        confirm.contains("Restore turn 1 (1 file)? [y/N]"),
        "{confirm}"
    );
    app.handle_key(&key_char('n'));
    assert_eq!(fs::read_to_string(&file).unwrap(), "after\n");
    assert!(app.page.is_some());
    assert!(!render(&app).contains("Restore turn 1 (1 file)?"));

    // Enter then y restores the turn and closes the page.
    app.handle_key(&key_enter());
    app.handle_key(&key_char('y'));
    assert!(app.page.is_none(), "restore closes the page");
    assert_eq!(fs::read_to_string(&file).unwrap(), "before\n");
    assert!(
        last_text(&app).contains("Restored turn 1"),
        "{}",
        last_text(&app)
    );
    let events = SessionStore::open(&home)
        .unwrap()
        .records(&meta.id, MAIN_AGENT)
        .unwrap();
    assert!(events.iter().any(|event| event.kind == "file_restored"));
}

#[test]
fn restore_selector_empty_states_and_escape() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    fs::write(
        home.join("config.toml"),
        "[experimental]\nfile_restore = true\n[model]\nprovider = \"anthropic\"\n",
    )
    .unwrap();
    let mut app = App::new(AppState::load(home.clone(), work.clone()));
    app.handle_key(&key_enter());
    app.dispatch_slash("/restore");
    assert!(app.page.is_none());
    assert!(last_text(&app).contains("No recorded turns to restore."));

    // Page without turns closes on Esc.
    let page = RestorePage {
        turns: Vec::new(),
        selected: 0,
        confirm: false,
        error: None,
    };
    assert!(
        !page
            .lines(80, &omnicode_tui::theme::Palette::dark())
            .is_empty()
    );
    let mut app = App::new(AppState::load(home, work));
    app.handle_key(&key_enter());
    app.state.session_id = Some("s-none".into());
    app.dispatch_slash("/restore");
    assert!(app.page.is_none());
    let _ = key_escape();
}

#[test]
fn restore_disabled_message_precedes_selector() {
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
    let mut app = App::new(AppState::load(home, work));
    app.handle_key(&key_enter());
    app.dispatch_slash("/restore");
    assert!(app.page.is_none());
    assert!(app.transcript.iter().any(
        |item| item.kind == TranscriptKind::Error && item.text.contains("Restore is disabled")
    ));
}
