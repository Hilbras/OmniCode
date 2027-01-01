//! Updates/NotifyUser panel paging (spec 0028a): 8-row pages, Ctrl-P/N,
//! stable page boundaries on append and latest-page follow.

use omnicode_tui::App;
use omnicode_tui::keys::{key_ctrl, key_enter, key_escape};
use omnicode_tui::notify_panel::{MAX_PAGE_ROWS, NotifyPanel};
use omnicode_tui::state::AppState;
use omnicode_tui::theme::Palette;

fn render_panel(panel: &NotifyPanel) -> String {
    panel
        .lines(80, &Palette::dark())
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

fn numbered_lines(count: usize) -> String {
    (1..=count)
        .map(|i| format!("line {i}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn pages_are_capped_at_eight_rows_and_ctrl_pn_navigates() {
    assert_eq!(MAX_PAGE_ROWS, 8);
    let mut panel = NotifyPanel::new();
    panel.upsert("main", None, &numbered_lines(10));
    assert_eq!(panel.total_pages(), 2);
    // Unfocused: follows the latest page (page 2 of 2: lines 9 and 10).
    let latest = render_panel(&panel);
    assert!(latest.contains("Updates 2/2"), "{latest}");
    assert!(
        latest.contains("line 9") && latest.contains("line 10"),
        "{latest}"
    );

    // Ctrl-P focuses and steps back to page 1.
    assert_eq!(panel.handle_key(&key_ctrl('p')), Some(true));
    assert!(panel.is_focused());
    let first = render_panel(&panel);
    assert!(first.contains("Updates 1/2"), "{first}");
    assert!(
        first.contains("line 1\n") || first.contains("line 1"),
        "{first}"
    );
    assert!(first.contains("line 8"), "{first}");
    assert!(!first.contains("line 9"), "{first}");
    let body_rows = first.lines().filter(|line| line.contains("line ")).count();
    assert!(body_rows <= MAX_PAGE_ROWS, "{body_rows}: {first}");

    // Ctrl-N steps forward to page 2; at the last page it clamps.
    assert_eq!(panel.handle_key(&key_ctrl('n')), Some(true));
    let second = render_panel(&panel);
    assert!(second.contains("Updates 2/2"), "{second}");
    assert!(second.contains("line 9"), "{second}");
    assert_eq!(panel.handle_key(&key_ctrl('n')), Some(true));
    assert!(render_panel(&panel).contains("Updates 2/2"));
}

#[test]
fn append_keeps_focused_page_stable_and_unfocused_follows_latest() {
    let mut panel = NotifyPanel::new();
    panel.upsert("main", None, &numbered_lines(10));
    panel.handle_key(&key_ctrl('n')); // focus (latest page 2)
    panel.handle_key(&key_ctrl('p')); // page 1
    assert!(render_panel(&panel).contains("Updates 1/2"));

    // A new update while focused must not jump the page.
    panel.upsert("main", None, "second update");
    assert_eq!(panel.total_pages(), 3);
    let stable = render_panel(&panel);
    assert!(stable.contains("Updates 1/3"), "{stable}");
    assert!(stable.contains("line 1"), "{stable}");
    assert!(!stable.contains("second update"), "{stable}");

    // Unfocused: new updates follow the latest page.
    panel.handle_key(&key_escape());
    assert!(!panel.is_focused());
    panel.upsert("main", None, "third update");
    assert_eq!(panel.total_pages(), 4);
    let latest = render_panel(&panel);
    assert!(latest.contains("Updates 4/4"), "{latest}");
    assert!(latest.contains("third update"), "{latest}");

    // Ctrl-N on an unfocused panel focuses without jumping away from latest.
    panel.handle_key(&key_ctrl('n'));
    assert!(panel.is_focused());
    assert!(render_panel(&panel).contains("Updates 4/4"));
}

#[test]
fn app_routes_ctrl_p_and_ctrl_n_to_updates_panel() {
    use omnicode_sdk::events::SdkEvent;
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let mut app = App::new(AppState::load(home, work));
    app.handle_key(&key_enter());
    let event = SdkEvent {
        seq: 1,
        kind: "notify_user".into(),
        ts: 1,
        session_id: "s".into(),
        agent_id: "main".into(),
        payload: json!({"message": numbered_lines(12)}),
        hash: String::new(),
    };
    app.project_event_for_test(&event);
    assert_eq!(app.notify_panel.total_pages(), 2);
    app.handle_key(&key_ctrl('p'));
    assert!(app.notify_panel.is_focused());
    let screen: String = app
        .render_lines(100, 36)
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect();
    assert!(screen.contains("Updates"), "{screen}");
    assert!(screen.contains("1/2"), "{screen}");
    app.handle_key(&key_ctrl('n'));
    let screen: String = app
        .render_lines(100, 36)
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect();
    assert!(screen.contains("2/2"), "{screen}");
}
