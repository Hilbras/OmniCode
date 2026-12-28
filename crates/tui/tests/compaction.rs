//! TUI compaction tests: block rendering (running/complete/cancelled), replay
//! hydration, Ctrl+O summary expansion, busy gating while compacting.

use omnicode_sdk::events::SdkEvent;
use omnicode_tui::App;
use omnicode_tui::keys::{key_char, key_enter, key_escape};
use omnicode_tui::state::AppState;
use omnicode_tui::transcript::{CompactionPhase, CompactionView};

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

fn type_line(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(&key_char(c));
    }
}

fn ev(kind: &str, payload: serde_json::Value) -> SdkEvent {
    SdkEvent {
        seq: 1,
        kind: kind.into(),
        ts: 0,
        session_id: "s".into(),
        agent_id: "main".into(),
        payload,
        hash: String::new(),
    }
}

#[test]
fn compaction_block_renders_running_complete_and_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    // Running with instruction.
    app.add_transcript(
        omnicode_tui::TranscriptKind::Compaction(CompactionView::running(Some(
            "keep the recent files only".into(),
        ))),
        String::new(),
    );
    let s = screen(&app);
    assert!(s.contains("Compacting context…"), "{s}");
    assert!(s.contains("keep the recent files only"), "{s}");
    // Complete.
    app.transcript.clear();
    app.add_transcript(
        omnicode_tui::TranscriptKind::Compaction(CompactionView::complete(
            Some("preserve implementation notes".into()),
            "Compacted transcript summary.".into(),
            120,
            24,
        )),
        String::new(),
    );
    let s = screen(&app);
    assert!(s.contains("Compaction complete"), "{s}");
    assert!(s.contains("120 → 24 tokens"), "{s}");
    assert!(s.contains("Ctrl-O to show compaction summary"), "{s}");
    assert!(s.contains("preserve implementation notes"), "{s}");
    assert!(!s.contains("Compacted transcript summary."), "{s}");
    // Ctrl+O expands the summary.
    app.handle_key(&omnicode_tui::keys::key_ctrl('o'));
    let s = screen(&app);
    assert!(s.contains("Ctrl-O to hide compaction summary"), "{s}");
    assert!(s.contains("Compacted transcript summary."), "{s}");
    // Cancelled.
    app.transcript.clear();
    app.add_transcript(
        omnicode_tui::TranscriptKind::Compaction(CompactionView::cancelled(None)),
        String::new(),
    );
    let s = screen(&app);
    assert!(s.contains("Compaction cancelled"), "{s}");
    assert!(!s.contains("Compacting context…"), "{s}");
}

#[test]
fn compaction_replay_hydrates_completed_and_cancelled_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    let replayed = omnicode_tui::pages::sessions_replay::replay_for_test(&[
        ev("prompt_submitted", serde_json::json!({"text": "before"})),
        ev(
            "compaction_applied",
            serde_json::json!({
                "summary": "Compacted transcript summary.",
                "compacted_count": 4,
                "tokens_before": 120,
                "tokens_after": 24,
                "instruction": "preserve implementation notes",
            }),
        ),
        ev("compaction_cancelled", serde_json::json!({"error": "boom"})),
        ev("prompt_submitted", serde_json::json!({"text": "after"})),
    ]);
    let kinds: Vec<String> = replayed.iter().map(|(k, _)| format!("{k:?}")).collect();
    assert!(kinds[1].contains("Compaction"), "{kinds:?}");
    assert!(kinds[2].contains("Compaction"), "{kinds:?}");
    let CompactionView {
        phase,
        instruction,
        summary,
        tokens_before,
        tokens_after,
    } = match &replayed[1].0 {
        omnicode_tui::TranscriptKind::Compaction(v) => v.clone(),
        other => panic!("expected compaction, got {other:?}"),
    };
    assert_eq!(phase, CompactionPhase::Complete);
    assert_eq!(
        instruction.as_deref(),
        Some("preserve implementation notes")
    );
    assert_eq!(summary.as_deref(), Some("Compacted transcript summary."));
    assert_eq!((tokens_before, tokens_after), (Some(120), Some(24)));
    // Feed into the transcript and render.
    for (kind, text) in replayed {
        app.add_transcript(kind, text);
    }
    let s = screen(&app);
    assert!(s.contains("Compaction complete"), "{s}");
    assert!(s.contains("120 → 24 tokens"), "{s}");
    assert!(s.contains("Compaction cancelled"), "{s}");
}

#[test]
fn compact_command_while_compacting_is_refused_and_esc_cancels() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    // Simulate a running compaction (no real worker).
    let (_tx, rx) = std::sync::mpsc::channel();
    app.active_compaction = Some(omnicode_tui::compaction_live::ActiveCompaction {
        rx,
        cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        transcript_index: app.transcript.len(),
        instruction: None,
    });
    app.add_transcript(
        omnicode_tui::TranscriptKind::Compaction(CompactionView::running(None)),
        String::new(),
    );
    assert!(app.is_compacting());
    assert!(app.is_busy());
    // `/compact` again is refused.
    type_line(&mut app, "/compact");
    app.handle_key(&key_enter());
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Cannot /compact while compacting")),
        "{:?}",
        app.transcript
    );
    // Idle-only commands wait while compacting.
    type_line(&mut app, "/new");
    app.handle_key(&key_enter());
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Cannot /new while compacting")),
        "{:?}",
        app.transcript
    );
    // Esc cancels the compaction block.
    app.handle_key(&key_escape());
    assert!(!app.is_compacting());
    let s = screen(&app);
    assert!(s.contains("Compaction cancelled"), "{s}");
}

#[test]
fn queue_hint_mentions_compaction_when_queued_while_compacting() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    let (_tx, rx) = std::sync::mpsc::channel();
    app.active_compaction = Some(omnicode_tui::compaction_live::ActiveCompaction {
        rx,
        cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        transcript_index: 0,
        instruction: None,
    });
    type_line(&mut app, "queued while compacting");
    app.handle_key(&key_enter());
    assert_eq!(app.queued_messages.len(), 1);
    let s = screen(&app);
    assert!(s.contains("will send after compaction"), "{s}");
}

#[test]
fn auto_compaction_events_project_a_visible_block() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    // Auto-compaction: started (no active manual run) → applied updates it.
    app.project_event_for_test(&ev(
        "compaction_started",
        serde_json::json!({"source": "auto"}),
    ));
    assert!(app.auto_compaction_block.is_some());
    let s = screen(&app);
    assert!(s.contains("Compacting context…"), "{s}");
    app.project_event_for_test(&ev(
        "compaction_applied",
        serde_json::json!({
            "summary": "## Objective\n- auto summary",
            "compacted_count": 4,
            "tokens_before": 500,
            "tokens_after": 120,
        }),
    ));
    assert!(app.auto_compaction_block.is_none());
    assert_eq!(app.state.context_tokens, 120);
    let s = screen(&app);
    assert!(s.contains("Compaction complete (500 → 120 tokens)"), "{s}");
    assert!(!s.contains("Compacting context…"), "{s}");
}

#[test]
fn auto_compaction_cancelled_projects_cancelled_block() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.project_event_for_test(&ev(
        "compaction_started",
        serde_json::json!({"source": "auto"}),
    ));
    app.project_event_for_test(&ev(
        "compaction_cancelled",
        serde_json::json!({"error": "boom"}),
    ));
    assert!(app.auto_compaction_block.is_none());
    let s = screen(&app);
    assert!(s.contains("Compaction cancelled"), "{s}");
}

#[test]
fn compaction_block_does_not_count_for_footer_expand_hint() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.add_transcript(
        omnicode_tui::TranscriptKind::Compaction(CompactionView::complete(
            None,
            "summary text".into(),
            100,
            20,
        )),
        String::new(),
    );
    // Old `CompactionComponent.omitsExpandHint()`: the block has its own
    // inline Ctrl-O hint, so the footer hint stays empty.
    assert_eq!(app.expand_hint(), None);
}

#[test]
fn running_compaction_blinks_and_drives_redraw_timing() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    let (_tx, rx) = std::sync::mpsc::channel();
    app.active_compaction = Some(omnicode_tui::compaction_live::ActiveCompaction {
        rx,
        cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        transcript_index: app.transcript.len(),
        instruction: None,
    });
    app.add_transcript(
        omnicode_tui::TranscriptKind::Compaction(CompactionView::running(None)),
        String::new(),
    );
    // Frame at t=0 has the bullet; t=500 hides it (old 500 ms blink).
    app.now_ms = 0;
    let s0 = screen(&app);
    assert!(s0.contains("● Compacting context…"), "{s0}");
    app.now_ms = 500;
    let s1 = screen(&app);
    assert!(s1.contains("  Compacting context…"), "{s1}");
    // The event loop wakes for the next blink boundary.
    assert_eq!(omnicode_tui::animation_timeout_ms(&app, 250), 250);
    assert_eq!(omnicode_tui::animation_timeout_ms(&app, 500), 500);
}

#[test]
fn replay_cancelled_compaction_keeps_the_started_instruction() {
    let replayed = omnicode_tui::pages::sessions_replay::replay_for_test(&[
        ev(
            "compaction_started",
            serde_json::json!({"source": "manual", "instruction": "preserve implementation notes"}),
        ),
        ev("compaction_cancelled", serde_json::json!({"error": "boom"})),
    ]);
    assert_eq!(replayed.len(), 1);
    let view = match &replayed[0].0 {
        omnicode_tui::TranscriptKind::Compaction(v) => v.clone(),
        other => panic!("expected compaction, got {other:?}"),
    };
    assert_eq!(view.phase, CompactionPhase::Cancelled);
    assert_eq!(
        view.instruction.as_deref(),
        Some("preserve implementation notes")
    );
}
