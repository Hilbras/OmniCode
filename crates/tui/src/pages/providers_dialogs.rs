//! Boxed dialog forms for provider flows: masked API key input, custom endpoint
//! (Base URL / API key / Authentication), and registry import (URL / Bearer token).
//! Geometry mirrors the old TUI's rounded dialogs.

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::theme::Palette;

/// One dialog field.
#[derive(Debug, Clone, PartialEq)]
pub enum DialogFieldKind {
    Text,
    Secret,
    /// Cycle choices; `value` holds the selected choice.
    Cycle(Vec<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct DialogField {
    pub label: String,
    pub value: String,
    pub placeholder: String,
    pub kind: DialogFieldKind,
    pub edited: bool,
}

impl DialogField {
    pub fn text(label: &str, placeholder: &str) -> Self {
        Self {
            label: label.to_string(),
            value: String::new(),
            placeholder: placeholder.to_string(),
            kind: DialogFieldKind::Text,
            edited: false,
        }
    }

    pub fn secret(label: &str, placeholder: &str) -> Self {
        Self {
            label: label.to_string(),
            value: String::new(),
            placeholder: placeholder.to_string(),
            kind: DialogFieldKind::Secret,
            edited: false,
        }
    }

    pub fn cycle(label: &str, choices: &[&str], current: &str) -> Self {
        Self {
            label: label.to_string(),
            value: current.to_string(),
            placeholder: String::new(),
            kind: DialogFieldKind::Cycle(choices.iter().map(|s| s.to_string()).collect()),
            edited: false,
        }
    }

    /// Raw value for text/secret/cycle.
    pub fn value(&self) -> &str {
        &self.value
    }

    fn secret_mask(&self) -> String {
        "•".repeat(self.value.chars().count())
    }
}

pub enum DialogOutcome {
    Continue,
    Submit,
    Cancel,
}

/// Multi-field boxed dialog (Tab/↑↓ switch, ←→ cycle, Enter next/submit, Esc cancel).
pub struct DialogForm {
    pub title: String,
    pub subtitles: Vec<String>,
    /// Error/hint line that overrides subtitles when set.
    pub hint: Option<String>,
    pub fields: Vec<DialogField>,
    pub focus: usize,
    /// Footer while not on the last field.
    pub footer_more: String,
    pub footer_last: String,
    /// Optional live validator for the first field (base URL).
    pub validate_url: bool,
}

impl DialogForm {
    pub fn new(title: &str, subtitles: &[&str], fields: Vec<DialogField>) -> Self {
        Self {
            title: title.to_string(),
            subtitles: subtitles.iter().map(|s| s.to_string()).collect(),
            hint: None,
            fields,
            focus: 0,
            footer_more: "Tab / ↑↓ to switch  ·  Enter for next field  ·  Esc to cancel".into(),
            footer_last: "Tab / ↑↓ to switch  ·  Enter to submit  ·  Esc to cancel".into(),
            validate_url: false,
        }
    }

    pub fn validating_url(mut self) -> Self {
        self.validate_url = true;
        self
    }

    /// Current live hint text (validation error when not empty).
    pub fn active_hint(&self) -> Option<String> {
        if let Some(hint) = &self.hint {
            return Some(hint.clone());
        }
        if self.validate_url {
            let url = self.fields.first().map(|f| f.value.as_str()).unwrap_or("");
            if !url.trim().is_empty()
                && let Err(reason) = omnicode_providers::parse_base_url(url).ok()
            {
                return Some(format!("Base URL {reason}"));
            }
        }
        None
    }

    fn on_last(&self) -> bool {
        self.focus + 1 >= self.fields.len()
    }

    pub fn field(&self, label: &str) -> Option<&DialogField> {
        self.fields.iter().find(|f| f.label == label)
    }

    pub fn value(&self, label: &str) -> String {
        self.field(label)
            .map(|f| f.value.trim().to_string())
            .unwrap_or_default()
    }

    pub fn handle_key(&mut self, ev: &KeyEvent) -> DialogOutcome {
        let n = self.fields.len();
        if n == 0 {
            return match ev.code {
                KeyCode::Enter => DialogOutcome::Submit,
                KeyCode::Escape => DialogOutcome::Cancel,
                _ => DialogOutcome::Continue,
            };
        }
        self.hint = None;
        match ev.code {
            KeyCode::Escape => return DialogOutcome::Cancel,
            KeyCode::Tab => {
                self.focus = (self.focus + 1) % n;
                return DialogOutcome::Continue;
            }
            KeyCode::BackTab => {
                self.focus = (self.focus + n - 1) % n;
                return DialogOutcome::Continue;
            }
            KeyCode::Down => {
                self.focus = (self.focus + 1).min(n - 1);
                return DialogOutcome::Continue;
            }
            KeyCode::Up => {
                self.focus = self.focus.saturating_sub(1);
                return DialogOutcome::Continue;
            }
            KeyCode::Enter => {
                if self.on_last() {
                    return DialogOutcome::Submit;
                }
                self.focus += 1;
                return DialogOutcome::Continue;
            }
            _ => {}
        }
        let field = &mut self.fields[self.focus];
        match &field.kind {
            DialogFieldKind::Cycle(choices) => match ev.code {
                KeyCode::Left | KeyCode::Right => {
                    let len = choices.len();
                    if len > 0 {
                        let idx = choices.iter().position(|c| *c == field.value).unwrap_or(0);
                        let next = if ev.code == KeyCode::Left {
                            (idx + len - 1) % len
                        } else {
                            (idx + 1) % len
                        };
                        field.value = choices[next].clone();
                        field.edited = true;
                    }
                    DialogOutcome::Continue
                }
                _ => DialogOutcome::Continue,
            },
            DialogFieldKind::Text | DialogFieldKind::Secret => {
                match ev.code {
                    KeyCode::Backspace => {
                        if field.edited {
                            field.value.pop();
                        } else {
                            field.value.clear();
                            field.edited = true;
                        }
                    }
                    KeyCode::Char(c) if !ev.ctrl && !ev.alt => {
                        if !field.edited {
                            field.value.clear();
                            field.edited = true;
                        }
                        field.value.push(c);
                    }
                    _ => {}
                }
                DialogOutcome::Continue
            }
        }
    }

    /// Render the rounded dialog box at the given width.
    pub fn lines(&self, width: usize, palette: &Palette) -> Vec<Line<'static>> {
        let w = width.max(20);
        let inner = w.saturating_sub(4);
        let mut out: Vec<Line<'static>> = Vec::new();
        out.push(border_line('╭', '╮', w, palette));
        out.push(box_row("", w, palette));
        for row in wrap_plain(&clip_text(&self.title, inner), inner) {
            out.push(box_row(&format!("  {row}"), w, palette));
        }
        out.push(box_row("", w, palette));
        let hint = self.active_hint();
        let subs: Vec<String> = match &hint {
            Some(h) => vec![h.clone()],
            None => self.subtitles.clone(),
        };
        for sub in &subs {
            for row in wrap_plain(&clip_text(sub, inner), inner) {
                out.push(box_row(&format!("  {row}"), w, palette));
            }
        }
        if !subs.is_empty() {
            out.push(box_row("", w, palette));
        }
        for (i, field) in self.fields.iter().enumerate() {
            let active = i == self.focus;
            let label = format!("  {}", field.label);
            out.push(box_row_styled(
                &label,
                w,
                if active {
                    palette.bold(palette.accent)
                } else {
                    palette.fg(palette.text_dim)
                },
                palette,
            ));
            match &field.kind {
                DialogFieldKind::Cycle(choices) => {
                    let line = field.value.to_string();
                    let prefix = if active { "> " } else { "  " };
                    let text = format!("{prefix}{line}");
                    out.push(box_row_styled(
                        &format!("  {text}"),
                        w,
                        if active {
                            palette.bold(palette.accent)
                        } else {
                            palette.fg(palette.text_dim)
                        },
                        palette,
                    ));
                    let _ = choices;
                }
                DialogFieldKind::Text | DialogFieldKind::Secret => {
                    let prefix = if active { "> " } else { "  " };
                    let shown = if field.value.is_empty() {
                        field.placeholder.clone()
                    } else if matches!(field.kind, DialogFieldKind::Secret) {
                        field.secret_mask()
                    } else {
                        field.value.clone()
                    };
                    let cursor = if active { "▏" } else { "" };
                    let line = format!("{prefix}{shown}{cursor}");
                    let style = if field.value.is_empty() {
                        palette.fg(palette.text_muted)
                    } else if active {
                        palette.fg(palette.text_strong)
                    } else {
                        palette.fg(palette.text)
                    };
                    out.push(box_row_styled(&format!("  {line}"), w, style, palette));
                }
            }
            if i + 1 < self.fields.len() {
                out.push(box_row("", w, palette));
            }
        }
        out.push(box_row("", w, palette));
        let footer = if self.on_last() {
            &self.footer_last
        } else {
            &self.footer_more
        };
        out.push(box_row_styled(
            &format!("  {footer}"),
            w,
            palette.fg(palette.text_dim),
            palette,
        ));
        out.push(box_row("", w, palette));
        out.push(border_line('╰', '╯', w, palette));
        out
    }
}

fn border_line(left: char, right: char, width: usize, palette: &Palette) -> Line<'static> {
    let fill = width.saturating_sub(2);
    Line::from(Span::styled(
        format!("{left}{}{right}", "─".repeat(fill)),
        palette.fg(palette.primary),
    ))
}

fn box_row(content: &str, width: usize, palette: &Palette) -> Line<'static> {
    box_row_styled(content, width, palette.fg(palette.text), palette)
}

fn box_row_styled(
    content: &str,
    width: usize,
    style: ratatui::style::Style,
    palette: &Palette,
) -> Line<'static> {
    let visible = content.chars().count();
    let fill = width.saturating_sub(3 + visible);
    Line::from(vec![
        Span::styled("│", palette.fg(palette.primary)),
        Span::styled(format!("{content}{} ", " ".repeat(fill)), style),
        Span::styled("│", palette.fg(palette.primary)),
    ])
}

fn clip_text(text: &str, max: usize) -> String {
    if max == 0 || text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{cut}…")
}

fn wrap_plain(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let cand = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if cand.chars().count() <= width || line.is_empty() {
            line = cand;
        } else {
            out.push(std::mem::take(&mut line));
            line = word.to_string();
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}
