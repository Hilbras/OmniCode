//! Question dialog state + key handling (old `QuestionDialogComponent`):
//! tabs per question plus a review/submit tab, preset options with an implicit
//! Other free-text choice, multi-select toggles, and the old keys.

use std::collections::BTreeSet;

use omnicode_sdk::approvals::QuestionRequest;

/// Outcome of one key press in the question dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionKey {
    Continue,
    /// Answers aligned with `request.questions` (`""` = unanswered). An
    /// all-empty list is treated as a dismissal by the host.
    Submit(Vec<String>),
    Dismiss,
}

#[derive(Debug, Clone)]
pub struct DisplayOption {
    pub(crate) label: String,
    pub(crate) description: String,
    pub(crate) is_other: bool,
}

pub struct QuestionPage {
    pub request: QuestionRequest,
    pub current_tab: usize,
    pub cursors: Vec<usize>,
    pub single: Vec<Option<usize>>,
    pub multi: Vec<BTreeSet<usize>>,
    pub other_drafts: Vec<String>,
    pub committed_other: Vec<Option<String>>,
    pub answers: Vec<Option<String>>,
    pub editing_other: bool,
    pub other_input: String,
    pub other_cursor: usize,
    pub submit_action_idx: usize,
}

/// A pending question request shown in the editor band, plus the channel the
/// worker blocks on until the user answers or dismisses it.
pub struct PendingQuestion {
    pub page: QuestionPage,
    pub tx: std::sync::mpsc::Sender<omnicode_sdk::approvals::QuestionAnswer>,
}

impl PendingQuestion {
    pub fn new(
        request: QuestionRequest,
        tx: std::sync::mpsc::Sender<omnicode_sdk::approvals::QuestionAnswer>,
    ) -> Self {
        Self {
            page: QuestionPage::new(request),
            tx,
        }
    }

    /// Convert a key result into the answer sent back to the tool.
    pub fn answer_for_key(
        &self,
        key: &QuestionKey,
    ) -> Option<omnicode_sdk::approvals::QuestionAnswer> {
        use std::collections::BTreeMap;
        match key {
            QuestionKey::Continue => None,
            QuestionKey::Dismiss => Some(omnicode_sdk::approvals::QuestionAnswer::Dismissed),
            QuestionKey::Submit(answers) => {
                let mut map = BTreeMap::new();
                for (question, answer) in self.page.request.questions.iter().zip(answers.iter()) {
                    if !answer.is_empty() {
                        map.insert(question.question.clone(), answer.clone());
                    }
                }
                if map.is_empty() {
                    Some(omnicode_sdk::approvals::QuestionAnswer::Dismissed)
                } else {
                    Some(omnicode_sdk::approvals::QuestionAnswer::Answered(map))
                }
            }
        }
    }
}

const UNANSWERED_WARNING: &str = "Some questions are still unanswered.";

impl QuestionPage {
    pub fn new(request: QuestionRequest) -> Self {
        let n = request.questions.len();
        Self {
            request,
            current_tab: 0,
            cursors: vec![0; n],
            single: vec![None; n],
            multi: vec![BTreeSet::new(); n],
            other_drafts: vec![String::new(); n],
            committed_other: vec![None; n],
            answers: vec![None; n],
            editing_other: false,
            other_input: String::new(),
            other_cursor: 0,
            submit_action_idx: 0,
        }
    }

    // ── Shared helpers (also used by rendering) ─────────────────────

    pub fn total_tabs(&self) -> usize {
        self.request.questions.len() + 1
    }

    pub fn submit_tab_index(&self) -> usize {
        self.request.questions.len()
    }

    pub fn is_submit_tab(&self) -> bool {
        self.current_tab == self.submit_tab_index()
    }

    pub fn is_editing_other(&self) -> bool {
        self.editing_other && !self.is_submit_tab()
    }

    pub fn current_question_index(&self) -> Option<usize> {
        if self.is_submit_tab() {
            None
        } else {
            Some(self.current_tab)
        }
    }

    pub fn current_cursor(&self) -> usize {
        self.current_question_index()
            .and_then(|q| self.cursors.get(q).copied())
            .unwrap_or(0)
    }

    pub fn display_options(&self, question_idx: usize) -> Vec<DisplayOption> {
        let Some(question) = self.request.questions.get(question_idx) else {
            return Vec::new();
        };
        let mut out: Vec<DisplayOption> = question
            .options
            .iter()
            .map(|o| DisplayOption {
                label: o.label.clone(),
                description: o.description.clone(),
                is_other: false,
            })
            .collect();
        out.push(DisplayOption {
            label: if question.other_label.is_empty() {
                "Other".to_string()
            } else {
                question.other_label.clone()
            },
            description: question.other_description.clone(),
            is_other: true,
        });
        out
    }

    pub fn other_option_index(&self, question_idx: usize) -> usize {
        self.request
            .questions
            .get(question_idx)
            .map(|q| q.options.len())
            .unwrap_or(0)
    }

    pub fn is_other_option(&self, question_idx: usize, option_idx: usize) -> bool {
        option_idx == self.other_option_index(question_idx)
    }

    pub fn other_draft_value(&self, question_idx: usize) -> String {
        self.other_drafts
            .get(question_idx)
            .cloned()
            .filter(|s| !s.is_empty())
            .or_else(|| self.committed_other.get(question_idx).cloned().flatten())
            .unwrap_or_default()
    }

    pub fn sync_other_draft(&mut self, question_idx: usize) {
        if let Some(slot) = self.other_drafts.get_mut(question_idx) {
            *slot = self.other_input.clone();
        }
    }

    pub fn is_answered(&self, question_idx: usize) -> bool {
        self.answers
            .get(question_idx)
            .and_then(|a| a.as_ref())
            .is_some_and(|a| !a.is_empty())
    }

    pub fn has_unanswered_questions(&self) -> bool {
        (0..self.request.questions.len()).any(|i| !self.is_answered(i))
    }

    pub fn question_review_warning(&self) -> Option<&'static str> {
        if self.has_unanswered_questions() {
            Some(UNANSWERED_WARNING)
        } else {
            None
        }
    }
}

pub fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    if i == 0 {
        return 0;
    }
    i -= 1;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

pub fn next_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    if i >= s.len() {
        return s.len();
    }
    i += 1;
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}
