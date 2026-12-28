//! `/btw` side-question panel (old `BtwPanelComponent` + controller).
//!
//! Runs the read-only side conversation on a worker thread, streams answer and
//! thinking deltas into a bordered panel above the editor, supports follow-up
//! questions while open, scrolling, failure copy and Esc close.

use std::sync::mpsc::{Receiver, channel};

use ratatui::text::{Line, Span};

use omnicode_providers::StreamEvent;
use omnicode_sdk::btw::{SideAnswer, ask_side_question_streaming};

use crate::app::App;
use crate::keys::KeyCode;
use crate::theme::Palette;

const THINKING_PREVIEW_LINES: usize = 4;

#[derive(Debug)]
pub enum BtwMsg {
    Delta {
        text: Option<String>,
        thinking: Option<String>,
    },
    Done(Box<SideAnswer>),
    Failed(String),
}

#[derive(Debug)]
struct BtwTurn {
    prompt: String,
    answer: String,
    thinking: String,
    error: Option<String>,
    running: bool,
}

impl BtwTurn {
    fn new(prompt: &str) -> Self {
        Self {
            prompt: prompt.to_string(),
            answer: String::new(),
            thinking: String::new(),
            error: None,
            running: true,
        }
    }
}

#[derive(Debug)]
pub struct BtwPanel {
    turns: Vec<BtwTurn>,
    notices: Vec<String>,
    rx: Option<Receiver<BtwMsg>>,
    follow_tail: std::cell::Cell<bool>,
    scroll_top: std::cell::Cell<usize>,
    max_scroll: std::cell::Cell<usize>,
}

impl Default for BtwPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl BtwPanel {
    pub fn new() -> Self {
        Self {
            turns: Vec::new(),
            notices: Vec::new(),
            rx: None,
            follow_tail: std::cell::Cell::new(true),
            scroll_top: std::cell::Cell::new(0),
            max_scroll: std::cell::Cell::new(0),
        }
    }

    pub fn is_running(&self) -> bool {
        self.turns.last().is_some_and(|t| t.running)
    }

    pub fn is_empty(&self) -> bool {
        self.turns.is_empty()
    }

    fn add_notice(&mut self, notice: impl Into<String>) {
        self.notices.push(notice.into());
    }

    fn push_turn(&mut self, prompt: &str, rx: Receiver<BtwMsg>) {
        self.turns.push(BtwTurn::new(prompt));
        self.rx = Some(rx);
        self.notices.clear();
        self.follow_tail.set(true);
    }

    /// Poll the side-question worker; returns true when a redraw is needed.
    pub fn tick(&mut self) -> bool {
        let mut redraw = false;
        loop {
            let msg = match self.rx.as_ref().map(Receiver::try_recv) {
                Some(Ok(msg)) => msg,
                Some(Err(std::sync::mpsc::TryRecvError::Empty)) | None => break,
                Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                    if let Some(turn) = self.turns.last_mut()
                        && turn.running
                    {
                        turn.running = false;
                        turn.error =
                            Some("Failed to send /btw prompt: side question closed".into());
                    }
                    self.rx = None;
                    redraw = true;
                    break;
                }
            };
            redraw = true;
            let Some(turn) = self.turns.last_mut() else {
                continue;
            };
            match msg {
                BtwMsg::Delta { text, thinking } => {
                    if let Some(text) = text {
                        turn.answer.push_str(&text);
                    }
                    if let Some(thinking) = thinking {
                        turn.thinking.push_str(&thinking);
                    }
                }
                BtwMsg::Done(answer) => {
                    turn.answer = answer.text;
                    turn.thinking = answer.thinking;
                    turn.running = false;
                    self.rx = None;
                }
                BtwMsg::Failed(error) => {
                    turn.error = Some(error);
                    turn.running = false;
                    self.rx = None;
                }
            }
        }
        redraw
    }

    /// Scroll the panel body while the editor draft is empty.
    pub fn handle_scroll_key(&mut self, code: &KeyCode) -> Option<bool> {
        let step = match code {
            KeyCode::Up => -1isize,
            KeyCode::Down => 1,
            KeyCode::PageUp => -10,
            KeyCode::PageDown => 10,
            _ => return None,
        };
        let max = self.max_scroll.get();
        if max == 0 {
            return Some(false);
        }
        let current = if self.follow_tail.get() {
            max
        } else {
            self.scroll_top.get().min(max)
        };
        let next = if step < 0 {
            current.saturating_sub(step.unsigned_abs())
        } else {
            (current + step as usize).min(max)
        };
        self.scroll_top.set(next);
        self.follow_tail.set(next >= max);
        Some(true)
    }

    /// Render the panel; `max_rows` is the body row budget (old terminal/3).
    pub fn lines(&self, width: usize, max_rows: usize, palette: &Palette) -> Vec<Line<'static>> {
        let width = width.max(12);
        let border = palette.fg(palette.border);
        let content_width = width.saturating_sub(4).max(1);
        let mut all: Vec<Line<'static>> = Vec::new();
        if self.turns.is_empty() {
            all.push(Line::from(Span::styled(
                "Ready for a side question…".to_string(),
                palette.fg(palette.text_dim),
            )));
        }
        for (i, turn) in self.turns.iter().enumerate() {
            if i > 0 {
                all.push(Line::from(""));
            }
            let prompt = format!("Q: {}", turn.prompt);
            for row in crate::markdown::wrap_plain(&prompt, content_width) {
                all.push(Line::from(Span::styled(row, palette.fg(palette.accent))));
            }
            let answer = turn.answer.trim();
            let thinking = turn.thinking.trim();
            if !answer.is_empty() {
                all.extend(crate::markdown::render_markdown(
                    answer,
                    content_width,
                    palette,
                ));
            } else if !thinking.is_empty() {
                let rows: Vec<&str> = thinking.lines().collect();
                let start = rows.len().saturating_sub(THINKING_PREVIEW_LINES);
                for row in &rows[start..] {
                    all.push(Line::from(Span::styled(
                        format!("  {row}"),
                        palette.fg(palette.text_dim),
                    )));
                }
            } else if turn.error.is_none() {
                all.push(Line::from(Span::styled(
                    "Waiting for answer…".to_string(),
                    palette.fg(palette.text_dim),
                )));
            }
            if let Some(error) = &turn.error {
                for row in crate::markdown::wrap_plain(error, content_width) {
                    all.push(Line::from(Span::styled(row, palette.fg(palette.error))));
                }
            }
        }
        for notice in &self.notices {
            for row in crate::markdown::wrap_plain(notice, content_width) {
                all.push(Line::from(Span::styled(row, palette.fg(palette.text_dim))));
            }
        }
        let rows = max_rows.max(1);
        let max_scroll = all.len().saturating_sub(rows);
        self.max_scroll.set(max_scroll);
        let start = if self.follow_tail.get() {
            self.scroll_top.set(max_scroll);
            max_scroll
        } else {
            self.scroll_top.get().min(max_scroll)
        };
        let truncated = max_scroll > 0;
        let hint = if truncated {
            " · Esc close · ↑↓ scroll "
        } else {
            " · Esc close "
        };
        let title = vec![
            Span::styled("╭", border),
            Span::styled(" BTW ", palette.bold(palette.accent)),
            Span::styled("─", border),
            Span::styled(hint.to_string(), palette.fg(palette.text_muted)),
        ];
        let used: usize = title
            .iter()
            .map(|s| crate::markdown::display_width(&s.content))
            .sum();
        let mut top = title;
        top.push(Span::styled(
            "─".repeat(width.saturating_sub(used + 1)),
            border,
        ));
        top.push(Span::styled("╮", border));
        let mut out = vec![Line::from(""), Line::from(top)];
        for line in all.iter().skip(start).take(rows) {
            let raw: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
            let clipped = clip_cells(&raw, content_width);
            let pad = content_width.saturating_sub(crate::markdown::display_width(&clipped));
            out.push(Line::from(vec![
                Span::styled("│", border),
                Span::raw(" "),
                Span::raw(clipped),
                Span::raw(" ".repeat(pad + 1)),
                Span::styled("│", border),
            ]));
        }
        out
    }
}

impl App {
    /// Start `/btw` or a follow-up question in the open side panel.
    pub(crate) fn start_btw_question(&mut self, prompt: &str) {
        let prompt = prompt.trim();
        if prompt.is_empty() {
            return;
        }
        if self
            .btw_panel
            .as_ref()
            .is_some_and(|panel| panel.is_running())
        {
            if let Some(panel) = self.btw_panel.as_mut() {
                panel.add_notice("Wait for /btw to finish before sending another question.");
            }
            return;
        }
        let handle = match self.with_session_handle() {
            Ok(handle) => handle,
            Err(message) => {
                self.add_transcript(
                    crate::app::TranscriptKind::Error,
                    format!("Failed to start /btw: {message}"),
                );
                return;
            }
        };
        let config = self.state.config.clone();
        let cwd = self.state.work_dir.clone();
        let prompt_owned = prompt.to_string();
        let (tx, rx) = channel::<BtwMsg>();
        std::thread::spawn(move || {
            let result =
                ask_side_question_streaming(&handle, &config, &cwd, &prompt_owned, |event| {
                    match event {
                        StreamEvent::TextDelta { text } => {
                            let _ = tx.send(BtwMsg::Delta {
                                text: Some(text.clone()),
                                thinking: None,
                            });
                        }
                        StreamEvent::ThinkingDelta { text } => {
                            let _ = tx.send(BtwMsg::Delta {
                                text: None,
                                thinking: Some(text.clone()),
                            });
                        }
                        _ => {}
                    }
                });
            match result {
                Ok(answer) => {
                    let _ = tx.send(BtwMsg::Done(Box::new(answer)));
                }
                Err(err) => {
                    let _ = tx.send(BtwMsg::Failed(format!(
                        "Failed to start /btw: {}",
                        err.message
                    )));
                }
            }
        });
        let panel = self.btw_panel.get_or_insert_with(BtwPanel::new);
        panel.push_turn(prompt, rx);
    }

    pub(crate) fn close_btw_panel(&mut self) -> bool {
        self.btw_panel.take().is_some()
    }

    pub(crate) fn tick_btw(&mut self) -> bool {
        self.btw_panel.as_mut().is_some_and(BtwPanel::tick)
    }
}

fn clip_cells(text: &str, width: usize) -> String {
    if crate::markdown::display_width(text) <= width {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + w + 1 > width {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
}
