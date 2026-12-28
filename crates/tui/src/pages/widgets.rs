//! Shared page widgets: rule header + width-aware choice picker that renders to
//! lines (testable without a terminal). Mirrors the old TUI's ChoicePicker:
//! full-width rules, `❯` pointer, `← current` marker, wrapped descriptions,
//! searchable query line, and ` Page N/M` paging.

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
pub use crate::pages::widgets_text::{dim, fuzzy_match, muted, rule, strong, wrap_text};
use crate::theme::Palette;

/// One option in a choice picker.
#[derive(Debug, Clone, PartialEq)]
pub struct ChoiceOption {
    pub value: String,
    pub label: String,
    pub description: String,
}

impl ChoiceOption {
    pub fn new(
        value: impl Into<String>,
        label: impl Into<String>,
        description: impl Into<String>,
    ) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            description: description.into(),
        }
    }
}

/// Outcome of a picker's key handling.
#[derive(Debug, Clone, PartialEq)]
pub enum PickerOutcome {
    Continue,
    Select(String),
    Cancel,
}

/// Single-column picker: rule, title, hint, options (label + description),
/// `← current`, search (optional), paging.
pub struct ChoicePicker {
    pub title: String,
    pub hint: String,
    pub options: Vec<ChoiceOption>,
    pub selected: usize,
    pub current: Option<String>,
    pub page: usize,
    pub page_size: usize,
    pub notice: Option<String>,
    /// Typed search query (only used when `searchable`).
    pub query: String,
    pub searchable: bool,
}

impl ChoicePicker {
    pub fn new(title: impl Into<String>, options: Vec<ChoiceOption>) -> Self {
        Self {
            title: title.into(),
            hint: "↑↓ navigate · Enter select · Esc cancel".to_string(),
            options,
            selected: 0,
            current: None,
            page: 0,
            page_size: 8,
            notice: None,
            query: String::new(),
            searchable: false,
        }
    }

    pub fn with_current(mut self, current: Option<String>) -> Self {
        if let Some(cur) = &current
            && let Some(idx) = self.options.iter().position(|o| o.value == *cur)
        {
            self.selected = idx;
            self.page = (idx / self.page_size.max(1)) * self.page_size.max(1);
        }
        self.current = current;
        self
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }

    pub fn with_page_size(mut self, page_size: usize) -> Self {
        self.page_size = page_size.max(1);
        self
    }

    /// Enable fuzzy-filter typing (old `searchable: true` pickers).
    pub fn searchable(mut self) -> Self {
        self.searchable = true;
        self
    }

    pub fn option_count(&self) -> usize {
        self.options.len()
    }

    pub fn selected_value(&self) -> Option<&str> {
        self.visible().get(self.selected).map(|o| o.value.as_str())
    }

    /// Indices of options matching the current fuzzy query.
    pub fn matching(&self) -> Vec<usize> {
        if self.query.trim().is_empty() {
            return (0..self.options.len()).collect();
        }
        let lower = self.query.to_lowercase();
        let tokens: Vec<&str> = lower.split_whitespace().collect();
        let mut scored: Vec<(usize, i64)> = self
            .options
            .iter()
            .enumerate()
            .filter_map(|(i, o)| {
                let hay = format!("{} {}", o.label, o.description);
                let mut score = 0i64;
                for token in &tokens {
                    let m = fuzzy_match(token, &hay)?;
                    score += m;
                }
                Some((i, score))
            })
            .collect();
        scored.sort_by_key(|(_, s)| *s);
        scored.into_iter().map(|(i, _)| i).collect()
    }

    fn visible(&self) -> Vec<&ChoiceOption> {
        self.matching()
            .into_iter()
            .filter_map(|i| self.options.get(i))
            .collect()
    }

    fn clamp_page(&mut self) {
        let ps = self.page_size.max(1);
        self.page = (self.selected / ps) * ps;
    }

    pub fn handle_key(&mut self, ev: &KeyEvent) -> PickerOutcome {
        let matched = self.matching();
        if matched.is_empty() && self.options.is_empty() {
            return if ev.code == KeyCode::Escape {
                PickerOutcome::Cancel
            } else {
                PickerOutcome::Continue
            };
        }
        match ev.code {
            KeyCode::Escape => {
                if self.searchable && !self.query.is_empty() {
                    self.query.clear();
                    self.selected = 0;
                    self.page = 0;
                    return PickerOutcome::Continue;
                }
                PickerOutcome::Cancel
            }
            KeyCode::Up => {
                if self.selected > 0 {
                    self.selected -= 1;
                }
                self.clamp_page();
                PickerOutcome::Continue
            }
            KeyCode::Down => {
                let count = matched.len();
                if count > 0 && self.selected + 1 < count {
                    self.selected += 1;
                }
                self.clamp_page();
                PickerOutcome::Continue
            }
            KeyCode::PageUp | KeyCode::Left => {
                self.selected = self.selected.saturating_sub(self.page_size);
                self.clamp_page();
                PickerOutcome::Continue
            }
            KeyCode::PageDown | KeyCode::Right => {
                let count = matched.len();
                if count > 0 {
                    self.selected = (self.selected + self.page_size).min(count - 1);
                }
                self.clamp_page();
                PickerOutcome::Continue
            }
            KeyCode::Enter => match self.selected_value() {
                Some(v) => PickerOutcome::Select(v.to_string()),
                None => PickerOutcome::Continue,
            },
            KeyCode::Char(' ') if !ev.ctrl && !ev.alt && !self.searchable => {
                match self.selected_value() {
                    Some(v) => PickerOutcome::Select(v.to_string()),
                    None => PickerOutcome::Continue,
                }
            }
            KeyCode::Backspace if self.searchable => {
                self.query.pop();
                self.selected = 0;
                self.page = 0;
                PickerOutcome::Continue
            }
            KeyCode::Char(c) if !ev.ctrl && !ev.alt && self.searchable => {
                self.query.push(c);
                self.selected = 0;
                self.page = 0;
                PickerOutcome::Continue
            }
            _ => PickerOutcome::Continue,
        }
    }

    /// Render the picker as lines (no border; caller wraps in a block/paragraph).
    pub fn lines(&self, palette: &Palette) -> Vec<Line<'static>> {
        self.lines_with_width(60, palette)
    }

    /// Width-aware rendering (full-width rules/borders like the old TUI).
    pub fn lines_with_width(&self, width: usize, palette: &Palette) -> Vec<Line<'static>> {
        let mut lines = self.header_lines(width, palette);
        let matched = self.matching();
        if matched.is_empty() {
            lines.push(muted("   No matches", palette));
            lines.push(Line::from(""));
            if matched.is_empty() && self.options.is_empty() {
                lines.push(muted("  (no options)", palette));
            }
            lines.push(rule(width, palette));
            return lines;
        }
        let page_size = self.page_size.max(1);
        let start = self.page.min(matched.len());
        let end = (start + page_size).min(matched.len());
        let desc_width = width.saturating_sub(6).max(4);
        for pos in start..end {
            let opt = &self.options[matched[pos]];
            let sel = pos == self.selected;
            let pointer = if sel { "❯" } else { " " };
            let mut spans = vec![
                Span::styled(
                    format!("  {pointer} "),
                    if sel {
                        palette
                            .fg(palette.primary)
                            .add_modifier(ratatui::style::Modifier::BOLD)
                    } else {
                        palette.fg(palette.text_dim)
                    },
                ),
                Span::styled(
                    opt.label.clone(),
                    if sel {
                        palette.bold(palette.primary)
                    } else {
                        palette.fg(palette.text)
                    },
                ),
            ];
            if self.current.as_deref() == Some(opt.value.as_str()) {
                spans.push(Span::styled("  ← current", palette.fg(palette.success)));
            }
            lines.push(Line::from(spans));
            if !opt.description.is_empty() {
                for row in wrap_text(&opt.description, desc_width, 2) {
                    lines.push(Line::from(Span::styled(
                        format!("    {row}"),
                        palette.fg(palette.text_dim),
                    )));
                }
            }
        }
        let page_count = matched.len().div_ceil(page_size).max(1);
        let cur_page = start / page_size + 1;
        if page_count > 1 {
            lines.push(muted(format!(" Page {cur_page}/{page_count}"), palette));
        }
        if let Some(notice) = &self.notice {
            lines.push(Line::from(Span::styled(
                format!("  {notice}"),
                palette.fg(palette.warning),
            )));
        }
        lines.push(rule(width, palette));
        lines
    }

    /// Title + hint (+ optional search line) without options.
    pub fn header_lines(&self, width: usize, palette: &Palette) -> Vec<Line<'static>> {
        let mut lines = vec![
            rule(width, palette),
            Line::from(Span::styled(
                format!(" {}", self.title),
                palette.bold(palette.primary),
            )),
        ];
        for hint in self.hint.lines() {
            lines.push(muted(format!(" {hint}"), palette));
        }
        lines.push(Line::from(""));
        if self.searchable && !self.query.is_empty() {
            lines.push(Line::from(vec![
                Span::styled(" Search: ", palette.fg(palette.primary)),
                Span::styled(self.query.clone(), palette.fg(palette.text)),
            ]));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_match_prefers_subsequences_and_prefixes() {
        assert!(fuzzy_match("prov", "provider").is_some());
        assert!(fuzzy_match("xyz", "provider").is_none());
        let exact = fuzzy_match("provider", "provider").unwrap();
        let partial = fuzzy_match("prov", "provider").unwrap();
        assert!(exact < partial);
    }

    #[test]
    fn wrap_text_clips_to_two_lines() {
        let lines = wrap_text(
            "Ask When Needed mode: routine edits and commands run automatically; risky actions, questions, and plans still ask.",
            40,
            2,
        );
        assert_eq!(lines.len(), 2);
        assert!(lines[1].ends_with('…'));
    }
}
