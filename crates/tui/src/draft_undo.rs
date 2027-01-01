//! Draft input editing with undo history (spec 0028b): snapshots are pushed
//! before every mutating edit; `Ctrl--` restores the previous draft/cursor.

use crate::app::App;

const MAX_DRAFT_UNDO: usize = 100;

impl App {
    /// Remember the current draft/cursor before an edit.
    pub(crate) fn push_draft_snapshot(&mut self) {
        if self.draft_undo.len() >= MAX_DRAFT_UNDO {
            self.draft_undo.remove(0);
        }
        self.draft_undo.push((self.draft.clone(), self.cursor));
    }

    pub(crate) fn clear_draft_undo(&mut self) {
        self.draft_undo.clear();
    }

    /// `Ctrl--`: restore the previous draft/cursor snapshot.
    pub(crate) fn undo_draft(&mut self) -> bool {
        if let Some((draft, cursor)) = self.draft_undo.pop() {
            self.draft = draft;
            self.cursor = cursor.min(self.draft.len());
            self.slash_matches.clear();
            self.completion_selected = 0;
            true
        } else {
            false
        }
    }

    /// Replace the draft (editor result / command edit) while keeping undo.
    pub(crate) fn set_draft_with_undo(&mut self, text: String) {
        if text == self.draft {
            return;
        }
        self.push_draft_snapshot();
        self.draft = text;
        self.cursor = self.draft.len();
        self.slash_matches.clear();
        self.completion_selected = 0;
    }

    /// Insert one printable character at the cursor.
    pub(crate) fn insert_draft_char(&mut self, c: char) {
        self.push_draft_snapshot();
        if self.cursor >= self.draft.len() {
            self.draft.push(c);
        } else {
            self.draft.insert(self.cursor, c);
        }
        self.cursor += c.len_utf8();
        if !self.state.shell_mode {
            self.update_slash_matches();
        }
    }

    /// Insert a newline at the cursor (Shift-Enter / Ctrl-J).
    pub(crate) fn insert_draft_newline(&mut self) {
        self.push_draft_snapshot();
        let pos = self.cursor.min(self.draft.len());
        self.draft.insert(pos, '\n');
        self.cursor = pos + 1;
        if !self.state.shell_mode {
            self.update_slash_matches();
        }
    }

    /// Insert pasted text at the cursor.
    pub(crate) fn insert_draft_str(&mut self, text: &str, replace: bool) {
        if replace {
            self.set_draft_with_undo(text.to_string());
            return;
        }
        if text.is_empty() {
            return;
        }
        self.push_draft_snapshot();
        if self.cursor >= self.draft.len() {
            self.draft.push_str(text);
        } else {
            self.draft.insert_str(self.cursor, text);
        }
        self.cursor = self.cursor.saturating_add(text.len()).min(self.draft.len());
        if !self.state.shell_mode {
            self.update_slash_matches();
        }
    }

    /// Backspace one character; returns true for redraw.
    pub(crate) fn backspace_draft(&mut self) -> bool {
        if self.cursor > 0 {
            self.push_draft_snapshot();
            self.cursor -= 1;
            self.draft.remove(self.cursor);
            self.update_slash_matches();
        }
        true
    }

    /// Delete the character under the cursor; returns true for redraw.
    pub(crate) fn delete_draft(&mut self) -> bool {
        if self.cursor < self.draft.len() {
            self.push_draft_snapshot();
            self.draft.remove(self.cursor);
            self.update_slash_matches();
        }
        true
    }
}
