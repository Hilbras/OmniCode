//! Loop-guard confirmation dialog (old `LoopConfirmationDialog`).
//!
//! Shown when the engine reports a text loop or repeated tool call while the
//! turn keeps running. The user can keep watching (`continue`) or cancel the
//! running turn (`stop`); Esc continues without stopping.

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::theme::Palette;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopKind {
    TextLoop,
    ResultStagnation,
}

impl LoopKind {
    pub fn label(self) -> &'static str {
        match self {
            LoopKind::TextLoop => "The agent keeps emitting the same text.",
            LoopKind::ResultStagnation => "The agent keeps repeating the same tool call.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopDecision {
    Continue,
    Stop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopConfirm {
    pub kind: LoopKind,
    pub detail: String,
    pub turn: u64,
    pub selected: usize,
}

const OPTIONS: [(&str, &str); 2] = [
    (
        "Continue the turn",
        "a reminder was sent to the model already",
    ),
    ("Stop the turn", "cancel the running turn now"),
];

impl LoopConfirm {
    pub fn new(kind: LoopKind, detail: impl Into<String>, turn: u64) -> Self {
        Self {
            kind,
            detail: detail.into(),
            turn,
            selected: 0,
        }
    }

    /// Handle one key; returns `Some(decision)` when selected or Esc cancels
    /// the dialog (Esc maps to Continue, matching old behavior).
    pub fn handle_key(&mut self, ev: &KeyEvent) -> Option<LoopDecision> {
        match ev.code {
            KeyCode::Escape => Some(LoopDecision::Continue),
            KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
                None
            }
            KeyCode::Down => {
                self.selected = (self.selected + 1).min(OPTIONS.len() - 1);
                None
            }
            KeyCode::Enter => Some(if self.selected == 0 {
                LoopDecision::Continue
            } else {
                LoopDecision::Stop
            }),
            _ => match ev.printable() {
                Some('k') => {
                    self.selected = self.selected.saturating_sub(1);
                    None
                }
                Some('j') => {
                    self.selected = (self.selected + 1).min(OPTIONS.len() - 1);
                    None
                }
                _ => None,
            },
        }
    }

    pub fn lines(&self, width: usize, palette: &Palette) -> Vec<Line<'static>> {
        let width = width.max(8);
        let warning = palette.fg(palette.warning);
        let muted = palette.fg(palette.text_muted);
        let detail = self.detail.trim();
        let mut lines = vec![
            Line::from(Span::styled("─".repeat(width), warning)),
            Line::from(Span::styled(
                " Agent looks stuck ",
                palette.bold(palette.warning),
            )),
            Line::from(Span::styled(
                format!(" {} (turn {})", self.kind.label(), self.turn),
                palette.fg(palette.text),
            )),
        ];
        if !detail.is_empty() {
            for row in crate::markdown::wrap_plain(detail, width.saturating_sub(2).max(8)) {
                lines.push(Line::from(Span::styled(format!(" {row}"), muted)));
            }
        }
        lines.push(Line::from(""));
        let label_width = OPTIONS
            .iter()
            .map(|(label, _)| crate::markdown::display_width(label))
            .max()
            .unwrap_or(0);
        for (i, (label, description)) in OPTIONS.iter().enumerate() {
            let selected = i == self.selected;
            let pointer = if selected { "❯" } else { " " };
            let mut spans = vec![
                Span::styled(
                    format!("  {pointer} "),
                    if selected {
                        palette.bold(palette.primary)
                    } else {
                        palette.fg(palette.text_dim)
                    },
                ),
                Span::styled(
                    label.to_string(),
                    if selected {
                        palette.bold(palette.primary)
                    } else {
                        palette.fg(palette.text)
                    },
                ),
            ];
            let gap = label_width.saturating_sub(crate::markdown::display_width(label)) + 4;
            spans.push(Span::raw(" ".repeat(gap)));
            spans.push(Span::styled(description.to_string(), muted));
            lines.push(Line::from(spans));
        }
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            " ↑↓ navigate · Enter select · Esc continue",
            muted,
        )));
        lines.push(Line::from(Span::styled("─".repeat(width), warning)));
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::key_char;

    #[test]
    fn keys_select_stop_and_escape_continues() {
        let mut dialog = LoopConfirm::new(LoopKind::TextLoop, "details", 3);
        assert_eq!(dialog.handle_key(&KeyEvent::new(KeyCode::Down)), None);
        assert_eq!(
            dialog.handle_key(&KeyEvent::new(KeyCode::Enter)),
            Some(LoopDecision::Stop)
        );
        let mut dialog = LoopConfirm::new(LoopKind::ResultStagnation, "", 1);
        assert_eq!(
            dialog.handle_key(&KeyEvent::new(KeyCode::Escape)),
            Some(LoopDecision::Continue)
        );
        let mut dialog = LoopConfirm::new(LoopKind::TextLoop, "", 1);
        assert_eq!(dialog.handle_key(&key_char('k')), None);
        assert_eq!(
            dialog.handle_key(&KeyEvent::new(KeyCode::Enter)),
            Some(LoopDecision::Continue)
        );
        let text: String = dialog
            .lines(80, &Palette::dark())
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("Agent looks stuck"), "{text}");
        assert!(text.contains("Continue the turn"), "{text}");
    }
}
