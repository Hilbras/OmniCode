//! OmniCode interactive terminal UI.
//!
//! Entry: [`run`] opens the full-screen terminal on the given home + workspace.

pub mod agent_activity_viewer;
mod agent_turn_end;
pub mod agent_turn_live;
pub mod agent_turn_projection;
pub mod app;
pub mod app_helpers;
mod app_mode_keys;
pub mod arg_completion;
pub mod auth_cmds;
pub mod background_agent_card;
pub mod btw_panel;
pub mod builtin_skills;
pub mod catalog;
pub mod chrome;
pub mod chrome_welcome;
pub mod commands;
pub mod compaction_live;
pub mod compaction_ui;
pub mod completion;
pub mod completion_list;
pub mod config_cmds;
pub mod context_cmd;
pub mod cron_card;
pub mod custom_theme;
pub mod draft_undo;
pub mod editor_launch;
pub mod export_cmds;
pub mod extra_cmds;
pub mod footer;
pub mod goal_cmd;
pub mod goal_loop;
pub mod goal_ops;
pub mod goal_ui;
mod harness_options;
mod history_cmds;
mod hooks_live;
pub mod input_keys;
pub mod keybindings;
pub mod keys;
pub mod labels;
pub mod loop_confirm;
pub mod markdown;
pub mod mcp_auth;
mod mode_projection;
pub mod model_limits;
pub mod modes;
pub mod motion;
pub mod motion_tips;
pub mod notify_panel;
mod notify_panel_render;
pub mod pages;
pub mod plan_box;
pub mod provider_apply;
pub mod provider_runtime;
pub mod queue;
pub mod render;
mod render_cursor;
mod render_helpers;
pub mod schedule_rows;
pub mod scroll;
pub mod session_ops;
pub mod shell_mode;
pub mod skill_runtime;
pub mod slash;
pub mod state;
pub mod status_panel;
pub mod subagent_card;
mod subagent_group_render;
mod subagent_live;
mod subagent_model;
mod subagent_render;
pub mod subagent_rows;
pub mod swarm_panel;
mod swarm_panel_args;
mod swarm_panel_cells;
mod swarm_panel_estimator;
mod swarm_panel_events;
mod swarm_panel_layout;
mod swarm_panel_model;
mod swarm_panel_ops;
mod swarm_panel_parse;
mod swarm_panel_projection;
mod swarm_panel_render;
mod swarm_panel_status;
mod swarm_panel_text;
pub mod task_card;
pub mod task_rows;
pub mod theme;
pub mod todo_panel;
pub mod transcript;
pub mod trust_store;
pub mod tui_prefs;
pub mod usage_panel;

#[cfg(test)]
mod swarm_mode_tests;

pub use app::{App, TranscriptItem, TranscriptKind};
pub use state::AppState;

/// Run the interactive TUI until the user exits (`/exit`, Ctrl+C twice, Esc at the trust gate).
pub fn run(home: std::path::PathBuf, work_dir: std::path::PathBuf) -> std::io::Result<()> {
    run_with_session(home, work_dir, None, false)
}

/// Run the TUI and, once the trust gate closes, apply the startup session
/// selection (`--resume <id>`, bare `--resume` picker, or `--continue`).
pub fn run_with_session(
    home: std::path::PathBuf,
    work_dir: std::path::PathBuf,
    resume: Option<&str>,
    continue_last: bool,
) -> std::io::Result<()> {
    run_with_agent_profile(home, work_dir, resume, continue_last, None)
}

/// Like [`run_with_session`] plus a main-agent profile binding for a new session
/// (`--agent <name>` / `--agent-file <path>`; conflicts are rejected by the CLI).
pub fn run_with_agent_profile(
    home: std::path::PathBuf,
    work_dir: std::path::PathBuf,
    resume: Option<&str>,
    continue_last: bool,
    agent_profile: Option<(String, Option<std::path::PathBuf>)>,
) -> std::io::Result<()> {
    run_with_launch_options(
        home,
        work_dir,
        resume,
        continue_last,
        agent_profile,
        TuiLaunchOptions::default(),
    )
}

/// Launch-time overrides from the root CLI flags (spec 0027b): `--model`,
/// `--yolo`/`--auto`, `--plan`, `--skills-dir` and `--add-dir`.
#[derive(Debug, Clone, Default)]
pub struct TuiLaunchOptions {
    pub model: Option<String>,
    pub permission_mode: Option<omnicode_config::PermissionMode>,
    pub plan_mode: Option<bool>,
    pub skills_dirs: Vec<std::path::PathBuf>,
    pub additional_dirs: Vec<std::path::PathBuf>,
}

/// Like [`run_with_agent_profile`] plus the root CLI flag overrides.
pub fn run_with_launch_options(
    home: std::path::PathBuf,
    work_dir: std::path::PathBuf,
    resume: Option<&str>,
    continue_last: bool,
    agent_profile: Option<(String, Option<std::path::PathBuf>)>,
    launch: TuiLaunchOptions,
) -> std::io::Result<()> {
    let mut state = AppState::load(home, work_dir);
    if let Some((name, file)) = agent_profile {
        state.agent_profile = Some(name);
        state.agent_file = file;
    }
    if let Some(model) = launch.model {
        state.model_alias = model;
    }
    if let Some(mode) = launch.permission_mode {
        state.permission_mode = mode;
    }
    if let Some(plan_mode) = launch.plan_mode {
        state.plan_mode = plan_mode;
    }
    state.skills_dirs = launch.skills_dirs;
    state.additional_dirs = launch.additional_dirs;
    let mut app = App::new(state);
    app.apply_startup(resume.map(str::to_string), continue_last);
    run_terminal(&mut app)
}

/// Translate a crossterm key event into our key model.
pub fn from_crossterm(ev: ratatui::crossterm::event::KeyEvent) -> Option<keys::KeyEvent> {
    use ratatui::crossterm::event::{KeyCode as CKey, KeyModifiers};
    if ev.kind != ratatui::crossterm::event::KeyEventKind::Press {
        return None;
    }
    let code = match ev.code {
        CKey::Char(c) => keys::KeyCode::Char(c),
        CKey::Enter if ev.modifiers.contains(KeyModifiers::SHIFT) => keys::KeyCode::Newline,
        CKey::Enter => keys::KeyCode::Enter,
        CKey::Esc => keys::KeyCode::Escape,
        CKey::Up => keys::KeyCode::Up,
        CKey::Down => keys::KeyCode::Down,
        CKey::Left => keys::KeyCode::Left,
        CKey::Right => keys::KeyCode::Right,
        CKey::Tab => keys::KeyCode::Tab,
        CKey::BackTab => keys::KeyCode::BackTab,
        CKey::Backspace => keys::KeyCode::Backspace,
        CKey::Delete => keys::KeyCode::Delete,
        CKey::Home => keys::KeyCode::Home,
        CKey::End => keys::KeyCode::End,
        CKey::PageUp => keys::KeyCode::PageUp,
        CKey::PageDown => keys::KeyCode::PageDown,
        _ => return None,
    };
    Some(keys::KeyEvent {
        code,
        ctrl: ev.modifiers.contains(KeyModifiers::CONTROL),
        alt: ev.modifiers.contains(KeyModifiers::ALT),
        shift: ev.modifiers.contains(KeyModifiers::SHIFT),
    })
}

/// Wall-clock milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// How long the event loop may block before the next animation frame or tip
/// rotation is due. Zero when nothing is animating (block for input).
pub fn animation_timeout_ms(app: &App, now: u64) -> u64 {
    // Running compaction block blinks every 500 ms (old `CompactionComponent`).
    if app.is_compacting() {
        let blink = crate::compaction_ui::BLINK_INTERVAL_MS;
        return blink - (now % blink);
    }
    if app.has_animated_swarms(now) || app.has_animated_subagents() {
        const FRAME_MS: u64 = 80;
        return FRAME_MS - (now % FRAME_MS);
    }
    if !app.activity.is_visible() && app.pending_approval.is_none() && app.active_turn.is_none() {
        // Footer tips still rotate every 10 s.
        return crate::motion::next_rotation_in(now);
    }
    let frame = app.activity.style().next_frame_in(now);
    if app.activity.is_visible() {
        frame
    } else {
        crate::motion::next_rotation_in(now)
    }
}

/// The terminal event loop (ratatui + crossterm).
pub fn run_terminal(app: &mut App) -> std::io::Result<()> {
    use ratatui::crossterm::event::{self, Event};
    use std::time::Duration;

    app.now_ms = now_ms();
    // Old TUI reads model context windows from models.dev; keep the compact
    // cache fresh in the background (missing/stale > 24h). Only the real
    // terminal loop spawns this so tests never hit the network.
    crate::model_limits::refresh_in_background(&app.state.home);
    let mut terminal = ratatui::init();
    app.terminal_active = true;
    // Mouse capture enables wheel scrolling (old alt-screen wheel handling).
    let _ = ratatui::crossterm::execute!(std::io::stdout(), event::EnableMouseCapture);
    let result = (|| -> std::io::Result<()> {
        draw(app, &mut terminal)?;
        while !app.exit {
            let now = now_ms();
            app.tick(now);
            let wait = animation_timeout_ms(app, now).min(500);
            let need_redraw = if event::poll(Duration::from_millis(wait.max(1)))? {
                match event::read()? {
                    Event::Key(k) => match from_crossterm(k) {
                        Some(key) => app.handle_key(&key),
                        None => false,
                    },
                    Event::Paste(text) => app.handle_paste(&text),
                    Event::Mouse(mouse) => handle_mouse(app, mouse),
                    Event::Resize(_, _) => true,
                    _ => false,
                }
            } else {
                false
            };
            // Ctrl-G: suspend the TUI, run the external editor on the real
            // terminal, then re-enter the alternate screen.
            if let Some(editor) = app.pending_editor.take() {
                let _ = ratatui::crossterm::execute!(std::io::stdout(), event::DisableMouseCapture);
                ratatui::restore();
                app.run_external_editor(&editor);
                terminal = ratatui::init();
                let _ = ratatui::crossterm::execute!(std::io::stdout(), event::EnableMouseCapture);
                draw(app, &mut terminal)?;
            }
            // Drain any turn messages / advance animation frame.
            let tick_redraw = app.tick(now_ms());
            if need_redraw || tick_redraw {
                draw(app, &mut terminal)?;
            }
        }
        Ok(())
    })();
    app.terminal_active = false;
    let _ = ratatui::crossterm::execute!(std::io::stdout(), event::DisableMouseCapture);
    ratatui::restore();
    if let Some(session_id) = app.state.session_id.clone() {
        let title = app
            .state
            .store()
            .and_then(|store| store.open_session(&session_id).ok())
            .map(|meta| meta.title)
            .unwrap_or_default();
        omnicode_sdk::hooks_runtime_turn::session_end_for(
            &app.state.home,
            &app.state.config,
            &app.state.work_dir,
            &session_id,
            &title,
            "exit",
        );
    }
    result
}

/// Test hook exposing the mouse handler to integration tests.
#[doc(hidden)]
pub fn handle_mouse_for_test(app: &mut App, mouse: ratatui::crossterm::event::MouseEvent) -> bool {
    handle_mouse(app, mouse)
}

/// Wheel events scroll the transcript (old alt-screen wheel handler: one line
/// per notch, Alt multiplies by 5; wheel up moves toward older content). Only
/// when no page/approval/question owns the screen.
fn handle_mouse(app: &mut App, mouse: ratatui::crossterm::event::MouseEvent) -> bool {
    use ratatui::crossterm::event::{MouseButton, MouseEventKind};
    if app.page.is_some() || app.pending_approval.is_some() || app.pending_question.is_some() {
        return false;
    }
    let _ = MouseButton::Left;
    let step = if mouse
        .modifiers
        .contains(ratatui::crossterm::event::KeyModifiers::ALT)
    {
        5
    } else {
        1
    };
    match mouse.kind {
        MouseEventKind::ScrollUp => {
            app.scroll_by(-step);
            true
        }
        MouseEventKind::ScrollDown => {
            app.scroll_by(step);
            true
        }
        _ => false,
    }
}

fn draw(app: &mut App, terminal: &mut ratatui::DefaultTerminal) -> std::io::Result<()> {
    use ratatui::Frame;
    use ratatui::layout::Position;
    use ratatui::widgets::Paragraph;
    terminal.draw(|f: &mut Frame| {
        let area = f.area();
        let lines = app.render_lines(area.width, area.height);
        f.render_widget(Paragraph::new(lines), area);
        if let Some((x, y)) = app.editor_cursor(area.width, area.height) {
            f.set_cursor_position(Position::new(
                area.x + x.min(area.width.saturating_sub(1)),
                area.y + y.min(area.height.saturating_sub(1)),
            ));
        }
    })?;
    Ok(())
}
