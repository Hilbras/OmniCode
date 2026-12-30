//! Foreground `!` shell commands (old `runShellCommandFromInput` +
//! `ShellRunComponent`): echo, live tail while running, sanitized result.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use ratatui::text::{Line, Span};

use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::tasks::TaskManager;
use omnicode_sdk::tools::contract::ToolUpdate;
use omnicode_sdk::tools::{TaskKind, TaskPort, TaskSnapshot, TaskSpec, TaskStatus};

use crate::app::{App, TranscriptKind};
use crate::motion::ActivityMode;
use crate::theme::Palette;

/// Live state of a foreground `!` shell command.
#[derive(Debug)]
pub struct ShellRun {
    pub command: String,
    pub combined: String,
    pub finished: bool,
    pub is_error: bool,
    pub started: Instant,
    pub rx: Option<Receiver<ShellMsg>>,
    pub task_id: Option<String>,
    pub manager: Option<Arc<TaskManager>>,
}

#[derive(Debug)]
pub enum ShellMsg {
    Output(String),
    Done {
        stdout: String,
        stderr: String,
        is_error: bool,
    },
}

const RUNNING_TAIL_LINES: usize = 5;
const PREVIEW_LINES: usize = 10;
const MAX_COMBINED_CHARS: usize = 256 * 1024;
const KEEP_COMBINED_CHARS: usize = 64 * 1024;

impl App {
    /// Run a `!` shell command in the workspace directory via the session
    /// task manager (so Ctrl+B can background it and `/tasks` can see it).
    pub(crate) fn run_shell_command(&mut self, command: &str) {
        let command = command.trim();
        if command.is_empty() {
            return;
        }
        if self.active_turn.is_some() || self.active_shell.is_some() {
            self.enqueue(crate::queue::QueuedMessage::bash(command));
            return;
        }
        self.add_transcript(
            TranscriptKind::ShellInput(command.to_string()),
            String::new(),
        );
        let Some(manager) = self.shell_task_manager() else {
            self.add_transcript(
                TranscriptKind::Error,
                "Could not open the session task manager for the shell command.",
            );
            return;
        };
        let (tx, rx) = channel::<ShellMsg>();
        let sink = tx.clone();
        let on_update = Arc::new(move |update: ToolUpdate| {
            let _ = sink.send(ShellMsg::Output(update.text));
        });
        let spec = TaskSpec {
            program: "/bin/bash".into(),
            args: vec!["-c".into(), command.to_string()],
            cwd: self.state.work_dir.clone(),
            description: format!("! {command}"),
            timeout_ms: None,
            on_update: Some(on_update),
            done_tx: None,
            kind: TaskKind::Process,
            owner_turn: None,
            output_path: None,
            detached: false,
            sandbox_launch: None,
            env: None,
            keep_alive: None,
        };
        let task_id = match manager.start(spec) {
            Ok(id) => id,
            Err(err) => {
                self.add_transcript(
                    TranscriptKind::Error,
                    format!("Failed to start shell command: {err}"),
                );
                return;
            }
        };
        self.active_shell = Some(ShellRun {
            command: command.to_string(),
            combined: String::new(),
            finished: false,
            is_error: false,
            started: Instant::now(),
            rx: Some(rx),
            task_id: Some(task_id),
            manager: Some(manager),
        });
        self.activity = ActivityMode::Waiting;
        self.started_at = Instant::now();
    }

    fn shell_task_manager(&mut self) -> Option<Arc<TaskManager>> {
        let options = HarnessOptions::new(&self.state.home)
            .with_cwd(&self.state.work_dir)
            .with_trusted(self.state.trusted);
        let harness = omnicode_sdk::Harness::with_options(options).ok()?;
        let handle = crate::agent_turn_live::ensure_session(self, &harness).ok()?;
        Some(omnicode_sdk::task_runtime::session_task_manager(
            &handle,
            &self.state.config,
        ))
    }

    /// Move the running `!` shell command into the background (Ctrl+B).
    pub(crate) fn background_active_shell(&mut self) -> bool {
        let Some(run) = self.active_shell.take() else {
            return false;
        };
        if let (Some(task_id), Some(manager)) = (run.task_id.clone(), run.manager.clone()) {
            manager.mark_detached(&task_id);
            self.activity = ActivityMode::Hidden;
            self.add_transcript(
                TranscriptKind::Notice,
                format!("Backgrounded {task_id}. Use /tasks to view output or stop it."),
            );
            self.drain_one_queued();
            true
        } else {
            self.active_shell = Some(run);
            false
        }
    }

    /// Drain shell output/result messages and terminal snapshots. Returns true
    /// when a redraw is due.
    pub(crate) fn tick_shell(&mut self) -> bool {
        let mut redraw = false;
        while let Some(rx) = self.active_shell.as_mut().and_then(|run| run.rx.as_ref()) {
            let Ok(msg) = rx.try_recv() else { break };
            redraw = true;
            match msg {
                ShellMsg::Output(text) => {
                    if let Some(run) = self.active_shell.as_mut() {
                        run.combined.push_str(&text);
                        if run.combined.chars().count() > MAX_COMBINED_CHARS {
                            let skip = run.combined.chars().count() - KEEP_COMBINED_CHARS;
                            let tail: String = run.combined.chars().skip(skip).collect();
                            run.combined = tail;
                        }
                    }
                }
                ShellMsg::Done {
                    stdout,
                    stderr,
                    is_error,
                } => {
                    self.active_shell = None;
                    self.activity = ActivityMode::Hidden;
                    self.add_transcript(
                        TranscriptKind::ShellOutput {
                            stdout,
                            stderr,
                            is_error,
                        },
                        String::new(),
                    );
                    self.drain_one_queued();
                }
            }
        }
        let terminal: Option<TaskSnapshot> = self.active_shell.as_ref().and_then(|run| {
            let id = run.task_id.as_ref()?;
            let manager = run.manager.as_ref()?;
            let snapshot = manager.snapshot(id)?;
            snapshot.status.is_terminal().then_some(snapshot)
        });
        if let Some(snapshot) = terminal {
            self.active_shell = None;
            self.activity = ActivityMode::Hidden;
            let is_error = snapshot.status != TaskStatus::Completed;
            self.add_transcript(
                TranscriptKind::ShellOutput {
                    stdout: snapshot.stdout,
                    stderr: snapshot.stderr,
                    is_error,
                },
                String::new(),
            );
            self.drain_one_queued();
            redraw = true;
        }
        redraw
    }
}

/// Strip terminal control sequences from captured output (old
/// `sanitizeShellOutput`), keeping `\n` and `\t`.
pub fn sanitize_shell_output(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == 0x1b {
            // ESC ] ... BEL / ST (OSC)
            if i + 1 < bytes.len() && bytes[i + 1] == b']' {
                i += 2;
                while i < bytes.len() {
                    if bytes[i] == 0x07 {
                        i += 1;
                        break;
                    }
                    if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                        i += 2;
                        break;
                    }
                    i += 1;
                }
                continue;
            }
            // ESC [ params final (CSI)
            if i + 1 < bytes.len() && bytes[i + 1] == b'[' {
                i += 2;
                while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
                continue;
            }
            // ESC followed by one char
            i += 2;
            continue;
        }
        if (b < 0x20 && b != b'\n' && b != b'\t') || b == 0x7f {
            i += 1;
            continue;
        }
        // Copy a full UTF-8 scalar when one starts at `i`.
        if b < 0x80 {
            out.push(b as char);
            i += 1;
        } else {
            let width = if b >= 0xf0 {
                4
            } else if b >= 0xe0 {
                3
            } else if b >= 0xc0 {
                2
            } else {
                1
            };
            let end = (i + width).min(bytes.len());
            if let Ok(s) = std::str::from_utf8(&bytes[i..end]) {
                out.push_str(s);
            } else {
                out.push('\u{fffd}');
            }
            i = end;
        }
    }
    out
}

/// Render the live running card (old `ShellRunComponent.renderText`):
/// last 5 dim rows (+N lines overflow), elapsed timing.
pub fn running_lines(
    run: &ShellRun,
    palette: &Palette,
    _now_ms: u64,
    width: usize,
) -> Vec<Line<'static>> {
    let trimmed = sanitize_shell_output(&run.combined);
    let trimmed = trimmed.trim_end();
    let dim = palette.fg(palette.text_dim);
    let mut lines = Vec::new();
    if trimmed.is_empty() {
        lines.push(Line::from(Span::styled("   Running…".to_string(), dim)));
    } else {
        let rows: Vec<&str> = trimmed.lines().collect();
        let start = rows.len().saturating_sub(RUNNING_TAIL_LINES);
        for row in &rows[start..] {
            let clipped = clip(row, width.saturating_sub(3).max(8));
            lines.push(Line::from(Span::styled(format!("   {clipped}"), dim)));
        }
        if start > 0 {
            lines.push(Line::from(Span::styled(
                format!("   +{start} lines"),
                palette.fg(palette.text_muted),
            )));
        }
    }
    let secs = run.started.elapsed().as_secs();
    lines.push(Line::from(Span::styled(
        format!("   ({secs}s)"),
        palette.fg(palette.text_muted),
    )));
    lines.push(Line::from(Span::styled(
        "   (ctrl+b to run in background)",
        palette.fg(palette.text_dim),
    )));
    lines
}

/// Render a finished `!` shell result (old `formatBashOutputForDisplay` +
/// `TruncatedOutputComponent` with a 10-row collapsed preview).
pub fn output_lines(
    stdout: &str,
    stderr: &str,
    is_error: bool,
    expanded: bool,
    palette: &Palette,
    width: usize,
) -> Vec<Line<'static>> {
    let dim = palette.fg(palette.text_dim);
    let err_style = if is_error {
        palette.fg(palette.error)
    } else {
        dim
    };
    let clean_out = sanitize_shell_output(stdout).trim_end().to_string();
    let clean_err = sanitize_shell_output(stderr).trim_end().to_string();
    let mut rows: Vec<(String, ratatui::style::Style)> = Vec::new();
    for line in clean_out.lines() {
        rows.push((line.to_string(), dim));
    }
    for line in clean_err.lines() {
        rows.push((line.to_string(), err_style));
    }
    if rows.is_empty() {
        rows.push(("(no output)".to_string(), dim));
    }
    let mut wrapped: Vec<(String, ratatui::style::Style)> = Vec::new();
    for (row, style) in rows {
        for piece in crate::markdown::wrap_plain(&row, width.saturating_sub(3).max(8)) {
            wrapped.push((piece, style));
        }
    }
    let mut lines = vec![Line::from("")];
    if expanded || wrapped.len() <= PREVIEW_LINES {
        for (row, style) in wrapped {
            lines.push(Line::from(Span::styled(format!("   {row}"), style)));
        }
        return lines;
    }
    for (row, style) in wrapped.iter().take(PREVIEW_LINES) {
        lines.push(Line::from(Span::styled(format!("   {row}"), *style)));
    }
    let remaining = wrapped.len() - PREVIEW_LINES;
    lines.push(Line::from(Span::styled(
        format!("   … ({remaining} more lines, ctrl+o to expand)"),
        palette.fg(palette.text_muted),
    )));
    lines
}

fn clip(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let cut: String = text.chars().take(width.saturating_sub(1)).collect();
    format!("{cut}…")
}
