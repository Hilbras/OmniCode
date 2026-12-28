//! First-run folder trust gate — the first screen OmniCode shows.

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::theme::Palette;

const OPTIONS: &[(&str, &str)] = &[("trust", "Trust and continue"), ("exit", "Exit")];

/// `Trust this folder?` takeover page.
pub struct TrustPage {
    pub work_dir: String,
    pub selected: usize,
    /// What the folder would activate after trust (project skill roots, etc.).
    pub disclosure: Vec<String>,
}

impl TrustPage {
    pub fn new(work_dir: impl Into<String>) -> Self {
        Self {
            work_dir: work_dir.into(),
            selected: 0,
            disclosure: Vec::new(),
        }
    }

    pub fn with_disclosure(mut self, disclosure: Vec<String>) -> Self {
        self.disclosure = disclosure;
        self
    }

    pub fn handle_key(&mut self, ev: &KeyEvent) -> PageAction {
        match ev.code {
            KeyCode::Escape => PageAction::Exit,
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
            KeyCode::Enter | KeyCode::Char(' ') => {
                if OPTIONS[self.selected.min(OPTIONS.len() - 1)].0 == "trust" {
                    PageAction::Trusted
                } else {
                    PageAction::Exit
                }
            }
            _ => PageAction::Continue,
        }
    }

    pub fn lines(&self, width: u16, palette: &Palette) -> Vec<Line<'static>> {
        let w = width as usize;
        let mut lines: Vec<Line<'static>> = vec![
            Line::from(Span::styled("─".repeat(w), palette.fg(palette.primary))),
            Line::from(Span::styled(
                " Trust this folder?",
                palette.bold(palette.primary),
            )),
            Line::from(Span::styled(
                " ↑↓ navigate · Enter select · Esc exit",
                palette.fg(palette.text_dim),
            )),
            Line::from(""),
            Line::from(Span::styled(
                format!("  {}", self.work_dir),
                palette.fg(palette.text_strong),
            )),
            Line::from(""),
            if self.disclosure.is_empty() {
                Line::from(Span::styled(
                    "  No project integrations or instructions to activate.",
                    palette.fg(palette.text_dim),
                ))
            } else {
                Line::from(Span::styled(
                    "  This folder activates:",
                    palette.fg(palette.text_dim),
                ))
            },
        ];
        for item in &self.disclosure {
            lines.push(Line::from(Span::styled(
                format!("    • {item}"),
                palette.fg(palette.text_dim),
            )));
        }
        lines.extend([
            Line::from(""),
            Line::from(Span::styled(
                "  Trust is remembered for this folder, including future project config changes.",
                palette.fg(palette.text_muted),
            )),
            Line::from(Span::styled(
                "  Tool approvals follow your permission settings.",
                palette.fg(palette.text_muted),
            )),
            Line::from(""),
        ]);
        for (i, (_, label)) in OPTIONS.iter().enumerate() {
            let sel = i == self.selected;
            let pointer = if sel { "❯" } else { " " };
            lines.push(Line::from(vec![
                Span::styled(format!("   {pointer} "), palette.bold(palette.primary)),
                Span::styled(
                    (*label).to_string(),
                    if sel {
                        palette.bold(palette.primary)
                    } else {
                        palette.fg(palette.text)
                    },
                ),
            ]));
            if !sel {
                lines.push(Line::from(""));
            }
        }
        lines.push(Line::from(Span::styled(
            "─".repeat(w),
            palette.fg(palette.primary),
        )));
        lines
    }
}
