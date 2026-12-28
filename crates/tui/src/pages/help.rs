//! `/help` — keyboard shortcuts + slash commands (old `HelpPanelComponent`).

use std::cell::Cell;

use ratatui::text::{Line, Span};

use crate::commands::COMMANDS;
use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::theme::Palette;

const SHORTCUTS: &[(&str, &str)] = &[
    ("Shift-Tab", "Toggle plan mode"),
    ("Ctrl-G", "Edit in external editor ($VISUAL / $EDITOR)"),
    (
        "Ctrl-O",
        "Toggle tool output / compaction summary expansion",
    ),
    ("Ctrl-T", "Expand / collapse the todo list (when truncated)"),
    ("Ctrl-S", "Steer — inject a follow-up during streaming"),
    ("Shift-Enter / Ctrl-J", "Insert newline"),
    ("Ctrl-C", "Interrupt stream / clear input"),
    ("Ctrl-D", "Exit (on empty input)"),
    ("Esc", "Close dialogs / interrupt streaming"),
    ("↑ / ↓", "Browse input history"),
    ("Enter", "Submit"),
];

#[derive(Default)]
pub struct HelpPage {
    scroll: Cell<usize>,
}

impl HelpPage {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn handle_key(&mut self, ev: &KeyEvent) -> PageAction {
        match ev.code {
            KeyCode::Escape | KeyCode::Enter => PageAction::Close,
            KeyCode::Up => {
                self.scroll.set(self.scroll.get().saturating_sub(1));
                PageAction::Continue
            }
            KeyCode::Down => {
                self.scroll.set(self.scroll.get().saturating_add(1));
                PageAction::Continue
            }
            KeyCode::PageUp => {
                self.scroll.set(self.scroll.get().saturating_sub(10));
                PageAction::Continue
            }
            KeyCode::PageDown => {
                self.scroll.set(self.scroll.get().saturating_add(10));
                PageAction::Continue
            }
            _ => match ev.printable() {
                Some('q') | Some('Q') => PageAction::Close,
                _ => PageAction::Continue,
            },
        }
    }

    pub fn lines(&self, width: usize, max_visible: usize, palette: &Palette) -> Vec<Line<'static>> {
        let max_visible = max_visible.max(5);
        let width = width.max(40);
        let rule = Line::from(Span::styled("─".repeat(width), palette.fg(palette.primary)));
        let mut content: Vec<Line<'static>> = Vec::new();
        content.push(Line::from(Span::styled(
            "  Sure, Omnicode is ready to help! Just send a message to get started.",
            palette.fg(palette.text_dim),
        )));
        content.push(Line::from(""));
        content.push(Line::from(Span::styled(
            "  Keyboard shortcuts",
            palette.bold(palette.text),
        )));
        let kbd_width = SHORTCUTS
            .iter()
            .map(|(keys, _)| keys.chars().count())
            .max()
            .unwrap_or(8)
            .max(8);
        for (keys, description) in SHORTCUTS {
            content.push(Line::from(vec![
                Span::raw("    "),
                Span::styled(format!("{keys:<kbd_width$}"), palette.fg(palette.warning)),
                Span::raw("  "),
                Span::styled(description.to_string(), palette.fg(palette.text_dim)),
            ]));
        }
        content.push(Line::from(""));
        content.push(Line::from(Span::styled(
            "  Slash commands",
            palette.bold(palette.text),
        )));
        let mut commands: Vec<_> = COMMANDS.iter().collect();
        commands.sort_by_key(|c| c.name);
        let labels: Vec<String> = commands
            .iter()
            .map(|c| {
                let alias = if c.aliases.is_empty() {
                    String::new()
                } else {
                    format!(
                        " ({})",
                        c.aliases
                            .iter()
                            .map(|a| format!("/{a}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                format!("/{}{}", c.name, alias)
            })
            .collect();
        let cmd_width = labels
            .iter()
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(12)
            .max(12);
        for (cmd, label) in commands.iter().zip(labels.iter()) {
            content.push(Line::from(vec![
                Span::raw("    "),
                Span::styled(format!("{label:<cmd_width$}"), palette.fg(palette.primary)),
                Span::raw("  "),
                Span::styled(cmd.description.to_string(), palette.fg(palette.text_dim)),
            ]));
        }
        let mut lines = vec![
            rule.clone(),
            Line::from(vec![
                Span::styled(" help ", palette.bold(palette.primary)),
                Span::styled(
                    "· Esc / Enter / q to cancel · ↑↓ scroll".to_string(),
                    palette.fg(palette.text_muted),
                ),
            ]),
            Line::from(""),
        ];
        let content_len = content.len();
        if content_len > max_visible {
            let max_scroll = content_len - max_visible;
            let start = self.scroll.get().min(max_scroll);
            self.scroll.set(start);
            let slice = content.into_iter().skip(start).take(max_visible);
            lines.extend(slice);
            lines.push(Line::from(Span::styled(
                format!(
                    " showing {}-{} of {content_len}",
                    start + 1,
                    start + max_visible
                ),
                palette.fg(palette.text_muted),
            )));
        } else {
            lines.extend(content);
        }
        lines.push(rule);
        lines
    }
}
