//! Goal start permission prompt (old `GoalStartPermissionPromptComponent`).
//!
//! Shown when `/goal <objective>` starts a goal from Always Ask or Ask When
//! Needed mode: goals run unattended, so the user confirms (and may switch to
//! a more autonomous mode) before the first goal turn is sent.

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::theme::Palette;

pub const MANUAL_TITLE: &str = "Start a goal with approvals on?";
pub const AUTO_TITLE: &str = "Start a goal in Ask When Needed mode?";
pub const MANUAL_NOTICE: [&str; 3] = [
    "Always Ask mode asks you before Omnicode runs commands, edits files, or takes other risky actions.",
    "Always Ask mode is not suitable for unattended goal work.",
    "You can go back without losing your command.",
];
pub const AUTO_NOTICE: [&str; 3] = [
    "Ask When Needed mode approves tools and plan changes automatically.",
    "Ask When Needed mode can stop for questions.",
    "Switch to Never Ask if you want questions skipped during goal work.",
];

/// `(choice, label, description)` options. Choice values are v2 permission
/// modes (`yolo` = Never Ask, `auto` = Ask When Needed, `manual` = Always Ask)
/// or `cancel`.
pub const MANUAL_OPTIONS: [(&str, &str, &str); 4] = [
    (
        "yolo",
        "Switch to Never Ask and start",
        "Best if you want Omnicode to keep working while you are away. Tools are approved automatically, and questions are skipped.",
    ),
    (
        "auto",
        "Switch to Ask When Needed and start",
        "Tools and plan changes are approved automatically. Omnicode may still ask you questions.",
    ),
    (
        "manual",
        "Start in Always Ask",
        "Keep approvals on. Omnicode will ask before risky actions, so the goal may stop and wait for you.",
    ),
    (
        "cancel",
        "Do not start",
        "Return to the input box with your goal command.",
    ),
];
pub const AUTO_OPTIONS: [(&str, &str, &str); 3] = [
    (
        "yolo",
        "Switch to Never Ask and start",
        "Best if you want Omnicode to keep working while you are away. Tools are approved automatically, and questions are skipped.",
    ),
    (
        "auto",
        "Keep Ask When Needed and start",
        "Tools and plan changes stay approved automatically. Omnicode may still ask you questions.",
    ),
    (
        "cancel",
        "Do not start",
        "Return to the input box with your goal command.",
    ),
];

pub struct GoalStartPage {
    pub objective: String,
    pub replace: bool,
    pub raw_args: String,
    /// True when the current mode is Ask When Needed (`auto`); false = Always
    /// Ask (`manual`).
    pub ask_when_needed: bool,
    pub selected: usize,
}

impl GoalStartPage {
    pub fn new(objective: String, replace: bool, raw_args: String, ask_when_needed: bool) -> Self {
        Self {
            objective,
            replace,
            raw_args,
            ask_when_needed,
            selected: 0,
        }
    }

    fn options(&self) -> &'static [(&'static str, &'static str, &'static str)] {
        if self.ask_when_needed {
            &AUTO_OPTIONS
        } else {
            &MANUAL_OPTIONS
        }
    }

    fn action(&self, choice: &str) -> PageAction {
        PageAction::GoalChoice {
            choice: choice.to_string(),
            objective: self.objective.clone(),
            replace: self.replace,
            raw_args: self.raw_args.clone(),
        }
    }

    pub fn handle_key(&mut self, ev: &KeyEvent) -> PageAction {
        let options = self.options();
        match ev.code {
            KeyCode::Escape => self.action("cancel"),
            KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
                PageAction::Continue
            }
            KeyCode::Down => {
                if self.selected + 1 < options.len() {
                    self.selected += 1;
                }
                PageAction::Continue
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                let choice = options[self.selected.min(options.len() - 1)].0;
                self.action(choice)
            }
            _ => PageAction::Continue,
        }
    }

    pub fn lines(&self, width: u16, palette: &Palette) -> Vec<Line<'static>> {
        let w = width as usize;
        let options = self.options();
        let title = if self.ask_when_needed {
            AUTO_TITLE
        } else {
            MANUAL_TITLE
        };
        let notice: &[&str] = if self.ask_when_needed {
            &AUTO_NOTICE
        } else {
            &MANUAL_NOTICE
        };
        let mut lines: Vec<Line<'static>> = vec![
            Line::from(Span::styled("─".repeat(w), palette.fg(palette.primary))),
            Line::from(Span::styled(
                format!(" {title}"),
                palette.bold(palette.primary),
            )),
            Line::from(Span::styled(
                " ↑↓ navigate · Enter select · Esc cancel",
                palette.fg(palette.text_muted),
            )),
            Line::from(""),
        ];
        for paragraph in notice {
            for row in wrap_mode_names(
                paragraph,
                w.saturating_sub(2).max(20),
                palette,
                palette.text_muted,
            ) {
                lines.push(row);
            }
            lines.push(Line::from(""));
        }
        for (idx, (_, label, desc)) in options.iter().enumerate() {
            let selected = idx == self.selected;
            let pointer = if selected { "❯" } else { " " };
            lines.push(Line::from(vec![
                Span::styled(
                    format!("  {pointer} "),
                    if selected {
                        palette.fg(palette.primary)
                    } else {
                        palette.fg(palette.text_dim)
                    },
                ),
                if selected {
                    Span::styled((*label).to_string(), palette.bold(palette.primary))
                } else {
                    Span::styled((*label).to_string(), palette.fg(palette.text))
                },
            ]));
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
    let names = ["Always Ask", "Ask When Needed", "Never Ask"];
    rows.into_iter()
        .map(|row| {
            let mut spans: Vec<Span<'static>> = Vec::new();
            let mut rest = row.as_str();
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
            let mut line = vec![Span::raw(" ")];
            line.extend(spans);
            Line::from(line)
        })
        .collect()
}
