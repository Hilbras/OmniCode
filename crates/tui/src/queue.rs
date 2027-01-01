//! Queued user input (old TUI `queuedMessages` / `QueuePaneComponent`).
//!
//! While a turn or a `!` shell command is running, submitting text queues it
//! instead of dropping it: the queue renders above the editor, drains one
//! message per finished turn/command, recalls the last item into the editor on
//! ↑ (empty draft), and `Ctrl+S` steers the queue (plus the draft) into the
//! running turn at its next step boundary.

use ratatui::text::{Line, Span};

use crate::app::{App, TranscriptKind};
use crate::keys::{KeyCode, KeyEvent};
use crate::theme::Palette;

/// What kind of input a queued item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueMode {
    /// Plain prompt sent to the model.
    Prompt,
    /// `!` shell command run after the current turn/command.
    Bash,
}

/// One queued input item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedMessage {
    pub text: String,
    pub mode: QueueMode,
    /// Hidden model-facing prompt (skill activation / goal continuation): no
    /// `❯` user line when it drains.
    pub hidden: bool,
}

impl QueuedMessage {
    pub fn prompt(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            mode: QueueMode::Prompt,
            hidden: false,
        }
    }
    pub fn hidden_prompt(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            mode: QueueMode::Prompt,
            hidden: true,
        }
    }
    pub fn bash(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            mode: QueueMode::Bash,
            hidden: false,
        }
    }
    /// Whether this item can be steered into a running turn (bash cannot).
    pub fn steerable(&self) -> bool {
        self.mode == QueueMode::Prompt
    }
}

impl App {
    /// Submit a user prompt: runs immediately when idle, otherwise queues it
    /// (the `❯` transcript line is added when the message is actually sent).
    pub(crate) fn submit_user_prompt(&mut self, text: &str) -> bool {
        if self.is_busy() {
            self.enqueue(QueuedMessage::prompt(text));
            return true;
        }
        self.add_transcript(TranscriptKind::User, text.to_string());
        self.start_prompt_turn(text)
    }

    /// Submit a model-facing-only prompt (goal continuation): no `❯` user
    /// line, and the wire `prompt_submitted` is marked hidden.
    pub(crate) fn submit_hidden_prompt(&mut self, text: &str) -> bool {
        if self.is_busy() {
            self.enqueue(QueuedMessage::hidden_prompt(text));
            return true;
        }
        self.hidden_next_prompt = true;
        self.start_prompt_turn(text)
    }

    /// Enqueue input submitted while busy.
    pub(crate) fn enqueue(&mut self, item: QueuedMessage) {
        if item.text.trim().is_empty() {
            return;
        }
        let prompt_id = format!("queued-{}", self.queued_messages.len() + 1);
        let prompt = item.text.clone();
        self.queued_messages.push(item);
        let queue_length = self.queued_messages.len();
        if let Some(session_id) = self.state.session_id.clone() {
            omnicode_sdk::hooks_runtime::user_prompt_queued(
                &self.state.home,
                &self.state.config,
                &self.state.work_dir,
                &session_id,
                "New Session",
                &prompt_id,
                &prompt,
                queue_length,
            );
        }
        self.scroll_to_bottom();
    }

    /// Remove and return the last queued item for ↑ recall (old
    /// `recallLastQueued`); steered-in-flight items are skipped.
    pub(crate) fn recall_last_queued(&mut self) -> Option<QueuedMessage> {
        if self.queued_messages.is_empty() {
            return None;
        }
        Some(self.queued_messages.pop().expect("non-empty checked"))
    }

    /// Shift the oldest queued item (old `shiftQueuedMessage`).
    pub(crate) fn shift_queued(&mut self) -> Option<QueuedMessage> {
        if self.queued_messages.is_empty() {
            None
        } else {
            Some(self.queued_messages.remove(0))
        }
    }

    /// Clear the queue (session reset / `/new`).
    pub(crate) fn clear_queue(&mut self) {
        self.queued_messages.clear();
    }

    /// After a turn or shell command finishes: drain one queued item. Bash
    /// items run as shell commands; prompt items start a new turn.
    pub(crate) fn drain_one_queued(&mut self) -> bool {
        if self.active_turn.is_some() || self.active_shell.is_some() {
            return false;
        }
        let Some(next) = self.shift_queued() else {
            return false;
        };
        match next.mode {
            QueueMode::Bash => self.run_shell_command(&next.text),
            QueueMode::Prompt => {
                if next.hidden {
                    self.hidden_next_prompt = true;
                } else {
                    self.add_transcript(TranscriptKind::User, next.text.clone());
                }
                self.start_prompt_turn(&next.text);
            }
        }
        true
    }

    /// Steer the prompt-only queue prefix into the running turn (old
    /// `Ctrl-S` / `steerQueuedMessagesIntoRunningTurn`). Bash items stop the
    /// prefix; an item that fails to steer stays queued in order (old queue
    /// hold semantics). Returns how many items were steered.
    pub(crate) fn steer_queue(&mut self) -> usize {
        let Some(turn) = self.active_turn.as_ref() else {
            return 0;
        };
        let handle = turn.handle.clone();
        let items = std::mem::take(&mut self.queued_messages);
        let mut queue: Vec<QueuedMessage> = Vec::new();
        let mut steered = 0usize;
        let mut blocked = false;
        for item in items {
            if !blocked && item.steerable() && handle.steer(&item.text).is_ok() {
                steered += 1;
                continue;
            }
            blocked = true;
            queue.push(item);
        }
        self.queued_messages = queue;
        steered
    }

    /// Handle queue-related keys (Ctrl+S steer, ↑ recall) when no page or
    /// approval panel owns the screen. Returns `Some(redraw)` when consumed.
    pub(crate) fn handle_queue_key(&mut self, ev: &KeyEvent) -> Option<bool> {
        // Ctrl+S while a turn runs: steer the queue (and the draft) into the
        // running turn immediately (old `editor.onCtrlS`).
        if ev.is_ctrl('s') && self.active_turn.is_some() && self.page.is_none() {
            self.steer_queue_and_draft();
            return Some(true);
        }
        // ↑ on an empty draft recalls the last queued item into the editor (old
        // `editor.onUpArrowEmpty`); a running turn or shell command is busy.
        if ev.code == KeyCode::Up
            && self.draft.is_empty()
            && !self.slash_active()
            && (self.active_turn.is_some() || self.active_shell.is_some())
            && let Some(recalled) = self.recall_last_queued()
        {
            self.state.shell_mode = recalled.mode == QueueMode::Bash;
            self.draft = recalled.text;
            self.cursor = self.draft.len();
            return Some(true);
        }
        None
    }

    /// Ctrl-S: steer the queued prompt prefix and the editor draft (if any)
    /// into the running turn; a bash item stops the queued prefix. Returns
    /// how many messages were steered.
    pub(crate) fn steer_queue_and_draft(&mut self) -> usize {
        if self.active_turn.is_none() {
            return 0;
        }
        let mut count = self.steer_queue();
        if !self.state.shell_mode && !self.draft.trim().is_empty() {
            let text = self.draft.trim().to_string();
            let handle = self.active_turn.as_ref().map(|t| t.handle.clone());
            if let Some(handle) = handle
                && handle.steer(&text).is_ok()
            {
                self.draft.clear();
                self.cursor = 0;
                self.slash_matches.clear();
                count += 1;
            }
        }
        count
    }

    /// Queue pane rendered above the editor (old `QueuePaneComponent`): a
    /// dim `─` rule, one `  ❯ text` row per item (single-line, clipped with
    /// `…`), and a dim hint row. Empty queue → no lines.
    pub fn queue_lines(&self, width: usize, palette: &Palette) -> Vec<Line<'static>> {
        if self.queued_messages.is_empty() || width == 0 {
            return Vec::new();
        }
        let mut lines = vec![Line::from(Span::styled(
            "─".repeat(width),
            palette.fg(palette.border),
        ))];
        let accent = palette.fg(palette.accent);
        let shell = palette.fg(palette.shell_mode);
        let dim = palette.fg(palette.text_dim);
        for item in &self.queued_messages {
            let single = item.text.split_whitespace().collect::<Vec<_>>().join(" ");
            let prefix = "  ❯ ";
            if item.mode == QueueMode::Bash {
                let avail = width.saturating_sub(prefix.len() + 2).max(1);
                let clipped = crate::pages::sessions_time::truncate_right(&single, avail);
                lines.push(Line::from(vec![
                    Span::styled(prefix, accent),
                    Span::styled(format!("$ {clipped}"), shell),
                ]));
            } else {
                let avail = width.saturating_sub(prefix.len()).max(1);
                let clipped = crate::pages::sessions_time::truncate_right(&single, avail);
                lines.push(Line::from(Span::styled(
                    format!("{prefix}{clipped}"),
                    accent,
                )));
            }
        }
        // Old hint: only advertise Ctrl-S when a steerable item exists and no
        // steer is in flight.
        let has_steerable = self.queued_messages.iter().any(|m| m.steerable());
        let can_steer = has_steerable && self.active_turn.is_some() && self.active_shell.is_none();
        let hint = if self.is_compacting() && self.active_turn.is_none() {
            "  ↑ to edit · will send after compaction"
        } else if can_steer {
            "  ↑ to edit · ctrl-s to steer immediately"
        } else {
            "  ↑ to edit · will send after current task"
        };
        lines.push(Line::from(Span::styled(
            crate::pages::sessions_time::truncate_right(hint, width),
            dim,
        )));
        lines
    }
}
