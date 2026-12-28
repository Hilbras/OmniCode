//! Small single-page form widget (text fields + optional choice field).

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::theme::Palette;

/// One field in a form.
#[derive(Debug, Clone, PartialEq)]
pub struct FormField {
    pub label: String,
    pub value: String,
    /// For a cycle field (`choices` non-empty), `value` is the current choice.
    pub choices: Vec<String>,
    pub placeholder: String,
    /// Mask input with `*` (API keys).
    pub secret: bool,
}

impl FormField {
    pub fn text(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            choices: Vec::new(),
            placeholder: String::new(),
            secret: false,
        }
    }

    pub fn with_placeholder(mut self, p: impl Into<String>) -> Self {
        self.placeholder = p.into();
        self
    }

    pub fn secret(mut self) -> Self {
        self.secret = true;
        self
    }

    pub fn cycle(label: impl Into<String>, choices: &[&str], current: &str) -> Self {
        Self {
            label: label.into(),
            value: current.to_string(),
            choices: choices.iter().map(|s| s.to_string()).collect(),
            placeholder: String::new(),
            secret: false,
        }
    }
}

pub enum FormOutcome {
    Continue,
    Submit(Vec<(String, String)>),
    Cancel,
}

/// Vertical form: Tab/↓ next field · ↑ previous · ←→ cycle a choice field ·
/// Enter next (or submit when `submit_on_enter`) · Esc cancel.
pub struct Form {
    pub title: String,
    pub fields: Vec<FormField>,
    pub focus: usize,
    /// Enter submits from any field (the MCP form) instead of advancing.
    pub submit_on_enter: bool,
    /// First printable char replaces the focused field (old form behaviour).
    edited: Vec<bool>,
}

impl Form {
    pub fn new(title: impl Into<String>, fields: Vec<FormField>) -> Self {
        let n = fields.len();
        Self {
            title: title.into(),
            fields,
            focus: 0,
            submit_on_enter: false,
            edited: vec![false; n],
        }
    }

    /// Make Enter submit from any field (instead of moving to the next one).
    pub fn submit_on_enter(mut self) -> Self {
        self.submit_on_enter = true;
        self
    }

    pub fn handle_key(&mut self, ev: &KeyEvent) -> FormOutcome {
        let n = self.fields.len();
        if n == 0 {
            return if ev.code == KeyCode::Enter {
                FormOutcome::Submit(Vec::new())
            } else {
                FormOutcome::Continue
            };
        }
        match ev.code {
            KeyCode::Escape => return FormOutcome::Cancel,
            KeyCode::Tab | KeyCode::Down => {
                self.focus = (self.focus + 1) % n;
                return FormOutcome::Continue;
            }
            KeyCode::BackTab | KeyCode::Up => {
                self.focus = (self.focus + n - 1) % n;
                return FormOutcome::Continue;
            }
            KeyCode::Left | KeyCode::Right => {
                if !self.fields[self.focus].choices.is_empty() {
                    let f = &mut self.fields[self.focus];
                    let len = f.choices.len();
                    let idx = f.choices.iter().position(|c| *c == f.value).unwrap_or(0);
                    let next = if ev.code == KeyCode::Left {
                        (idx + len - 1) % len
                    } else {
                        (idx + 1) % len
                    };
                    f.value = f.choices[next].clone();
                    self.edited[self.focus] = true;
                }
                return FormOutcome::Continue;
            }
            KeyCode::Enter => {
                if self.submit_on_enter || self.focus + 1 >= n {
                    return FormOutcome::Submit(
                        self.fields
                            .iter()
                            .map(|f| (f.label.clone(), f.value.clone()))
                            .collect(),
                    );
                }
                self.focus += 1;
                return FormOutcome::Continue;
            }
            _ => {}
        }
        let f = &mut self.fields[self.focus];
        if !f.choices.is_empty() {
            return FormOutcome::Continue;
        }
        match ev.code {
            KeyCode::Backspace => {
                if !self.edited[self.focus] {
                    self.edited[self.focus] = true;
                    f.value.clear();
                } else {
                    f.value.pop();
                }
                FormOutcome::Continue
            }
            KeyCode::Char(c) if !ev.ctrl && !ev.alt => {
                if !self.edited[self.focus] {
                    self.edited[self.focus] = true;
                    f.value.clear();
                }
                f.value.push(c);
                FormOutcome::Continue
            }
            _ => FormOutcome::Continue,
        }
    }

    /// Lines for rendering inside a bordered block.
    pub fn lines(&self, palette: &Palette) -> Vec<Line<'static>> {
        let mut lines: Vec<Line<'static>> = Vec::new();
        lines.push(Line::from(Span::styled(
            self.title.clone(),
            palette.bold(palette.text_strong),
        )));
        lines.push(Line::from(""));
        for (i, f) in self.fields.iter().enumerate() {
            let focused = i == self.focus;
            let marker = if focused { "›" } else { " " };
            let mut spans = vec![Span::styled(
                format!("{marker} {}: ", f.label),
                palette.fg(palette.text_dim),
            )];
            if f.choices.is_empty() {
                let shown = if f.value.is_empty() {
                    Span::styled(
                        if f.placeholder.is_empty() {
                            " ".into()
                        } else {
                            f.placeholder.clone()
                        },
                        palette.fg(palette.text_muted),
                    )
                } else if f.secret {
                    Span::styled(
                        "*".repeat(f.value.chars().count()),
                        palette.fg(palette.text),
                    )
                } else {
                    Span::styled(f.value.clone(), palette.fg(palette.text))
                };
                spans.push(shown);
                if focused {
                    spans.push(Span::styled("▏", palette.fg(palette.primary)));
                }
            } else {
                for (ci, choice) in f.choices.iter().enumerate() {
                    if ci > 0 {
                        spans.push(Span::styled(" / ", palette.fg(palette.text_dim)));
                    }
                    if *choice == f.value {
                        spans.push(Span::styled(
                            format!("[ {choice} ]"),
                            palette.bold(palette.primary),
                        ));
                    } else {
                        spans.push(Span::styled(
                            choice.to_string(),
                            palette.fg(palette.text_dim),
                        ));
                    }
                }
            }
            lines.push(Line::from(spans));
        }
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Tab or ↑↓ to move · ←→ to change · Enter to save · Esc to cancel",
            palette.fg(palette.text_dim),
        )));
        lines
    }
}
