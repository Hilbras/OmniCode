//! Editor and exit key handling (spec 0028b): newline shortcuts, input undo,
//! Ctrl-G external editor, Esc Esc undo selector and double-press exit.

use std::time::Instant;

use crate::app::{App, TranscriptKind};
use crate::keys::{KeyCode, KeyEvent};
use crate::pages::Page;
use crate::pages::undo_selector::UndoSelectorPage;

impl App {
    /// Shift-Enter, Ctrl-J and the normalized `Newline` key insert a newline.
    pub(crate) fn is_newline_key(ev: &KeyEvent) -> bool {
        ev.is_ctrl('j') || ev.code == KeyCode::Newline || (ev.code == KeyCode::Enter && ev.shift)
    }

    /// Ctrl+C / Ctrl+D handling. `Some(redraw)` when consumed.
    pub(crate) fn handle_exit_keys(&mut self, ev: &KeyEvent) -> Option<bool> {
        if ev.is_ctrl('c') {
            if self.active_compaction.is_some() {
                self.cancel_compaction();
                return Some(true);
            }
            if self.active_turn.is_some() {
                self.cancel_turn();
                return Some(true);
            }
            let now = Instant::now();
            if now.duration_since(self.last_ctrl_c).as_secs_f64() < 2.0
                || now.duration_since(self.last_ctrl_d).as_secs_f64() < 2.0
            {
                self.exit = true;
                return Some(false);
            }
            self.last_ctrl_c = now;
            if self.draft.is_empty() {
                self.add_transcript(TranscriptKind::Info, "Press Ctrl+C again to exit");
                return Some(true);
            }
            self.push_draft_snapshot();
            self.draft.clear();
            self.cursor = 0;
            self.slash_matches.clear();
            self.completion_selected = 0;
            return Some(true);
        }
        if ev.is_ctrl('d')
            && self.draft.is_empty()
            && self.page.is_none()
            && self.pending_approval.is_none()
        {
            let now = Instant::now();
            if now.duration_since(self.last_ctrl_d).as_secs_f64() < 2.0
                || now.duration_since(self.last_ctrl_c).as_secs_f64() < 2.0
            {
                self.exit = true;
                return Some(false);
            }
            self.last_ctrl_d = now;
            self.add_transcript(TranscriptKind::Info, "Press Ctrl+D again to exit");
            return Some(true);
        }
        None
    }

    /// Escape in the editor: cancel compaction/turn, clear the draft, or open
    /// the undo selector on a second consecutive idle Escape.
    pub(crate) fn handle_escape_key(&mut self) -> bool {
        if self.active_compaction.is_some() {
            self.cancel_compaction();
            self.last_escape = None;
            return true;
        }
        if self.active_turn.is_some() {
            self.cancel_turn();
            self.last_escape = None;
            return true;
        }
        if !self.draft.is_empty() {
            self.push_draft_snapshot();
            self.draft.clear();
            self.cursor = 0;
            self.slash_matches.clear();
            self.completion_selected = 0;
            self.last_escape = Some(Instant::now());
            return true;
        }
        let now = Instant::now();
        let second = self
            .last_escape
            .is_some_and(|at| now.duration_since(at).as_secs_f64() < 1.5);
        if second {
            self.last_escape = None;
            match UndoSelectorPage::load(&self.state) {
                Ok(Some(page)) => self.page = Some(Page::UndoSelector(page)),
                Ok(None) => {
                    self.add_transcript(TranscriptKind::Info, "Nothing to undo.");
                }
                Err(error) => {
                    self.add_transcript(TranscriptKind::Error, error);
                }
            }
            return true;
        }
        self.last_escape = Some(now);
        false
    }

    /// Enter: submit the prose, `!` shell command or slash command.
    pub(crate) fn handle_enter_key(&mut self) -> bool {
        let text = self.draft.trim().to_string();
        self.slash_matches.clear();
        self.completion_selected = 0;
        self.draft.clear();
        self.cursor = 0;
        self.clear_draft_undo();
        if text.is_empty() {
            return true;
        }
        self.scroll_to_bottom();
        if self.btw_panel.is_some() && !text.starts_with('/') {
            self.start_btw_question(&text);
        } else if self.state.shell_mode {
            // Submitting always exits bash mode (the `!` is consumed).
            self.state.shell_mode = false;
            if self.active_turn.is_some() || self.active_shell.is_some() {
                // Busy: queue the shell command (old `mode: 'bash'`).
                self.enqueue(crate::queue::QueuedMessage::bash(&text));
            } else {
                self.run_shell_command(&text);
            }
        } else if text.starts_with('/') {
            self.dispatch_slash(&text);
        } else {
            // Busy: queue instead of dropping (old `queuedMessages`).
            self.submit_user_prompt(&text);
        }
        true
    }

    /// Ctrl-G: launch the resolved external editor (or queue it for the
    /// terminal loop to suspend/resume around the editor).
    pub(crate) fn handle_editor_shortcut(&mut self) -> bool {
        let prefs = crate::tui_prefs::load(&self.state.home).unwrap_or_default();
        let Some(editor) = crate::editor_launch::resolve_editor(&prefs, None) else {
            self.add_transcript(
                TranscriptKind::Error,
                "No editor configured. Set editor in tui.toml, $VISUAL or $EDITOR.",
            );
            return true;
        };
        if self.terminal_active {
            self.pending_editor = Some(editor);
            true
        } else {
            self.run_external_editor(&editor)
        }
    }

    /// Run `editor` on the current draft and store the result.
    pub fn run_external_editor(&mut self, editor: &str) -> bool {
        let initial = self.draft.clone();
        match crate::editor_launch::edit_text(editor, &initial) {
            Ok(text) => {
                self.set_draft_with_undo(text);
                self.add_transcript(TranscriptKind::Notice, "Updated input from editor.");
                true
            }
            Err(err) => {
                self.add_transcript(TranscriptKind::Error, format!("Editor failed: {err}"));
                true
            }
        }
    }

    /// Insert a newline (Shift-Enter / Ctrl-J).
    pub(crate) fn handle_newline_key(&mut self) -> bool {
        self.insert_draft_newline();
        true
    }
}
