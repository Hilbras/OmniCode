//! `/editor` — external editor command overview and launch (old Editor page).

use ratatui::text::{Line, Span};

use crate::editor_launch::{edit_text, resolve_editor};
use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::state::AppState;
use crate::theme::Palette;
use crate::tui_prefs;

pub struct EditorPage {
    pub editor: Option<String>,
    pub draft: String,
    pub notice: Option<String>,
    pub error: Option<String>,
}

impl EditorPage {
    pub fn new(state: &AppState, draft: &str) -> Self {
        let prefs = tui_prefs::load(&state.home).unwrap_or_default();
        Self {
            editor: resolve_editor(&prefs, None),
            draft: draft.to_string(),
            notice: None,
            error: None,
        }
    }

    pub fn handle_key(&mut self, ev: &KeyEvent, _state: &mut AppState) -> PageAction {
        match ev.code {
            KeyCode::Escape => PageAction::Close,
            KeyCode::Enter => self.launch(),
            _ => match ev.printable() {
                Some('q') | Some('Q') => PageAction::Close,
                Some('e') => self.launch(),
                _ => PageAction::Continue,
            },
        }
    }

    fn launch(&mut self) -> PageAction {
        let Some(editor) = self.editor.clone() else {
            return PageAction::Error(
                "No editor configured. Set editor in tui.toml, $VISUAL or $EDITOR, or use /editor <command>."
                    .into(),
            );
        };
        match edit_text(&editor, &self.draft) {
            Ok(text) => PageAction::EditorText(text),
            Err(err) => PageAction::Error(format!("Editor failed: {err}")),
        }
    }

    pub fn lines(&self, width: u16, palette: &Palette) -> Vec<Line<'static>> {
        let w = (width as usize).clamp(50, 100);
        let mut lines = vec![
            Line::from(Span::styled("─".repeat(w), palette.fg(palette.primary))),
            Line::from(vec![
                Span::styled(" External Editor", palette.bold(palette.primary)),
                Span::styled("  Enter edit · Esc cancel", palette.fg(palette.text_dim)),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled("  Editor: ", palette.fg(palette.text_dim)),
                Span::styled(
                    self.editor.clone().unwrap_or_else(|| "not set".into()),
                    palette.fg(palette.text),
                ),
            ]),
            Line::from(Span::styled(
                "  Resolution: /editor <command> > tui.toml editor > $VISUAL > $EDITOR",
                palette.fg(palette.text_muted),
            )),
            Line::from(""),
        ];
        if let Some(notice) = &self.notice {
            lines.push(Line::from(Span::styled(
                format!("  {notice}"),
                palette.fg(palette.success),
            )));
        }
        if let Some(error) = &self.error {
            lines.push(Line::from(Span::styled(
                format!("  {error}"),
                palette.fg(palette.error),
            )));
        }
        lines.push(Line::from(Span::styled(
            format!("  Draft ({} chars):", self.draft.chars().count()),
            palette.fg(palette.text_dim),
        )));
        if self.draft.trim().is_empty() {
            lines.push(Line::from(Span::styled(
                "    (empty)",
                palette.fg(palette.text_muted),
            )));
        } else {
            for row in self.draft.lines().take(8) {
                lines.push(Line::from(Span::styled(
                    format!(
                        "    {}",
                        crate::markdown::wrap_plain(row, w.saturating_sub(6).max(8)).join(" ")
                    ),
                    palette.fg(palette.text),
                )));
            }
        }
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "─".repeat(w),
            palette.fg(palette.primary),
        )));
        lines
    }
}
