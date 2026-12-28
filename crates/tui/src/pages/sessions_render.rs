//! Session picker rendering (old `SessionPickerComponent.renderLines`):
//! header + hints, `Search:` row, cards with title / relative time /
//! `← current` / full id + `~`-aliased dir / `› last prompt`, paging footer,
//! and the `[y/N]` delete confirmation line.

use ratatui::text::{Line, Span};

use crate::pages::sessions::SessionsPage;
use crate::pages::sessions_time::{format_relative_time, home_alias, truncate_right};
use crate::theme::Palette;

pub fn sessions_lines(
    page: &SessionsPage,
    width: usize,
    palette: &Palette,
    now_ms: i64,
) -> Vec<Line<'static>> {
    let w = width.max(1);
    let mut lines: Vec<Line<'static>> = vec![Line::from(Span::styled(
        "─".repeat(w),
        palette.fg(palette.primary),
    ))];
    let title = if page.scope_all {
        "All sessions"
    } else {
        "Sessions"
    };
    let scope_hint = if page.scope_all {
        "Ctrl+A current cwd"
    } else {
        "Ctrl+A all"
    };
    let rows = page.matched();
    if page.all.is_empty() {
        lines.push(Line::from(Span::styled(
            truncate_right(title, w),
            palette.bold(palette.primary),
        )));
        lines.push(Line::from(Span::styled(
            truncate_right(&format!("{scope_hint} · Esc cancel"), w),
            palette.fg(palette.text_muted),
        )));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            truncate_right("No sessions found.", w),
            palette.fg(palette.text_muted),
        )));
        lines.push(Line::from(Span::styled(
            "─".repeat(w),
            palette.fg(palette.primary),
        )));
        return lines;
    }
    let mut title_spans = vec![Span::styled(
        truncate_right(title, w),
        palette.bold(palette.primary),
    )];
    if page.query.is_empty() {
        title_spans.push(Span::styled(
            "  (type to search)",
            palette.fg(palette.text_muted),
        ));
    }
    lines.push(Line::from(title_spans));
    let mut hint_parts: Vec<&str> = Vec::new();
    if !page.query.is_empty() {
        hint_parts.push("Backspace clear");
    }
    hint_parts.extend([
        "↑↓ navigate",
        scope_hint,
        "Ctrl+X delete",
        "Enter select",
        "Esc cancel",
    ]);
    lines.push(Line::from(Span::styled(
        truncate_right(&hint_parts.join(" · "), w),
        palette.fg(palette.text_muted),
    )));
    lines.push(Line::from(""));
    if !page.query.is_empty() {
        lines.push(Line::from(vec![
            Span::styled("Search: ", palette.fg(palette.primary)),
            Span::styled(page.query.clone(), palette.fg(palette.text)),
        ]));
    }
    if rows.is_empty() {
        lines.push(Line::from(Span::styled(
            truncate_right("No matches", w),
            palette.fg(palette.text_muted),
        )));
        lines.push(Line::from(Span::styled(
            "─".repeat(w),
            palette.fg(palette.primary),
        )));
        return lines;
    }
    let max_visible = page.max_visible.max(1);
    let selected = page.selected.min(rows.len() - 1);
    let visible_start = selected
        .saturating_sub(max_visible / 2)
        .min(rows.len().saturating_sub(max_visible));
    let visible_end = (visible_start + max_visible).min(rows.len());
    for (vi, row) in rows[visible_start..visible_end].iter().enumerate() {
        let is_selected = visible_start + vi == selected;
        let is_current = row.id == page.current_id;
        lines.extend(render_session_card(
            row,
            w,
            is_selected,
            is_current,
            palette,
            now_ms,
        ));
        if visible_start + vi + 1 < visible_end {
            lines.push(Line::from(""));
        }
    }
    if rows.len() > (visible_end - visible_start) || !page.query.is_empty() {
        let total_suffix = if !page.query.is_empty() {
            format!("{} matches", rows.len())
        } else if rows.len() == page.all.len() {
            format!("{} sessions", rows.len())
        } else {
            format!("{} loaded / {} sessions", rows.len(), page.all.len())
        };
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            truncate_right(
                &format!(
                    "Showing {}-{} of {total_suffix}",
                    visible_start + 1,
                    visible_end
                ),
                w,
            ),
            palette.fg(palette.text_muted),
        )));
    }
    if let Some((_id, title, deleting)) = page.delete_state() {
        lines.push(Line::from(""));
        let prefix = if deleting {
            "Deleting session \""
        } else {
            "Delete session \""
        };
        let suffix = if deleting { "\"…" } else { "\"? [y/N]" };
        let budget = w.saturating_sub(prefix.chars().count() + suffix.chars().count());
        let shown = truncate_right(title, budget);
        let head = format!("{prefix}{shown}{suffix}");
        let style = if deleting {
            palette.fg(palette.text_muted)
        } else {
            palette.bold(palette.warning)
        };
        lines.push(Line::from(Span::styled(truncate_right(&head, w), style)));
    }
    lines.push(Line::from(Span::styled(
        "─".repeat(w),
        palette.fg(palette.primary),
    )));
    lines
}

fn render_session_card(
    row: &crate::pages::sessions::SessionRow,
    width: usize,
    is_selected: bool,
    is_current: bool,
    palette: &Palette,
    now_ms: i64,
) -> Vec<Line<'static>> {
    let pointer = if is_selected { "❯" } else { " " };
    let title_text = if row.title.trim().is_empty() {
        row.id.clone()
    } else {
        single_line(&row.title)
    };
    let time = format_relative_time(row.updated_ms, now_ms);
    let trailing = {
        let mut parts: Vec<&str> = Vec::new();
        if !time.is_empty() {
            parts.push(&time);
        }
        if is_current {
            parts.push("← current");
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("  {}", parts.join("  "))
        }
    };
    let prefix_w = 2usize;
    let budget = width
        .saturating_sub(prefix_w + trailing.chars().count())
        .max(8);
    let shown_title = truncate_right(&title_text, budget);
    let title_style = if is_selected {
        palette.bold(palette.primary)
    } else {
        palette.fg(palette.text)
    };
    let mut header = vec![
        Span::styled(
            format!("{pointer} "),
            if is_selected {
                palette.fg(palette.primary)
            } else {
                palette.fg(palette.text_dim)
            },
        ),
        Span::styled(shown_title, title_style),
    ];
    if !time.is_empty() {
        header.push(Span::raw("  "));
        header.push(Span::styled(time.clone(), palette.fg(palette.text_dim)));
    }
    if is_current {
        header.push(Span::raw("  "));
        header.push(Span::styled("← current", palette.fg(palette.success)));
    }
    let mut card = vec![Line::from(header)];
    let dir = home_alias(&row.work_dir, &std::env::var("HOME").unwrap_or_default());
    let meta = format!("  {}   {}", row.id, dir);
    if crate::markdown::display_width(&meta) <= width {
        card.push(Line::from(Span::styled(
            truncate_right(&meta, width),
            palette.fg(palette.text_muted),
        )));
    } else {
        card.push(Line::from(Span::styled(
            truncate_right(&format!("  {}", row.id), width),
            palette.fg(palette.text_muted),
        )));
        card.push(Line::from(Span::styled(
            truncate_right(
                &format!("  {}", truncate_path_left(&dir, width.saturating_sub(2))),
                width,
            ),
            palette.fg(palette.text_muted),
        )));
    }
    if let Some(prompt) = row
        .last_prompt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let prompt_text = truncate_right(&single_line(prompt), width.saturating_sub(4).max(1));
        card.push(Line::from(Span::styled(
            truncate_right(&format!("  › {prompt_text}"), width),
            palette.fg(palette.text_dim),
        )));
    }
    card
}

fn single_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Left-truncate a path keeping the tail (`…/tail`), old `truncatePathLeft`.
fn truncate_path_left(path: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if crate::markdown::display_width(path) <= width {
        return path.to_string();
    }
    if width == 1 {
        return "…".to_string();
    }
    let budget = width - 1;
    let chars: Vec<char> = path.chars().collect();
    let mut used = 0usize;
    let mut i = chars.len();
    while i > 0 {
        let w = crate::markdown::display_width(&chars[i - 1].to_string());
        if used + w > budget {
            break;
        }
        used += w;
        i -= 1;
    }
    format!("…{}", chars[i..].iter().collect::<String>())
}
