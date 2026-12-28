//! Question dialog key handling (old `QuestionDialogComponent.handleInput`).

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::question::{QuestionKey, QuestionPage, next_char_boundary, prev_char_boundary};

impl QuestionPage {
    pub fn handle_key(&mut self, ev: &KeyEvent) -> QuestionKey {
        if ev.code == KeyCode::Escape || ev.is_ctrl('c') || ev.is_ctrl('d') {
            return QuestionKey::Dismiss;
        }
        if ev.is_ctrl('o') {
            return QuestionKey::Continue;
        }
        if self.is_editing_other() {
            return self.handle_other_input(ev);
        }
        if self.is_submit_tab() {
            return self.handle_submit_input(ev);
        }
        let Some(q_idx) = self.current_question_index() else {
            return QuestionKey::Continue;
        };
        let option_count = self.display_options(q_idx).len();
        if option_count == 0 {
            return QuestionKey::Continue;
        }
        match ev.code {
            KeyCode::Up => {
                self.move_question_cursor(-1);
                QuestionKey::Continue
            }
            KeyCode::Down => {
                self.move_question_cursor(1);
                QuestionKey::Continue
            }
            KeyCode::Left => {
                self.goto_tab(-1);
                QuestionKey::Continue
            }
            KeyCode::Right | KeyCode::Tab => {
                self.goto_tab(1);
                QuestionKey::Continue
            }
            KeyCode::Enter => {
                let cursor = self.current_cursor();
                self.activate_question_option(cursor)
            }
            _ => {
                if let Some(c) = ev.printable() {
                    if let Some(d) = c.to_digit(10)
                        && d >= 1
                        && (d as usize) <= option_count
                    {
                        let idx = d as usize - 1;
                        self.cursors[q_idx] = idx;
                        return self.activate_question_option(idx);
                    }
                    if c == ' ' && self.request.questions[q_idx].multi_select {
                        let cursor = self.current_cursor();
                        return self.activate_question_option(cursor);
                    }
                }
                QuestionKey::Continue
            }
        }
    }

    fn handle_other_input(&mut self, ev: &KeyEvent) -> QuestionKey {
        let Some(q_idx) = self.current_question_index() else {
            return QuestionKey::Continue;
        };
        match ev.code {
            KeyCode::Tab => {
                self.sync_other_draft(q_idx);
                self.editing_other = false;
                self.goto_tab(1);
                return QuestionKey::Continue;
            }
            KeyCode::Up => {
                self.sync_other_draft(q_idx);
                self.editing_other = false;
                self.move_question_cursor(-1);
                return QuestionKey::Continue;
            }
            KeyCode::Down => {
                self.sync_other_draft(q_idx);
                self.editing_other = false;
                self.move_question_cursor(1);
                return QuestionKey::Continue;
            }
            KeyCode::Enter => {
                return self.commit_other_input(None);
            }
            KeyCode::Left => {
                if self.other_cursor > 0 {
                    self.other_cursor = prev_char_boundary(&self.other_input, self.other_cursor);
                }
            }
            KeyCode::Right => {
                if self.other_cursor < self.other_input.len() {
                    self.other_cursor = next_char_boundary(&self.other_input, self.other_cursor);
                }
            }
            KeyCode::Home => self.other_cursor = 0,
            KeyCode::End => self.other_cursor = self.other_input.len(),
            KeyCode::Backspace => {
                if self.other_cursor > 0 {
                    let start = prev_char_boundary(&self.other_input, self.other_cursor);
                    self.other_input.replace_range(start..self.other_cursor, "");
                    self.other_cursor = start;
                }
            }
            KeyCode::Delete => {
                if self.other_cursor < self.other_input.len() {
                    let end = next_char_boundary(&self.other_input, self.other_cursor);
                    self.other_input.replace_range(self.other_cursor..end, "");
                }
            }
            KeyCode::Char(c) if !ev.ctrl && !ev.alt => {
                let mut buf = [0u8; 4];
                let s = c.encode_utf8(&mut buf);
                self.other_input.insert_str(self.other_cursor, s);
                self.other_cursor += s.len();
            }
            _ => {}
        }
        self.sync_other_draft(q_idx);
        QuestionKey::Continue
    }

    fn handle_submit_input(&mut self, ev: &KeyEvent) -> QuestionKey {
        let len = 2usize;
        match ev.code {
            KeyCode::Up => {
                self.submit_action_idx = (self.submit_action_idx + len - 1) % len;
                QuestionKey::Continue
            }
            KeyCode::Down => {
                self.submit_action_idx = (self.submit_action_idx + 1) % len;
                QuestionKey::Continue
            }
            KeyCode::Left => {
                self.goto_tab(-1);
                QuestionKey::Continue
            }
            KeyCode::Right | KeyCode::Tab => {
                self.goto_tab(1);
                QuestionKey::Continue
            }
            KeyCode::Enter => match self.submit_action_idx {
                1 => QuestionKey::Dismiss,
                _ => QuestionKey::Submit(self.answers_vec()),
            },
            _ => {
                if let Some(c) = ev.printable() {
                    if c == '1' {
                        self.submit_action_idx = 0;
                        return QuestionKey::Submit(self.answers_vec());
                    }
                    if c == '2' {
                        self.submit_action_idx = 1;
                        return QuestionKey::Dismiss;
                    }
                }
                QuestionKey::Continue
            }
        }
    }

    fn goto_tab(&mut self, target_delta: isize) {
        let total = self.total_tabs();
        if total == 0 {
            return;
        }
        let cur = self.current_tab as isize;
        let wrapped = (cur + target_delta).rem_euclid(total as isize) as usize;
        if wrapped == self.current_tab {
            return;
        }
        self.current_tab = wrapped;
        self.editing_other = false;
        if self.is_submit_tab() {
            self.submit_action_idx = 0;
        }
    }

    fn move_question_cursor(&mut self, delta: isize) {
        let Some(q_idx) = self.current_question_index() else {
            return;
        };
        let total = self.display_options(q_idx).len();
        if total == 0 {
            return;
        }
        let cur = self.current_cursor() as isize;
        self.cursors[q_idx] = (cur + delta).rem_euclid(total as isize) as usize;
    }

    fn activate_question_option(&mut self, option_idx: usize) -> QuestionKey {
        let Some(q_idx) = self.current_question_index() else {
            return QuestionKey::Continue;
        };
        self.cursors[q_idx] = option_idx;
        self.editing_other = false;
        if self.is_other_option(q_idx, option_idx) {
            if self.request.questions[q_idx].multi_select && self.multi[q_idx].contains(&option_idx)
            {
                self.multi[q_idx].remove(&option_idx);
                self.update_answer(q_idx);
                return QuestionKey::Continue;
            }
            self.enter_other_input(q_idx);
            return QuestionKey::Continue;
        }
        if self.request.questions[q_idx].multi_select {
            if self.multi[q_idx].contains(&option_idx) {
                self.multi[q_idx].remove(&option_idx);
            } else {
                self.multi[q_idx].insert(option_idx);
            }
            self.update_answer(q_idx);
            return QuestionKey::Continue;
        }
        self.single[q_idx] = Some(option_idx);
        self.committed_other[q_idx] = None;
        self.update_answer(q_idx);
        self.advance_after_single_select(q_idx);
        self.maybe_submit_single_question()
            .map(QuestionKey::Submit)
            .unwrap_or(QuestionKey::Continue)
    }

    fn enter_other_input(&mut self, q_idx: usize) {
        self.cursors[q_idx] = self.other_option_index(q_idx);
        self.editing_other = true;
        self.other_input = self.other_draft_value(q_idx);
        self.other_cursor = self.other_input.len();
    }

    fn commit_other_input(&mut self, raw_value: Option<String>) -> QuestionKey {
        let Some(q_idx) = self.current_question_index() else {
            return QuestionKey::Continue;
        };
        let value = raw_value
            .unwrap_or_else(|| self.other_input.clone())
            .trim()
            .to_string();
        if value.is_empty() {
            return QuestionKey::Continue;
        }
        self.other_input = value.clone();
        self.other_cursor = self.other_input.len();
        self.other_drafts[q_idx] = value.clone();
        self.committed_other[q_idx] = Some(value);
        let other_idx = self.other_option_index(q_idx);
        if self.request.questions[q_idx].multi_select {
            self.multi[q_idx].insert(other_idx);
        } else {
            self.single[q_idx] = Some(other_idx);
        }
        self.update_answer(q_idx);
        self.editing_other = false;
        if !self.request.questions[q_idx].multi_select {
            self.advance_after_single_select(q_idx);
            if let Some(answers) = self.maybe_submit_single_question() {
                return QuestionKey::Submit(answers);
            }
        }
        QuestionKey::Continue
    }

    fn maybe_submit_single_question(&self) -> Option<Vec<String>> {
        if self.request.questions.len() != 1 {
            return None;
        }
        if self.has_unanswered_questions() {
            return None;
        }
        Some(self.answers_vec())
    }

    fn advance_after_single_select(&mut self, question_idx: usize) {
        let next = self.find_next_unanswered_after(question_idx);
        self.current_tab = next.unwrap_or(self.submit_tab_index());
        if self.is_submit_tab() {
            self.submit_action_idx = 0;
        }
    }

    fn find_next_unanswered_after(&self, from_idx: usize) -> Option<usize> {
        (from_idx + 1..self.request.questions.len()).find(|idx| !self.is_answered(*idx))
    }

    fn update_answer(&mut self, question_idx: usize) {
        let Some(question) = self.request.questions.get(question_idx).cloned() else {
            return;
        };
        if question.multi_select {
            let mut labels: Vec<String> = Vec::new();
            let other_idx = self.other_option_index(question_idx);
            for (i, option) in question.options.iter().enumerate() {
                if self.multi[question_idx].contains(&i) && !option.label.is_empty() {
                    labels.push(option.label.clone());
                }
            }
            if self.multi[question_idx].contains(&other_idx)
                && let Some(other) = &self.committed_other[question_idx]
                && !other.is_empty()
            {
                labels.push(other.clone());
            }
            self.answers[question_idx] = if labels.is_empty() {
                None
            } else {
                Some(labels.join(", "))
            };
            return;
        }
        let Some(selection) = self.single[question_idx] else {
            self.answers[question_idx] = None;
            return;
        };
        if self.is_other_option(question_idx, selection) {
            self.answers[question_idx] = self.committed_other[question_idx]
                .clone()
                .filter(|s| !s.is_empty());
            return;
        }
        self.answers[question_idx] = question
            .options
            .get(selection)
            .map(|o| o.label.clone())
            .filter(|s| !s.is_empty());
    }

    fn answers_vec(&self) -> Vec<String> {
        (0..self.request.questions.len())
            .map(|i| self.answers.get(i).cloned().flatten().unwrap_or_default())
            .collect()
    }
}
