//! Chrome: welcome box (ASCII wordmark), editor box, two-line footer + tips.

use ratatui::text::{Line, Span};

pub use crate::chrome_welcome::welcome_lines;
use crate::theme::Palette;

pub fn dim_line(text: impl Into<String>, palette: &Palette) -> Line<'static> {
    Line::from(Span::styled(text.into(), palette.fg(palette.text_dim)))
}

/// Visual mode flags for the editor box (old `updateEditorBorderHighlight`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EditorMode {
    /// Shell (`!`) input mode: violet border + `! shell mode` top label.
    pub bash: bool,
    /// Plan mode: primary border even on an empty draft.
    pub plan: bool,
}

/// Editor box: `╭──╮` / `│ > text │` / `╰──╯`.
pub fn editor_lines(
    draft: &str,
    cursor: usize,
    width: usize,
    palette: &Palette,
) -> Vec<Line<'static>> {
    editor_lines_with_completion(draft, cursor, width, palette, &[], 0)
}

/// Editor box plus the live slash completion popup. The popup is inside the
/// same bordered editor, exactly like the old TUI's inline autocomplete list.
pub fn editor_lines_with_completion(
    draft: &str,
    cursor: usize,
    width: usize,
    palette: &Palette,
    matches: &[crate::commands::Completion],
    selected: usize,
) -> Vec<Line<'static>> {
    editor_lines_with_mode(
        draft,
        cursor,
        width,
        palette,
        matches,
        selected,
        EditorMode::default(),
    )
}

/// Editor box with the old mode styling: shell mode gets the `shellMode`
/// border + `! shell mode` top label; plan mode and slash drafts get the
/// primary border.
pub fn editor_lines_with_mode(
    draft: &str,
    cursor: usize,
    width: usize,
    palette: &Palette,
    matches: &[crate::commands::Completion],
    selected: usize,
    mode: EditorMode,
) -> Vec<Line<'static>> {
    let inner = width.saturating_sub(2).max(4);
    let content_width = inner.saturating_sub(4).max(1);
    let cursor = cursor.min(draft.chars().count());
    let chars: Vec<char> = draft.chars().collect();
    // Split the draft into wrapped rows and locate the cursor row/column.
    let mut rows: Vec<Vec<char>> = Vec::new();
    if chars.is_empty() {
        rows.push(Vec::new());
    } else {
        let mut current = Vec::new();
        for (i, ch) in chars.iter().enumerate() {
            if current.len() >= content_width {
                rows.push(std::mem::take(&mut current));
            }
            current.push(*ch);
            let _ = i;
        }
        rows.push(current);
    }
    // Find cursor row/col.
    let mut cursor_row = 0usize;
    let mut cursor_col = 0usize;
    let mut acc = 0usize;
    for (r, row) in rows.iter().enumerate() {
        if cursor <= acc + row.len() {
            cursor_row = r;
            cursor_col = cursor - acc;
            break;
        }
        acc += row.len();
        cursor_row = r;
    }

    let trimmed = draft.trim_start();
    let is_bash = mode.bash;
    let highlighted = mode.plan || is_bash || trimmed.starts_with('/');
    let border_color = if is_bash {
        palette.shell_mode
    } else if highlighted {
        palette.primary
    } else {
        palette.border
    };
    let mut lines: Vec<Line<'static>> = Vec::new();
    // Old `wrapWithSideBorders` label: ` ! shell mode ` overlaid on the left of
    // the top border, replacing the leading dashes and keeping the width.
    let label = if is_bash { " ! shell mode " } else { "" };
    let label_w = label.chars().count();
    let top = if !label.is_empty() && label_w <= inner {
        Line::from(vec![
            Span::styled("╭".to_string(), palette.fg(border_color)),
            Span::styled(label.to_string(), palette.bold(palette.shell_mode)),
            Span::styled(
                format!("{}╮", "─".repeat(inner - label_w)),
                palette.fg(border_color),
            ),
        ])
    } else {
        Line::from(Span::styled(
            format!("╭{}╮", "─".repeat(inner)),
            palette.fg(border_color),
        ))
    };
    lines.push(top);
    for (r, row) in rows.iter().enumerate() {
        let text: String = row.iter().collect();
        let visible = text.chars().count();
        let fill = inner.saturating_sub(3 + visible + 1);
        let prompt_char = if is_bash { "!" } else { ">" };
        let prefix = if r == 0 {
            vec![
                Span::styled("│", palette.fg(border_color)),
                Span::styled(
                    format!(" {prompt_char} "),
                    if is_bash {
                        palette.fg(palette.shell_mode)
                    } else {
                        palette.fg(palette.text_dim)
                    },
                ),
            ]
        } else {
            vec![
                Span::styled("│", palette.fg(border_color)),
                Span::styled("   ", palette.fg(palette.text_dim)),
            ]
        };
        let mut spans = prefix;
        spans.push(Span::styled(text.clone(), palette.fg(palette.text)));
        if r == cursor_row {
            // Cursor block drawn by the terminal via set_cursor_position; keep text plain.
            let _ = cursor_col;
        }
        let _ = visible;
        spans.push(Span::styled(
            format!("{} │", " ".repeat(fill)),
            palette.fg(border_color),
        ));
        lines.push(Line::from(spans));
    }
    if !matches.is_empty() {
        // Old WrappingSelectList geometry: primary column = widest label at
        // least 12, at most 32 columns; description column starts after it;
        // descriptions wrap to at most two lines; selected row is `→` + primary
        // colored text; a `(selected/total)` counter appears when scrolling.
        let widest = matches
            .iter()
            .map(|m| m.label().chars().count() + 2)
            .max()
            .unwrap_or(12);
        let primary_width = widest.clamp(12, 32);
        let max_visible = 8usize;
        let half = max_visible / 2;
        let start = if matches.len() <= max_visible {
            0
        } else {
            selected
                .saturating_sub(half)
                .min(matches.len() - max_visible)
        };
        let end = (start + max_visible).min(matches.len());
        let line_capacity = content_width;
        for (offset, item) in matches[start..end].iter().enumerate() {
            let idx = start + offset;
            let active = idx == selected;
            let label = item.label();
            let desc = item.description();
            let truncated: String = label
                .chars()
                .take(primary_width.saturating_sub(2))
                .collect();
            let spacing =
                " ".repeat((primary_width.saturating_sub(truncated.chars().count())).max(1));
            // inner editor prefix: "│   " (4 cells) + pointer "→ " (2 cells)
            let prefix_cells = 4 + 2;
            let desc_start = prefix_cells + truncated.chars().count() + spacing.chars().count();
            let remainder = line_capacity.saturating_sub(desc_start + 2);
            let desc_lines = if !desc.is_empty() && remainder > 10 {
                crate::pages::widgets::wrap_text(&desc, remainder, 2)
            } else if !desc.is_empty() {
                crate::pages::widgets::wrap_text(&desc, line_capacity.saturating_sub(8).max(1), 2)
            } else {
                Vec::new()
            };
            let pointer = if active { "→ " } else { "  " };
            let first_desc = desc_lines.first().cloned().unwrap_or_default();
            let first_plain = format!("{pointer}{truncated}{spacing}{first_desc}");
            let first_visible = first_plain.chars().count().min(content_width);
            let fill = content_width.saturating_sub(first_visible);
            let mut spans = vec![
                Span::styled("│   ", palette.fg(border_color)),
                Span::styled(
                    pointer,
                    if active {
                        palette.fg(palette.primary)
                    } else {
                        palette.fg(palette.text_dim)
                    },
                ),
                Span::styled(
                    truncated.clone(),
                    if active {
                        palette.fg(palette.primary)
                    } else {
                        palette.fg(palette.text)
                    },
                ),
            ];
            if !desc_lines.is_empty() {
                spans.push(Span::raw(" ".repeat(spacing.chars().count())));
                spans.push(Span::styled(
                    first_desc,
                    if active {
                        palette.fg(palette.primary)
                    } else {
                        palette.fg(palette.text_muted)
                    },
                ));
            }
            spans.push(Span::styled(
                format!("{} │", " ".repeat(fill)),
                palette.fg(border_color),
            ));
            lines.push(Line::from(spans));
            for extra in desc_lines.iter().skip(1) {
                // "│" is drawn separately, so indent = desc_start - 1.
                let indent = desc_start.saturating_sub(1);
                let visible = indent + extra.chars().count();
                let pad = content_width.saturating_sub(visible.min(content_width));
                lines.push(Line::from(vec![
                    Span::styled("│", palette.fg(border_color)),
                    Span::raw(" ".repeat(indent)),
                    Span::styled(
                        extra.clone(),
                        if active {
                            palette.fg(palette.primary)
                        } else {
                            palette.fg(palette.text_muted)
                        },
                    ),
                    Span::styled(format!("{} │", " ".repeat(pad)), palette.fg(border_color)),
                ]));
            }
        }
        if start > 0 || end < matches.len() {
            let scroll_text = format!("({}/{})", selected + 1, matches.len());
            let visible = 3 + scroll_text.chars().count();
            let pad = content_width.saturating_sub(visible);
            lines.push(Line::from(vec![
                Span::styled("│   ", palette.fg(border_color)),
                Span::styled(scroll_text, palette.fg(palette.text_muted)),
                Span::styled(format!("{} │", " ".repeat(pad)), palette.fg(border_color)),
            ]));
        }
    }
    lines.push(Line::from(Span::styled(
        format!("╰{}╯", "─".repeat(inner)),
        palette.fg(border_color),
    )));
    lines
}

/// Cursor position (x, y) in terminal cells for `editor_lines`.
pub fn editor_cursor(cursor: usize, draft_len: usize, width: usize, band_top: usize) -> (u16, u16) {
    let inner = width.saturating_sub(2).max(4);
    let content_width = inner.saturating_sub(4).max(1);
    let cursor = cursor.min(draft_len);
    let row = cursor / content_width;
    let col = cursor % content_width;
    // border (1) + " > " (3) → text starts at x=4 inside the box; box begins at x=0.
    let x = (4 + col) as u16;
    let y = (band_top + 1 + row) as u16;
    (x, y)
}

pub use crate::footer::{footer_lines, footer_lines_at, footer_lines_full};
