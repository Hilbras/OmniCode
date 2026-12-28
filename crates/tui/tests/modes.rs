//! Mode tests: plan mode (Shift+Tab + `/plan`), shell `!` mode, swarm and
//! tower commands, editor mode styling and footer mode badges.

use std::time::{Duration, Instant};

use omnicode_config::PermissionMode;
use omnicode_tui::App;
use omnicode_tui::keys::{KeyCode, KeyEvent, key_backspace, key_char, key_enter, key_escape};
use omnicode_tui::state::AppState;
use omnicode_tui::theme::Palette;

fn app_in(dir: &std::path::Path) -> App {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let state = AppState::load(home, work);
    App::new(state)
}

fn trust(app: &mut App) {
    assert!(app.page.is_some(), "trust gate expected on first run");
    app.handle_key(&key_enter());
    assert!(app.state.trusted);
    assert!(app.page.is_none());
}

fn type_line(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(&key_char(c));
    }
}

fn screen(app: &App) -> String {
    app.render_lines(100, 34)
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

fn footer(app: &App) -> String {
    let palette = Palette::dark();
    let mut all = String::new();
    for i in 0..4 {
        for line in omnicode_tui::footer::footer_lines_at(&app.state, 120, &palette, i * 10_000) {
            all.push_str(
                &line
                    .spans
                    .iter()
                    .map(|s| s.content.clone())
                    .collect::<String>(),
            );
            all.push('\n');
        }
    }
    all
}

fn wait_shell(app: &mut App, timeout: Duration) -> bool {
    let start = Instant::now();
    let mut now = 1_000u64;
    while start.elapsed() < timeout {
        now += 40;
        app.tick(now);
        if app.active_shell.is_none() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn plan_command_and_shift_tab_toggle_with_footer_badge() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    assert!(!app.state.plan_mode);
    assert!(!footer(&app).contains("plan"), "no plan badge yet");
    // Shift+Tab toggles plan mode on.
    app.handle_key(&KeyEvent::new(KeyCode::BackTab));
    assert!(app.state.plan_mode);
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Plan mode: ON")),
        "{:?}",
        app.transcript
    );
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Plan will be created here:")),
        "{:?}",
        app.transcript
    );
    let f = footer(&app);
    assert!(f.contains(" plan"), "plan badge expected: {f}");
    // Plan mode highlights the editor border with the primary colour even on
    // an empty draft.
    let lines = app.render_lines(80, 30);
    let top = lines
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
        })
        .find(|l| l.contains("╭"))
        .unwrap();
    assert!(top.starts_with(" ╭"), "{top:?}");
    // `/plan off` turns it off.
    type_line(&mut app, "/plan off");
    app.handle_key(&key_enter());
    assert!(!app.state.plan_mode);
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Plan mode: OFF")),
        "{:?}",
        app.transcript
    );
    // Already off.
    type_line(&mut app, "/plan off");
    app.handle_key(&key_enter());
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Plan mode is already off")),
        "{:?}",
        app.transcript
    );
    // Unknown subcommand.
    type_line(&mut app, "/plan maybe");
    app.handle_key(&key_enter());
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Unknown plan subcommand: maybe")),
        "{:?}",
        app.transcript
    );
    // `/plan clear` clears the plan file.
    type_line(&mut app, "/plan clear");
    app.handle_key(&key_enter());
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Plan cleared")),
        "{:?}",
        app.transcript
    );
}

#[test]
fn shell_mode_enters_on_bang_renders_label_and_exits_on_backspace_or_escape() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    app.handle_key(&key_char('!'));
    assert!(
        app.state.shell_mode,
        "typing ! on an empty prompt enters bash mode"
    );
    assert!(
        app.draft.is_empty(),
        "the ! is not inserted into the buffer"
    );
    let screen_bash = screen(&app);
    assert!(screen_bash.contains("! shell mode"), "{screen_bash}");
    assert!(screen_bash.contains("│ ! "), "{screen_bash}");
    // Backspace on empty bash input exits to prompt mode.
    app.handle_key(&key_backspace());
    assert!(!app.state.shell_mode);
    assert!(!screen(&app).contains("! shell mode"));
    assert!(screen(&app).contains("│ > "), "{}", screen(&app));
    // Esc on empty bash input exits too.
    app.handle_key(&key_char('!'));
    assert!(app.state.shell_mode);
    app.handle_key(&key_escape());
    assert!(!app.state.shell_mode);
}

#[test]
fn pasted_bang_command_enters_shell_mode_and_strips_marker() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    assert!(app.handle_paste("!ls -la"));
    assert!(app.state.shell_mode);
    assert_eq!(app.draft, "ls -la");
    // Pasting `!cmd` into a non-empty prompt keeps it literal.
    let dir2 = tempfile::tempdir().unwrap();
    let mut app2 = app_in(dir2.path());
    trust(&mut app2);
    type_line(&mut app2, "hello");
    app2.handle_paste("!ls");
    assert!(!app2.state.shell_mode);
    assert_eq!(app2.draft, "hello!ls");
    // A paste without a leading ! keeps prompt mode.
    let dir3 = tempfile::tempdir().unwrap();
    let mut app3 = app_in(dir3.path());
    trust(&mut app3);
    app3.handle_paste("ls");
    assert!(!app3.state.shell_mode);
    assert_eq!(app3.draft, "ls");
}

#[test]
fn shell_command_runs_echoes_and_renders_output() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    app.handle_key(&key_char('!'));
    type_line(&mut app, "printf shell-ok");
    app.handle_key(&key_enter());
    assert!(!app.state.shell_mode, "submitting exits bash mode");
    assert!(app.active_shell.is_some(), "command started");
    assert!(wait_shell(&mut app, Duration::from_secs(5)));
    let lines = screen(&app);
    assert!(lines.contains("$ printf shell-ok"), "{lines}");
    assert!(lines.contains("shell-ok"), "{lines}");
}

#[test]
fn footer_shows_composite_mode_badges() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    app.state.permission_mode = PermissionMode::Auto;
    app.state.plan_mode = true;
    app.state.swarm_mode = true;
    app.state.tower_mode = true;
    let f = footer(&app);
    assert!(f.contains("Ask When Needed plan swarm tower"), "{f}");
    app.state.permission_mode = PermissionMode::Manual;
    app.state.plan_mode = false;
    app.state.swarm_mode = false;
    app.state.tower_mode = false;
    let f = footer(&app);
    assert!(
        !f.contains("plan") && !f.contains("swarm") && !f.contains("tower"),
        "{f}"
    );
    // Never Ask badge shows as warning mode.
    app.state.permission_mode = PermissionMode::Yolo;
    assert!(footer(&app).contains("Never Ask"));
}

#[test]
fn swarm_command_toggles_markers_and_asks_in_manual_mode() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    app.state.permission_mode = PermissionMode::Auto;
    type_line(&mut app, "/swarm on");
    app.handle_key(&key_enter());
    assert!(app.state.swarm_mode);
    assert!(footer(&app).contains(" swarm"), "{}", footer(&app));
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.is_empty() && format!("{:?}", t.kind).contains("Swarm activated")),
        "{:?}",
        app.transcript
    );
    type_line(&mut app, "/swarm off");
    app.handle_key(&key_enter());
    assert!(!app.state.swarm_mode);
    assert!(
        app.transcript
            .iter()
            .any(|t| format!("{:?}", t.kind).contains("Swarm deactivated")),
        "{:?}",
        app.transcript
    );
    // Manual mode `/swarm on` opens the start permission prompt.
    app.state.permission_mode = PermissionMode::Manual;
    type_line(&mut app, "/swarm on");
    app.handle_key(&key_enter());
    let s = screen(&app);
    assert!(s.contains("Start a swarm task with approvals on?"), "{s}");
    assert!(s.contains("Switch to Never Ask and start"), "{s}");
    // Enter selects the first option: switch to Never Ask and enable.
    app.handle_key(&key_enter());
    assert_eq!(app.state.permission_mode, PermissionMode::Yolo);
    assert!(app.state.swarm_mode);
    assert!(app.page.is_none());
}

#[test]
fn tower_command_status_on_base_and_off() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    trust(&mut app);
    type_line(&mut app, "/tower status");
    app.handle_key(&key_enter());
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Tower mode: OFF")),
        "{:?}",
        app.transcript
    );
    type_line(&mut app, "/tower main");
    app.handle_key(&key_enter());
    assert!(app.state.tower_mode);
    assert_eq!(app.state.tower_base.as_deref(), Some("main"));
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Tower mode: ON (base: main)")),
        "{:?}",
        app.transcript
    );
    assert!(footer(&app).contains(" tower"));
    type_line(&mut app, "/tower off");
    app.handle_key(&key_enter());
    assert!(!app.state.tower_mode);
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Tower mode: OFF")),
        "{:?}",
        app.transcript
    );
}
