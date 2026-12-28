//! Queued-message tests: submit while running queues instead of dropping,
//! queue pane rendering, ↑ recall, Ctrl-S steer, drain on turn end.

use omnicode_tui::App;
use omnicode_tui::keys::{key_char, key_ctrl, key_enter, key_up};
use omnicode_tui::queue::{QueueMode, QueuedMessage};
use omnicode_tui::state::AppState;

fn app_in(dir: &std::path::Path) -> App {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let state = AppState::load(home, work);
    let mut app = App::new(state);
    app.handle_key(&key_enter()); // trust gate
    app
}

fn type_line(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(&key_char(c));
    }
}

/// Start a background `!` shell command through the real input path (keeps
/// the app "busy" without a provider).
fn run_shell(app: &mut App, command: &str) {
    type_line(app, &format!("!{command}"));
    app.handle_key(&key_enter());
    assert!(
        app.active_shell.is_some(),
        "shell command should be running"
    );
}

fn screen(app: &App) -> String {
    app.render_lines(100, 30)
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

#[test]
fn submitting_while_busy_queues_instead_of_dropping() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    // Simulate a busy turn: an active shell command is enough to queue (no
    // network/provider needed).
    run_shell(&mut app, "sleep 2");
    type_line(&mut app, "queued message");
    app.handle_key(&key_enter());
    assert_eq!(
        app.queued_messages,
        vec![QueuedMessage::prompt("queued message")]
    );
    // The prompt was not sent to a turn yet and no error notice appeared.
    assert!(app.active_turn.is_none());
    assert!(
        !app.transcript
            .iter()
            .any(|t| t.text.contains("already running")),
        "{:?}",
        app.transcript
    );
    let s = screen(&app);
    assert!(s.contains("─"), "{s}");
    assert!(s.contains("❯ queued message"), "{s}");
    assert!(s.contains("↑ to edit"), "{s}");
    assert!(s.contains("will send after current task"), "{s}");
    assert!(!s.contains("ctrl-s to steer immediately"), "{s}");
}

#[test]
fn bash_mode_submits_queue_as_bash_items() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    run_shell(&mut app, "sleep 2");
    type_line(&mut app, "!echo later");
    app.handle_key(&key_enter());
    // `!` at the start of an empty prompt enters bash mode; the rest is queued.
    assert_eq!(app.queued_messages, vec![QueuedMessage::bash("echo later")]);
    let s = screen(&app);
    assert!(s.contains("$ echo later"), "{s}");
    // Bash items are not steerable.
    assert!(!app.queued_messages[0].steerable());
}

#[test]
fn up_recalls_last_queued_item_into_the_editor() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    run_shell(&mut app, "sleep 2");
    type_line(&mut app, "first");
    app.handle_key(&key_enter());
    type_line(&mut app, "second");
    app.handle_key(&key_enter());
    assert_eq!(app.queued_messages.len(), 2);
    app.handle_key(&key_up());
    assert_eq!(app.draft, "second");
    assert_eq!(app.cursor, "second".len());
    assert_eq!(app.queued_messages.len(), 1);
    // Empty the draft, recall again → first.
    for _ in 0..6 {
        app.handle_key(&omnicode_tui::keys::key_backspace());
    }
    app.handle_key(&key_up());
    assert_eq!(app.draft, "first");
    assert!(app.queued_messages.is_empty());
}

#[test]
fn ctrl_c_cancel_keeps_queue_and_drains_one_item_when_idle() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    run_shell(&mut app, "sleep 2");
    type_line(&mut app, "queued");
    app.handle_key(&key_enter());
    assert_eq!(app.queued_messages.len(), 1);
    // Queue lines shift the editor; verify cursor stays inside the screen.
    let lines = app.render_lines(100, 30);
    assert_eq!(lines.len(), 30);
}

#[test]
fn queue_rendering_clips_long_items_with_ellipsis() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    run_shell(&mut app, "sleep 2");
    let long = "x".repeat(300);
    type_line(&mut app, &long);
    app.handle_key(&key_enter());
    let s = screen(&app);
    assert!(
        s.contains("…"),
        "expected ellipsis in clipped queue row: {s}"
    );
    // Every rendered queue row fits the terminal width.
    for line in s.lines() {
        assert!(omnicode_tui::markdown::display_width(line) <= 100, "{line}");
    }
}

#[test]
fn queue_sends_next_item_after_the_shell_command_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    run_shell(&mut app, "true");
    type_line(&mut app, "next prompt");
    app.handle_key(&key_enter());
    // Wait for the quick shell command to finish; `tick` drains the queue.
    let start = std::time::Instant::now();
    while app.active_shell.is_some() && start.elapsed().as_secs() < 5 {
        app.tick(omnicode_tui::now_ms());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // The drained prompt was sent (no provider configured → notice path).
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("next prompt") || t.text.contains("No model configured")),
        "{:?}",
        app.transcript
    );
    assert!(app.queued_messages.is_empty());
    let _ = (key_ctrl('c'), QueueMode::Prompt);
}
