//! Keybinding surface (spec 0028b): shortcut table, newline shortcuts, input
//! undo, Esc Esc undo selector, Ctrl-G editor and double-press exit.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use omnicode_sdk::{MAIN_AGENT, SessionStore};
use omnicode_tui::keys::{
    KeyCode, KeyEvent, key_char, key_ctrl, key_end, key_enter, key_escape, key_home, key_newline,
    key_page_down,
};
use omnicode_tui::pages::Page;
use omnicode_tui::state::AppState;
use omnicode_tui::{App, TranscriptKind};
use serde_json::json;

fn app_in(dir: &std::path::Path) -> App {
    let home = dir.join("home");
    let work = dir.join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let mut app = App::new(AppState::load(home, work));
    app.handle_key(&key_enter());
    assert!(app.state.trusted);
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

fn type_line(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(&key_char(c));
    }
}

fn last_text(app: &App) -> String {
    app.transcript
        .last()
        .map(|item| item.text.clone())
        .unwrap_or_default()
}

#[test]
fn keybinding_table_documents_all_shortcuts_and_help_pager() {
    use omnicode_tui::keybindings::{SHORTCUTS, describe};
    let required = [
        "Shift-Tab",
        "Shift-Enter / Ctrl-J",
        "Ctrl-G",
        "Ctrl--",
        "Esc Esc",
        "Ctrl-O",
        "Ctrl-T",
        "Ctrl-S",
        "Ctrl-C",
        "Ctrl-D",
        "Ctrl-B",
        "Ctrl-P / Ctrl-N",
        "Ctrl-E",
        "Esc",
        "Enter",
        "Tab",
    ];
    for keys in required {
        assert!(describe(keys).is_some(), "missing shortcut {keys}");
    }
    let mut seen = std::collections::BTreeSet::new();
    for binding in SHORTCUTS {
        assert!(
            seen.insert(binding.keys),
            "duplicate shortcut {}",
            binding.keys
        );
        assert!(!binding.description.is_empty());
    }

    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.dispatch_slash("/help");
    let top = render(&app);
    assert!(top.contains("Shift-Enter / Ctrl-J"), "{top}");
    assert!(top.contains("Esc Esc"), "{top}");
    assert!(top.contains("Ctrl--"), "{top}");
    assert!(top.contains("Ctrl-G"), "{top}");

    // Help pager: End/G tail, Home/g top, PageDown advances.
    app.handle_key(&key_end());
    let tail = render(&app);
    assert!(tail.contains("/yolo"), "{tail}");
    app.handle_key(&key_home());
    let top = render(&app);
    assert!(top.contains("/add-dir"), "{top}");
    app.handle_key(&key_char('G'));
    assert!(render(&app).contains("/yolo"));
    app.handle_key(&key_char('g'));
    assert!(render(&app).contains("/add-dir"));
    app.handle_key(&key_page_down());
    assert!(!render(&app).contains("Sure, Omnicode is ready to help!"));
}

#[test]
fn newline_shortcuts_and_input_undo() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    type_line(&mut app, "ab");
    app.handle_key(&key_newline());
    assert_eq!(app.draft, "ab\n");
    assert_eq!(app.cursor, 3);
    type_line(&mut app, "cd");
    assert_eq!(app.draft, "ab\ncd");
    app.handle_key(&key_ctrl('j'));
    assert_eq!(app.draft, "ab\ncd\n");
    // Shift-Enter event form inserts a newline rather than submitting.
    let shift_enter = KeyEvent {
        code: KeyCode::Enter,
        ctrl: false,
        alt: false,
        shift: true,
    };
    app.handle_key(&shift_enter);
    assert_eq!(app.draft, "ab\ncd\n\n");
    assert!(app.state.session_id.is_none());

    // Ctrl-- undoes edits one snapshot at a time.
    for _ in 0..7 {
        app.handle_key(&key_ctrl('-'));
    }
    assert_eq!(app.draft, "");
    app.handle_key(&key_ctrl('-'));

    // Paste is undoable too.
    app.handle_paste("hello");
    assert_eq!(app.draft, "hello");
    app.handle_key(&key_ctrl('-'));
    assert_eq!(app.draft, "");

    // Ctrl-J is normalized from crossterm as a ctrl-j char; Shift-Enter maps
    // to KeyCode::Newline.
    use omnicode_tui::{from_crossterm, keys::KeyCode as K};
    let from_ct = ratatui::crossterm::event::KeyEvent::new(
        ratatui::crossterm::event::KeyCode::Enter,
        ratatui::crossterm::event::KeyModifiers::SHIFT,
    );
    assert_eq!(from_crossterm(from_ct).unwrap().code, K::Newline);
}

#[test]
fn ctrl_g_runs_external_editor_from_editor_env() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("edit.sh");
    fs::write(
        &script,
        "#!/bin/sh\nprintf ' EDITED' >> \"$OMNICODE_EDITOR_FILE\"\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let script_str = script.display().to_string();

    let old_visual = std::env::var("VISUAL").ok();
    let old_editor = std::env::var("EDITOR").ok();
    unsafe {
        std::env::remove_var("VISUAL");
        std::env::set_var("EDITOR", &script_str);
    }

    let mut app = app_in(dir.path());
    type_line(&mut app, "draft");
    app.handle_key(&key_ctrl('g'));
    assert_eq!(app.draft, "draft EDITED");
    assert!(last_text(&app).contains("Updated input from editor."));
    app.handle_key(&key_ctrl('-'));
    assert_eq!(app.draft, "draft");

    // No editor configured: clear env and verify the error transcript.
    unsafe {
        std::env::set_var("EDITOR", "");
        std::env::set_var("VISUAL", "");
    }
    app.handle_key(&key_ctrl('g'));
    assert!(last_text(&app).contains("No editor configured"));

    unsafe {
        match old_visual {
            Some(value) => std::env::set_var("VISUAL", value),
            None => std::env::remove_var("VISUAL"),
        }
        match old_editor {
            Some(value) => std::env::set_var("EDITOR", value),
            None => std::env::remove_var("EDITOR"),
        }
    }
}

#[test]
fn esc_esc_opens_undo_selector_and_undoes_selected_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let store = SessionStore::open(&home).unwrap();
    let meta = store
        .create_in("undo", &work.display().to_string())
        .unwrap();
    for (kind, payload) in [
        ("prompt_submitted", json!({"text": "first prompt"})),
        ("assistant_message", json!({"text": "first reply"})),
        ("prompt_submitted", json!({"text": "second prompt"})),
        ("assistant_message", json!({"text": "second reply"})),
    ] {
        store
            .append_event(&meta.id, MAIN_AGENT, kind, payload)
            .unwrap();
    }
    let mut app = App::new(AppState::load(home.clone(), work));
    app.handle_key(&key_enter());
    app.state.session_id = Some(meta.id.clone());
    app.add_transcript(TranscriptKind::User, "first prompt");
    app.add_transcript(TranscriptKind::User, "second prompt");

    // First Esc on idle empty draft does nothing; second opens the selector.
    assert!(!app.handle_key(&key_escape()));
    assert!(app.page.is_none());
    app.handle_key(&key_escape());
    assert!(matches!(app.page, Some(Page::UndoSelector(_))));
    let screen = render(&app);
    assert!(screen.contains("Undo"), "{screen}");
    assert!(screen.contains("first prompt"), "{screen}");
    assert!(screen.contains("second prompt"), "{screen}");
    assert!(screen.contains("(2 turns)"), "{screen}");

    // Down selects the second prompt (1 turn), Enter undoes it.
    app.handle_key(&omnicode_tui::keys::key_down());
    app.handle_key(&key_enter());
    assert!(app.page.is_none());
    let events = SessionStore::open(&home)
        .unwrap()
        .records(&meta.id, MAIN_AGENT)
        .unwrap();
    let undone = events
        .iter()
        .filter(|event| event.kind == "session_undone")
        .count();
    assert_eq!(undone, 1);
    assert!(
        !render(&app).contains("second prompt"),
        "undone prompt removed from transcript"
    );
}

#[test]
fn esc_esc_without_prompts_reports_nothing_to_undo() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.handle_key(&key_escape());
    app.handle_key(&key_escape());
    assert!(app.page.is_none());
    assert!(last_text(&app).contains("Nothing to undo."));
}

#[test]
fn ctrl_d_requires_double_press_and_honours_empty_draft() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.handle_key(&key_ctrl('d'));
    assert!(!app.exit);
    assert!(last_text(&app).contains("Press Ctrl+D again to exit"));
    assert_eq!(
        app.transient_hint().as_deref(),
        Some("Press Ctrl+D again to exit")
    );
    app.handle_key(&key_ctrl('d'));
    assert!(app.exit);

    // Non-empty draft: Ctrl-D does not exit and leaves the draft intact.
    let dir2 = tempfile::tempdir().unwrap();
    let mut app2 = app_in(dir2.path());
    type_line(&mut app2, "text");
    app2.handle_key(&key_ctrl('d'));
    assert!(!app2.exit);
    assert_eq!(app2.draft, "text");
}
