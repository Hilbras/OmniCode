//! `/init`, `/export-md`, `/export-debug-zip` and `/copy` (spec 0028a).

use std::fs;

use omnicode_sdk::{MAIN_AGENT, SessionStore};
use omnicode_tui::export_cmds::{INIT_PROMPT, osc52_copy_sequence};
use omnicode_tui::keys::key_enter;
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

fn last_text(app: &App) -> String {
    app.transcript
        .last()
        .map(|item| item.text.clone())
        .unwrap_or_default()
}

fn base_config() -> &'static str {
    "[model]\nprovider = \"anthropic\"\nmodel = \"anthropic/alpha\"\neffort = \"high\"\n\n[permissions]\nmode = \"auto\"\n"
}

#[test]
fn init_export_copy_and_extensions() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    fs::write(home.join("config.toml"), base_config()).unwrap();
    let mut app = App::new(AppState::load(home.clone(), work.clone()));
    app.handle_key(&key_enter());

    // /init submits the AGENTS.md prompt.
    app.dispatch_slash("/init");
    assert!(
        app.transcript
            .iter()
            .any(|item| item.kind == TranscriptKind::User && item.text == INIT_PROMPT)
    );
    assert!(app.state.session_id.is_some());
    fs::write(work.join("AGENTS.md"), "# Existing\n").unwrap();
    app.dispatch_slash("/init");
    assert!(last_text(&app).contains("AGENTS.md already exists."));

    // Seed session events for export/copy.
    let store = SessionStore::open(&home).unwrap();
    let meta = store
        .create_in("Export Test", &work.display().to_string())
        .unwrap();
    let id = meta.id.clone();
    store
        .append_event(
            &id,
            MAIN_AGENT,
            "prompt_submitted",
            json!({"text": "hello prompt"}),
        )
        .unwrap();
    store
        .append_event(
            &id,
            MAIN_AGENT,
            "assistant_message",
            json!({"text": "hello answer"}),
        )
        .unwrap();
    app.state.session_id = Some(id.clone());

    app.dispatch_slash("/export-md");
    let short: String = id.chars().take(8).collect();
    let default_md = work.join(format!("omnicode-{short}.md"));
    let md = fs::read_to_string(&default_md).unwrap();
    assert!(md.contains("# Export Test"), "{md}");
    assert!(md.contains("## User\n\nhello prompt"), "{md}");
    assert!(md.contains("## Assistant\n\nhello answer"), "{md}");
    assert!(last_text(&app).contains("Exported Markdown to"));

    app.dispatch_slash("/export report.md");
    assert!(work.join("report.md").exists());
    app.dispatch_slash("/export-debug-zip");
    let zips: Vec<_> = fs::read_dir(&work)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("omnicode-debug-") && name.ends_with(".zip"))
        })
        .collect();
    assert_eq!(zips.len(), 1);
    assert!(fs::metadata(&zips[0]).unwrap().len() > 0);

    assert_eq!(osc52_copy_sequence("hi"), "\x1b]52;c;aGk=\x07");
    app.add_transcript(TranscriptKind::Assistant, "first answer");
    app.add_transcript(TranscriptKind::Assistant, "second answer");
    app.dispatch_slash("/copy");
    assert!(last_text(&app).contains("Copied to clipboard."));
    app.dispatch_slash("/copy all");
    assert!(last_text(&app).contains("Copied to clipboard."));

    let dir2 = tempfile::tempdir().unwrap();
    let mut fresh = app_in(dir2.path());
    fresh.dispatch_slash("/copy");
    assert!(
        fresh
            .transcript
            .iter()
            .any(|item| item.text == "Nothing to copy.")
    );
}
