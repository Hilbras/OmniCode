//! Terminal swarm UI parity tests against the old TUI:
//! exact markers, start-permission prompt layout/cancel, idle-only gating.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};

use omnicode_config::PermissionMode;
use omnicode_tui::App;
use omnicode_tui::keys::{key_char, key_enter, key_escape};
use omnicode_tui::state::AppState;
use omnicode_tui::theme::Palette;
use omnicode_tui::transcript::CompactionView;

fn app_in(dir: &std::path::Path) -> App {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let state = AppState::load(home, work);
    let mut app = App::new(state);
    app.handle_key(&key_enter());
    assert!(app.state.trusted);
    app
}

fn type_line(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(&key_char(c));
    }
}

fn lines(app: &App) -> Vec<String> {
    let mut all = Vec::new();
    for line in app.render_lines(100, 44) {
        let mut text = String::new();
        for span in &line.spans {
            text.push_str(&span.content);
        }
        all.push(text);
    }
    all
}

#[test]
fn swarm_markers_render_exact_bullet_and_tones() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.state.permission_mode = PermissionMode::Auto;
    let palette = Palette::dark();

    app.dispatch_slash("/swarm on");
    assert!(app.state.swarm_mode);
    let rendered = app.render_lines(100, 34);
    let active = rendered
        .iter()
        .find(|line| {
            line.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
                == "● Swarm activated"
        })
        .expect("exact `● Swarm activated` line");
    assert_eq!(active.spans[0].style.fg, Some(palette.success));
    assert!(
        active.spans[0]
            .style
            .add_modifier
            .contains(ratatui::style::Modifier::BOLD)
    );
    assert!(
        !lines(&app).iter().any(|l| l == " ● Swarm activated"),
        "old marker has no leading space"
    );

    app.dispatch_slash("/swarm off");
    let rendered = app.render_lines(100, 34);
    let inactive = rendered
        .iter()
        .find(|line| {
            line.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
                == "● Swarm deactivated"
        })
        .expect("exact `● Swarm deactivated` line");
    assert_eq!(inactive.spans[0].style.fg, Some(palette.text_dim));
    assert!(
        inactive.spans[0]
            .style
            .add_modifier
            .contains(ratatui::style::Modifier::BOLD)
    );
}

#[test]
fn swarm_start_prompt_matches_old_copy_indent_and_cancel_restore() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.state.permission_mode = PermissionMode::Manual;
    app.state.model_alias = "local/test-model".into();
    type_line(&mut app, "/swarm Ship feature X");
    app.handle_key(&key_enter());
    let rendered = lines(&app);
    assert!(
        rendered
            .iter()
            .any(|l| l == "  Start a swarm task with approvals on?"),
        "{rendered:#?}"
    );
    // Old notice lines are one column in the page (plus the inline gutter).
    assert!(
        rendered
            .iter()
            .any(|l| l.starts_with("  Always Ask mode asks you")),
        "{rendered:#?}"
    );
    // Old option labels use `  <pointer> ` and descriptions use 4 leading spaces.
    assert!(
        rendered
            .iter()
            .any(|l| l == "   ❯ Switch to Never Ask and start"),
        "{rendered:#?}"
    );
    assert!(
        rendered
            .iter()
            .any(|l| l.starts_with("     Best for swarm tasks.")),
        "{rendered:#?}"
    );
    assert!(
        rendered
            .iter()
            .any(|l| l.contains("Switch to Ask When Needed and start")),
        "{rendered:#?}"
    );
    assert!(
        rendered.iter().any(|l| l.contains("Start in Always Ask")),
        "{rendered:#?}"
    );
    // Esc cancels and returns the exact command to the editor.
    app.handle_key(&key_escape());
    assert!(app.page.is_none());
    assert_eq!(app.draft, "/swarm Ship feature X");
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Swarm task not started."))
    );

    // `/swarm on` in Manual mode uses the mode-not-enabled cancel status.
    app.draft.clear();
    app.cursor = 0;
    type_line(&mut app, "/swarm on");
    app.handle_key(&key_enter());
    app.handle_key(&key_escape());
    assert_eq!(app.draft, "/swarm on");
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Swarm mode not enabled."))
    );
}

#[test]
fn swarm_is_refused_while_compacting_and_restores_draft() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    let (_tx, rx) = mpsc::channel();
    app.active_compaction = Some(omnicode_tui::compaction_live::ActiveCompaction {
        rx,
        cancel: Arc::new(AtomicBool::new(false)),
        transcript_index: app.transcript.len(),
        instruction: None,
    });
    app.add_transcript(
        omnicode_tui::TranscriptKind::Compaction(CompactionView::running(None)),
        String::new(),
    );
    assert!(app.is_compacting());
    app.dispatch_slash("/swarm on");
    assert!(!app.state.swarm_mode);
    assert!(
        app.transcript.iter().any(|t| t.text
            == "Error: Cannot /swarm while compacting — wait for compaction to finish first."),
        "{:?}",
        app.transcript
    );
    assert_eq!(app.draft, "/swarm on");
    assert_eq!(app.cursor, "/swarm on".len());
    // Esc still cancels compaction after the rejected command is restored.
    app.handle_key(&key_escape());
    assert!(!app.is_compacting());
}

#[test]
fn swarm_marker_truncates_to_screen_width() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.state.permission_mode = PermissionMode::Auto;
    app.dispatch_slash("/swarm on");
    let marker = app
        .render_lines(10, 30)
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.clone())
                .collect::<String>()
        })
        .find(|line| line.starts_with('●'))
        .expect("marker line");
    assert!(marker.chars().count() <= 10, "{marker:?}");
    assert!(marker.ends_with('…'), "{marker:?}");
}
