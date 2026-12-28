//! Rendering for the mid-turn `NotifyUser` Updates panel (old
//! `NotifyPanelComponent` border/tab/stub layout).

use ratatui::text::{Line, Span};

use crate::notify_panel::NotifyPanel;
use crate::theme::Palette;

const MAIN_AGENT: &str = "main";

impl NotifyPanel {
    /// Render the panel at `width` (without the outer gutter; the caller adds
    /// its one-cell indent). Returns empty lines when no updates exist.
    pub fn lines(&self, width: usize, palette: &Palette) -> Vec<Line<'static>> {
        if self.channels.is_empty() || width < 8 {
            return Vec::new();
        }
        if self.collapsed {
            return vec![Line::from(""), self.stub_line(width, palette)];
        }
        let border = palette.fg(palette.border);
        let inner_width = width.saturating_sub(4).max(1);
        let Some(ch) = self.active_channel() else {
            return Vec::new();
        };
        let entry = ch
            .entries
            .get(ch.page.min(ch.entries.len().saturating_sub(1)));
        let mut body: Vec<Line<'static>> = Vec::new();
        if let Some(entry) = entry {
            body = crate::markdown::render_markdown(&entry.text, inner_width, palette);
        }
        let title = self.title(width, palette);
        let mut out: Vec<Line<'static>> = vec![Line::from("")];
        let title_width: usize = crate::markdown::display_width(&title.content);
        let fill = width.saturating_sub(title_width + 2);
        out.push(Line::from(vec![
            Span::styled("╭", border),
            title,
            Span::styled("─".repeat(fill), border),
            Span::styled("╮", border),
        ]));
        for line in body {
            let content: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
            let clipped = clip_cells(&content, inner_width);
            let pad = inner_width.saturating_sub(crate::markdown::display_width(&clipped));
            out.push(Line::from(vec![
                Span::styled("│ ", border),
                Span::raw(clipped),
                Span::raw(" ".repeat(pad + 1)),
                Span::styled("│", border),
            ]));
        }
        out.push(Line::from(vec![
            Span::styled("╰", border),
            Span::styled("─".repeat(width.saturating_sub(2)), border),
            Span::styled("╯", border),
        ]));
        out
    }

    fn title(&self, width: usize, palette: &Palette) -> Span<'static> {
        let ch = self.active_channel();
        let page = ch
            .map(|c| {
                format!(
                    "{}/{}",
                    (c.page.min(c.entries.len().saturating_sub(1)) + 1),
                    c.entries.len().max(1)
                )
            })
            .unwrap_or_else(|| "0/0".into());
        let ended = if self.ended { " · turn ended" } else { "" };
        let hint = if self.focused {
            " · ← → agent · ↑ ↓ update · esc close"
        } else {
            " · ctrl+n page"
        };
        let tabs = self
            .channels
            .iter()
            .map(|c| tab_label(c, c.key == self.active_key))
            .collect::<Vec<_>>()
            .join(" · ");
        let full = format!(" {tabs} · Updates {page}{ended}{hint} ");
        let label = if crate::markdown::display_width(&full) <= width.saturating_sub(4) {
            full
        } else {
            let compact = format!(
                " {} · Updates {page}{ended} ",
                ch.map(|c| c.label.as_str()).unwrap_or(MAIN_AGENT)
            );
            if crate::markdown::display_width(&compact) <= width.saturating_sub(4) {
                compact
            } else {
                " Updates ".to_string()
            }
        };
        let style = if self.ended {
            palette.bold(palette.text_dim)
        } else {
            palette.bold(palette.primary)
        };
        Span::styled(label, style)
    }

    fn stub_line(&self, width: usize, palette: &Palette) -> Line<'static> {
        let total: usize = self.channels.iter().map(|c| c.entries.len()).sum();
        let noun = if total == 1 { "update" } else { "updates" };
        let tabs = self
            .channels
            .iter()
            .map(|c| tab_label(c, c.key == self.active_key))
            .collect::<Vec<_>>()
            .join(" · ");
        let head = format!(" ▸ {tabs} · {total} {noun}");
        let tail = " · ctrl+n";
        let preview = self
            .active_channel()
            .and_then(|c| {
                c.entries
                    .get(c.page.min(c.entries.len().saturating_sub(1)))
                    .map(|e| e.text.clone())
            })
            .and_then(|text| {
                text.lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .map(|l| {
                        l.trim_start_matches(['-', '*', '#', '>', ' '])
                            .replace("**", "")
                    })
            });
        let mut raw = head.clone();
        if let Some(preview) = preview {
            let used =
                crate::markdown::display_width(&head) + crate::markdown::display_width(tail) + 3;
            let budget = width.saturating_sub(used);
            if budget >= 12 {
                raw.push_str(" · ");
                raw.push_str(&clip_cells(&preview, budget));
            }
        }
        if crate::markdown::display_width(&head) + crate::markdown::display_width(tail) <= width {
            raw.push_str(tail);
        } else {
            raw = format!(" ▸ {total} {noun} · ctrl+n");
        }
        Line::from(Span::styled(raw, palette.fg(palette.text_dim)))
    }
}

fn tab_label(channel: &crate::notify_panel::NotifyChannel, active: bool) -> String {
    if active {
        channel.label.clone()
    } else if !channel.unread_ids.is_empty() {
        format!("{}●", channel.label)
    } else {
        channel.label.clone()
    }
}

fn clip_cells(text: &str, width: usize) -> String {
    if crate::markdown::display_width(text) <= width {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + w + 1 > width {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
}
