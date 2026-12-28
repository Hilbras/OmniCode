//! `/tasks` schedule/automation section + pinned Welcome scheduling tip
//! (spec 0020d).

use omnicode_tui::App;
use omnicode_tui::keys::{key_char, key_enter};
use omnicode_tui::state::AppState;

fn render(app: &mut App) -> String {
    app.render_lines(220, 40)
        .iter()
        .map(|line| {
            let mut text = String::new();
            for span in &line.spans {
                text.push_str(&span.content);
            }
            text.push('\n');
            text
        })
        .collect()
}

#[test]
fn tasks_page_shows_cron_jobs_and_automations() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(home.join("sessions/s-1")).unwrap();
    std::fs::create_dir_all(home.join("cron")).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let next = now + 300_000;
    let cron = serde_json::json!({
        "version": 1,
        "next_seq": 1,
        "jobs": [{
            "id": "deadbeef",
            "schedule": "*/5 * * * *",
            "timezone": "UTC",
            "prompt": "check build",
            "created_at": now,
            "recurring": true,
            "next_run_at": next,
            "pending_slot": null
        }]
    });
    std::fs::write(
        home.join("sessions/s-1/cron.json"),
        serde_json::to_vec(&cron).unwrap(),
    )
    .unwrap();
    let automations = serde_json::json!({
        "version": 1,
        "next_seq": 2,
        "automations": [
            {
                "id": "aut_12345678",
                "name": "daily report",
                "author_session_id": "s-1",
                "author_agent": "main",
                "trigger": {"type": "event", "server": "ci", "event": "build.changed"},
                "action": {"type": "shell", "command": "true"},
                "status": "active",
                "run_count": 2,
                "state": null,
                "created_at": 1_767_268_800_000i64,
                "updated_at": 1_767_268_800_000i64
            },
            {
                "id": "aut_other123",
                "name": "other session",
                "author_session_id": "s-2",
                "trigger": {"type": "event", "server": "ci", "event": "x"},
                "action": {"type": "shell", "command": "true"},
                "status": "active",
                "run_count": 0,
                "state": null,
                "created_at": 1_767_268_800_000i64,
                "updated_at": 1_767_268_800_000i64
            }
        ]
    });
    std::fs::write(
        home.join("cron/automations.json"),
        serde_json::to_vec(&automations).unwrap(),
    )
    .unwrap();

    let mut app = App::new(AppState::load(home, work));
    app.state.session_id = Some("s-1".into());
    app.handle_key(&key_enter()); // trust
    for ch in "/tasks".chars() {
        app.handle_key(&key_char(ch));
    }
    app.handle_key(&key_enter());
    let lines = render(&mut app);
    assert!(lines.contains("Schedule & Automations (2)"), "{lines}");
    assert!(lines.contains("deadbeef"), "{lines}");
    assert!(lines.contains("every 5 minutes"), "{lines}");
    assert!(lines.contains("check build"), "{lines}");
    assert!(lines.contains("aut_12345678"), "{lines}");
    assert!(lines.contains("daily report"), "{lines}");
    assert!(lines.contains("event ci/build.changed"), "{lines}");
    assert!(lines.contains("active"), "{lines}");
    let expected_next = omnicode_sdk::cron::format_schedule_time(next, Some("UTC"));
    assert!(lines.contains(&format!("next {expected_next}")), "{lines}");
    // Automations authored by another session are scoped out.
    assert!(!lines.contains("aut_other123"), "{lines}");
}

#[test]
fn welcome_scheduling_copy_is_pinned() {
    let tip = "ask Omnicode to schedule tasks, e.g. \"remind me at 5pm\"";
    let found = omnicode_tui::motion_tips::ALL_TIPS
        .iter()
        .find(|tip_row| tip_row.text == tip)
        .expect("welcome/footer scheduling tip pinned");
    assert!(found.solo);
    assert_eq!(found.priority, 3);
    assert!(
        omnicode_tui::motion_tips::WORKING_TIPS
            .iter()
            .any(|row| row.text == tip)
    );
}
