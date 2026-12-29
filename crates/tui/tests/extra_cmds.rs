//! Extra slash commands: `/usage` box, `/undo`, `/compact`, `/btw`.

use omnicode_sdk::{MAIN_AGENT, SessionStore};
use omnicode_tui::App;
use omnicode_tui::keys::{key_char, key_enter};
use omnicode_tui::state::AppState;

fn app_in(dir: &std::path::Path) -> App {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let state = AppState::load(home, work);
    let mut app = App::new(state);
    app.handle_key(&key_enter());
    app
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
    app.render_lines(110, 44)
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

fn seed_session(home: &std::path::Path, work: &std::path::Path) -> String {
    let store = SessionStore::open(home).unwrap();
    let meta = store
        .create_in("New Session", &work.display().to_string())
        .unwrap();
    let id = meta.id.clone();
    for (kind, payload) in [
        (
            "prompt_submitted",
            serde_json::json!({"text": "first prompt"}),
        ),
        (
            "assistant_message",
            serde_json::json!({"text": "first reply", "usage": {"input_tokens": 100, "output_tokens": 20, "cache_read_tokens": 300, "cache_write_tokens": 0}}),
        ),
        (
            "note",
            serde_json::json!({"turn_outcome": "completed", "steps": 1}),
        ),
        (
            "prompt_submitted",
            serde_json::json!({"text": "second prompt"}),
        ),
        (
            "assistant_message",
            serde_json::json!({"text": "second reply", "usage": {"input_tokens": 50, "output_tokens": 10}}),
        ),
    ] {
        store.append_event(&id, MAIN_AGENT, kind, payload).unwrap();
    }
    id
}

#[test]
fn usage_command_renders_usage_box_with_totals_and_context() {
    let dir = tempfile::tempdir().unwrap();
    let app_dir = dir.path();
    let home = app_dir.join("home");
    let work = app_dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let id = seed_session(&home, &work);
    let mut app = App::new(AppState::load(home, work));
    app.handle_key(&key_enter());
    app.state.session_id = Some(id);
    app.state.model_alias = "local/test-model".into();
    app.state.context_tokens = 120_000;
    app.state.max_context_tokens = 200_000;
    submit(&mut app, "/usage");
    let s = screen(&app);
    assert!(s.contains("╭ Usage"), "{s}");
    assert!(s.contains("Session usage"), "{s}");
    assert!(s.contains("Session stats"), "{s}");
    assert!(s.contains("Turns  2 turns"), "{s}");
    assert!(s.contains("Context window"), "{s}");
    assert!(s.contains("60%"), "{s}"); // ceil(120000/200000*100)
    assert!(s.contains("120k / 200k"), "{s}");
    assert!(s.contains("cache hit"), "{s}");
}

#[test]
fn usage_command_without_session_shows_empty_usage() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    submit(&mut app, "/usage");
    let s = screen(&app);
    assert!(s.contains("No token usage recorded yet."), "{s}");
    assert!(s.contains("no context window declared"), "{s}");
}

#[test]
fn undo_command_undoes_last_prompt_and_updates_transcript() {
    let dir = tempfile::tempdir().unwrap();
    let app_dir = dir.path();
    let home = app_dir.join("home");
    let work = app_dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let id = seed_session(&home, &work);
    let mut app = App::new(AppState::load(home.clone(), work));
    app.handle_key(&key_enter());
    app.state.session_id = Some(id.clone());
    // Replay by continuing via the store: set transcript directly.
    app.add_transcript(omnicode_tui::TranscriptKind::User, "first prompt");
    app.add_transcript(omnicode_tui::TranscriptKind::Assistant, "first reply");
    app.add_transcript(omnicode_tui::TranscriptKind::User, "second prompt");
    app.add_transcript(omnicode_tui::TranscriptKind::Assistant, "second reply");
    submit(&mut app, "/undo");
    let store = SessionStore::open(&home).unwrap();
    let events = store.records(&id, MAIN_AGENT).unwrap();
    assert!(
        events.iter().any(|e| e.kind == "session_undone"),
        "session_undone recorded"
    );
    let s = screen(&app);
    assert!(s.contains("first prompt"), "{s}");
    assert!(!s.contains("second prompt"), "{s}");
    assert!(!s.contains("second reply"), "{s}");
}

#[test]
fn undo_nothing_to_undo_and_invalid_count_messages() {
    let dir = tempfile::tempdir().unwrap();
    let app_dir = dir.path();
    let home = app_dir.join("home");
    let work = app_dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let id = seed_session(&home, &work);
    let mut app = App::new(AppState::load(home.clone(), work));
    app.handle_key(&key_enter());
    app.state.session_id = Some(id);
    submit(&mut app, "/undo 5");
    assert!(
        app.transcript.iter().any(|t| t
            .text
            .contains("Cannot undo 5 prompts; only 2 can be undone")),
        "{:?}",
        app.transcript
    );
    submit(&mut app, "/undo abc");
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Usage: /undo [count]")),
        "{:?}",
        app.transcript
    );
}

#[test]
fn compact_without_model_records_request_note() {
    let dir = tempfile::tempdir().unwrap();
    let app_dir = dir.path();
    let home = app_dir.join("home");
    let work = app_dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let id = seed_session(&home, &work);
    let mut app = App::new(AppState::load(home.clone(), work));
    app.handle_key(&key_enter());
    app.state.session_id = Some(id.clone());
    submit(&mut app, "/compact keep the API notes");
    // The worker runs async: tick until the block settles.
    assert!(app.is_compacting(), "compaction block should be running");
    let done = std::time::Instant::now();
    while app.is_compacting() && done.elapsed().as_secs() < 5 {
        app.tick(1_000);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!app.is_compacting());
    let store = SessionStore::open(&home).unwrap();
    let events = store.records(&id, MAIN_AGENT).unwrap();
    assert!(
        events
            .iter()
            .any(|e| e.kind == "note" && e.payload["compact_requested"] == true),
        "{events:?}"
    );
    let s = screen(&app);
    assert!(s.contains("Compaction complete"), "{s}");
    assert!(s.contains("keep the API notes"), "{s}");
}

#[test]
fn btw_requires_question_and_model() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    submit(&mut app, "/btw");
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Provide a question for /btw")),
        "{:?}",
        app.transcript
    );
    submit(&mut app, "/btw why does the build fail?");
    // No model alias → LLM not set error.
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("LLM not set") || t.text.contains("Failed to start /btw")),
        "{:?}",
        app.transcript
    );
}

#[test]
fn hidden_prompt_submitted_is_skipped_on_replay() {
    use omnicode_sdk::events::SdkEvent;
    let ev = |kind: &str, payload: serde_json::Value| SdkEvent {
        seq: 1,
        kind: kind.into(),
        ts: 0,
        session_id: "s".into(),
        agent_id: "main".into(),
        payload,
        hash: String::new(),
    };
    let replayed = omnicode_tui::pages::sessions_replay::replay_for_test(&[
        ev("prompt_submitted", serde_json::json!({"text": "visible"})),
        ev(
            "prompt_submitted",
            serde_json::json!({"text": "Continue working toward the active goal.", "hidden": true}),
        ),
    ]);
    assert_eq!(replayed.len(), 1);
    assert_eq!(replayed[0].1, "visible");
}

#[test]
fn compact_preview_and_here_modes_parse_without_mutation() {
    let dir = tempfile::tempdir().unwrap();
    let app_dir = dir.path();
    let home = app_dir.join("home");
    let work = app_dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let id = seed_session(&home, &work);
    let before = SessionStore::open(&home)
        .unwrap()
        .records(&id, MAIN_AGENT)
        .unwrap()
        .len();
    let mut app = App::new(AppState::load(home.clone(), work));
    app.handle_key(&key_enter());
    app.state.session_id = Some(id.clone());

    // Preview is side-effect-free: no worker starts and no events are written.
    submit(&mut app, "/compact here 1 --preview focus tests");
    assert!(!app.is_compacting(), "preview must not start compaction");
    let s = screen(&app);
    assert!(s.contains("Preview — no changes made."), "{s}");
    assert!(s.contains("Would compress 2 of 4 message(s)"), "{s}");
    assert!(
        s.contains("Boundary: keeping the last 1 exchange(s) (2 message(s)) verbatim."),
        "{s}"
    );
    assert!(s.contains("Focus topic: \"focus tests\""), "{s}");
    let after = SessionStore::open(&home)
        .unwrap()
        .records(&id, MAIN_AGENT)
        .unwrap()
        .len();
    assert_eq!(after, before, "preview must not write durable events");

    // `here N` + `--aggressive` run through the worker and record the parsed modes.
    submit(&mut app, "/compact here 1 --aggressive");
    assert!(app.is_compacting());
    let done = std::time::Instant::now();
    while app.is_compacting() && done.elapsed().as_secs() < 5 {
        app.tick(1_000);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!app.is_compacting());
    let events = SessionStore::open(&home)
        .unwrap()
        .records(&id, MAIN_AGENT)
        .unwrap();
    let note = events
        .iter()
        .rev()
        .find(|e| e.kind == "note" && e.payload["compact_requested"] == true)
        .expect("compact_requested note");
    assert_eq!(note.payload["partial"], true);
    assert_eq!(note.payload["keep_last"], 1);
    assert_eq!(note.payload["aggressive"], true);
    let s = screen(&app);
    assert!(s.contains("Compaction complete"), "{s}");
    assert!(s.contains("here 1 --aggressive"), "{s}");
}
