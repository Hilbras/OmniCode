//! Transcript scroll tests (old alt-screen ScrollView semantics).

use omnicode_tui::App;
use omnicode_tui::keys::{
    KeyCode, KeyEvent, key_end, key_enter, key_home, key_page_down, key_page_up,
};
use omnicode_tui::state::AppState;
use ratatui::text::Line;

fn app_in(dir: &std::path::Path) -> App {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let state = AppState::load(home, work);
    App::new(state)
}

fn screen_text(app: &App, width: u16, height: u16) -> Vec<String> {
    app.render_lines(width, height)
        .iter()
        .map(|l: &Line<'static>| l.spans.iter().map(|s| s.content.clone()).collect())
        .collect()
}

fn long_transcript(app: &mut App) {
    for i in 1..=40 {
        app.add_transcript(omnicode_tui::TranscriptKind::Info, format!("line {i}"));
    }
}

#[test]
fn page_up_scrolls_back_and_page_down_returns_to_live_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.handle_key(&key_enter()); // trust
    long_transcript(&mut app);
    let bottom = screen_text(&app, 100, 30);
    assert!(app.scroll_max.get() > 0, "transcript must overflow");
    // PageUp detaches from the live end and shows older content.
    assert!(app.handle_key(&key_page_up()));
    assert!(app.is_scrolled());
    let up = screen_text(&app, 100, 30);
    assert_ne!(bottom, up, "PageUp must move the viewport");
    assert!(up.join("\n").contains("line 1"), "top line visible");
    // PageDown eventually re-attaches at the live end.
    for _ in 0..20 {
        app.handle_key(&key_page_down());
        if !app.is_scrolled() {
            break;
        }
    }
    assert!(!app.is_scrolled());
    let back = screen_text(&app, 100, 30);
    assert_eq!(bottom, back, "returning to bottom restores the live view");
}

#[test]
fn home_and_end_jump_to_top_and_bottom() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.handle_key(&key_enter());
    long_transcript(&mut app);
    let _ = app.render_lines(100, 30);
    app.handle_key(&key_home());
    assert!(app.is_scrolled());
    let top = screen_text(&app, 100, 30).join("\n");
    assert!(top.contains("line 1"), "{top}");
    assert!(!top.contains("line 40"), "{top}");
    app.handle_key(&key_end());
    assert!(!app.is_scrolled());
    let bottom = screen_text(&app, 100, 30).join("\n");
    assert!(bottom.contains("line 40"), "{bottom}");
}

#[test]
fn scrolled_view_shows_centered_jump_to_bottom_pill() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.handle_key(&key_enter());
    long_transcript(&mut app);
    let _ = app.render_lines(100, 30);
    // Following the end: no pill.
    assert!(
        !screen_text(&app, 100, 30)
            .join("\n")
            .contains("Jump to bottom")
    );
    app.handle_key(&key_page_up());
    let scrolled = screen_text(&app, 100, 30);
    let pill_row = scrolled
        .iter()
        .find(|l| l.contains("Jump to bottom"))
        .expect("pill shown while scrolled up");
    // Pill is centered on the last transcript row (body ends before the editor
    // + footer rows; editor is 3 rows, footer 2).
    let col = pill_row.find("↓ Jump to bottom").unwrap();
    let width = 100usize;
    let pill_w = omnicode_tui::markdown::display_width(" ↓ Jump to bottom ");
    assert_eq!(
        col,
        (width - pill_w) / 2 + 1,
        "pill starts after its leading space + centering"
    );
}

#[test]
fn page_scroll_uses_viewport_height_minus_four_overlap() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.handle_key(&key_enter());
    long_transcript(&mut app);
    let _ = app.render_lines(100, 30);
    let max = app.scroll_max.get();
    let viewport = app.viewport_height.get();
    app.handle_key(&key_page_up());
    let page = viewport.saturating_sub(4).max(1);
    assert_eq!(
        app.scroll_top.get(),
        max - page,
        "page step is viewport - 4"
    );
}

#[test]
fn wheel_scrolls_one_line_per_notch_and_alt_five() {
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.handle_key(&key_enter());
    long_transcript(&mut app);
    let _ = app.render_lines(100, 30);
    let max = app.scroll_max.get();
    // Wheel up moves toward older content by 1 line; Alt multiplies by 5.
    let wheel = |app: &mut App, kind, mods| {
        omnicode_tui::handle_mouse_for_test(
            app,
            MouseEvent {
                kind,
                column: 10,
                row: 5,
                modifiers: mods,
            },
        )
    };
    assert!(wheel(
        &mut app,
        MouseEventKind::ScrollUp,
        KeyModifiers::NONE
    ));
    assert_eq!(app.scroll_top.get(), max - 1);
    assert!(wheel(&mut app, MouseEventKind::ScrollUp, KeyModifiers::ALT));
    assert_eq!(app.scroll_top.get(), max - 6);
    assert!(wheel(
        &mut app,
        MouseEventKind::ScrollDown,
        KeyModifiers::NONE
    ));
    assert_eq!(app.scroll_top.get(), max - 5);
    let _ = MouseButton::Left;
}

#[test]
fn submitting_a_prompt_reattaches_to_live_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.handle_key(&key_enter());
    long_transcript(&mut app);
    let _ = app.render_lines(100, 30);
    app.handle_key(&key_page_up());
    assert!(app.is_scrolled());
    for c in "/help".chars() {
        app.handle_key(&omnicode_tui::keys::key_char(c));
    }
    app.handle_key(&key_enter());
    assert!(
        !app.is_scrolled(),
        "submitting scrolls back to the live end"
    );
}

#[test]
fn home_and_end_keep_editor_meaning_when_transcript_fits() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.handle_key(&key_enter());
    app.add_transcript(omnicode_tui::TranscriptKind::Info, "short");
    let _ = app.render_lines(100, 40);
    assert_eq!(app.scroll_max.get(), 0);
    for c in "abc".chars() {
        app.handle_key(&omnicode_tui::keys::key_char(c));
    }
    let _ = app.handle_key(&key_home());
    assert_eq!(app.cursor, 0);
    let _ = app.handle_key(&key_end());
    assert_eq!(app.cursor, 3);
    let _ = KeyEvent::new(KeyCode::Escape);
}
