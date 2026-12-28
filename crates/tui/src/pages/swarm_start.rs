//! Swarm start permission prompt (old `SwarmStartPermissionPromptComponent`).

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::theme::Palette;

pub const TITLE: &str = "Start a swarm task with approvals on?";
pub const NOTICE: [&str; 3] = [
    "Always Ask mode asks you before Omnicode runs commands, edits files, or takes other risky actions.",
    "Always Ask mode can block swarm work while agents are running.",
    "You can go back without losing your command.",
];
pub const OPTIONS: [(&str, &str, &str); 3] = [
    (
        "never_ask",
        "Switch to Never Ask and start",
        "Best for swarm tasks. Tools are approved automatically, and questions are skipped.",
    ),
    (
        "ask_when_needed",
        "Switch to Ask When Needed and start",
        "Tools and plan changes are approved automatically. Omnicode may still ask you questions.",
    ),
    (
        "always_ask",
        "Start in Always Ask",
        "Keep approvals on. Omnicode may stop and wait for you during the swarm task.",
    ),
];

pub struct SwarmStartPage {
    pub task: Option<String>,
    pub start_was_on: bool,
    pub selected: usize,
}

impl SwarmStartPage {
    pub fn new(task: Option<String>, start_was_on: bool) -> Self {
        Self {
            task,
            start_was_on,
            selected: 0,
        }
    }

    pub fn handle_key(&mut self, ev: &KeyEvent) -> PageAction {
        match ev.code {
            KeyCode::Escape => PageAction::SwarmChoice {
                choice: "cancel".into(),
                task: self.task.clone(),
                start_was_on: self.start_was_on,
            },
            KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
                PageAction::Continue
            }
            KeyCode::Down => {
                if self.selected + 1 < OPTIONS.len() {
                    self.selected += 1;
                }
                PageAction::Continue
            }
            KeyCode::Enter | KeyCode::Char(' ') => PageAction::SwarmChoice {
                choice: OPTIONS[self.selected.min(OPTIONS.len() - 1)].0.into(),
                task: self.task.clone(),
                start_was_on: self.start_was_on,
            },
            _ => PageAction::Continue,
        }
    }

    pub fn lines(&self, width: u16, palette: &Palette) -> Vec<Line<'static>> {
        let w = width as usize;
        let mut lines: Vec<Line<'static>> = vec![
            Line::from(Span::styled("─".repeat(w), palette.fg(palette.primary))),
            Line::from(Span::styled(
                format!(" {TITLE}"),
                palette.bold(palette.primary),
            )),
            Line::from(Span::styled(
                " ↑↓ navigate · Enter select · Esc cancel",
                palette.fg(palette.text_muted),
            )),
            Line::from(""),
        ];
        for paragraph in NOTICE {
            for row in wrap_mode_names(
                paragraph,
                w.saturating_sub(2).max(20),
                palette,
                palette.text_muted,
            ) {
                let mut spans = vec![Span::raw(" ")];
                spans.extend(row.spans);
                lines.push(Line::from(spans));
            }
            lines.push(Line::from(""));
        }
        for (idx, (_, label, desc)) in OPTIONS.iter().enumerate() {
            let selected = idx == self.selected;
            let pointer = if selected { "❯" } else { " " };
            let mut label_spans = vec![Span::styled(
                format!("  {pointer} "),
                if selected {
                    palette.fg(palette.primary)
                } else {
                    palette.fg(palette.text_dim)
                },
            )];
            if selected {
                label_spans.push(Span::styled(
                    (*label).to_string(),
                    palette.bold(palette.primary),
                ));
            } else {
                // Unselected labels still highlight mode names (old `styleLabel`).
                label_spans.extend(mode_name_spans(label, palette, palette.text));
            }
            lines.push(Line::from(label_spans));
            for row in wrap_mode_names(
                desc,
                w.saturating_sub(4).max(20),
                palette,
                palette.text_muted,
            ) {
                let mut spans = vec![Span::raw("    ")];
                spans.extend(row.spans);
                lines.push(Line::from(spans));
            }
            lines.push(Line::from(""));
        }
        lines.push(Line::from(Span::styled(
            "─".repeat(w),
            palette.fg(palette.primary),
        )));
        lines
    }
}

/// Wrap a paragraph with the mode names highlighted bold textStrong (old
/// `styleModeNames`).
fn wrap_mode_names(
    text: &str,
    width: usize,
    palette: &Palette,
    base: ratatui::style::Color,
) -> Vec<Line<'static>> {
    use crate::pages::widgets_text::wrap_text;
    let rows = wrap_text(text, width, 20);
    rows.into_iter()
        .map(|row| Line::from(mode_name_spans(&row, palette, base)))
        .collect()
}

/// Highlight the three approval mode names bold textStrong (old `styleModeNames`).
fn mode_name_spans(
    text: &str,
    palette: &Palette,
    base: ratatui::style::Color,
) -> Vec<Span<'static>> {
    let names = ["Always Ask", "Ask When Needed", "Never Ask"];
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let hit = names
            .iter()
            .filter_map(|n| rest.find(n).map(|i| (i, *n)))
            .min_by_key(|(i, _)| *i);
        match hit {
            Some((i, name)) => {
                if i > 0 {
                    spans.push(Span::styled(rest[..i].to_string(), palette.fg(base)));
                }
                spans.push(Span::styled(
                    name.to_string(),
                    palette.bold(palette.text_strong),
                ));
                rest = &rest[i + name.len()..];
            }
            None => {
                spans.push(Span::styled(rest.to_string(), palette.fg(base)));
                break;
            }
        }
    }
    spans
}
