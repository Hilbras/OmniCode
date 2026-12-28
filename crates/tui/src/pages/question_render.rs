//! Question dialog rendering (old `QuestionDialogComponent.render`): tabs per
//! question + review tab, wrapped question/body/options, option markers and
//! the old hint lines.

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::markdown::{display_width, wrap_plain};
use crate::pages::question::{DisplayOption, QuestionPage};
use crate::theme::Palette;

const MAX_VISIBLE_OPTIONS: usize = 6;
const MAX_BODY_LINES: usize = 12;

/// Render the dialog at `width` columns (the band gutter is added by render).
pub fn question_lines(page: &QuestionPage, width: usize, palette: &Palette) -> Vec<Line<'static>> {
    if page.is_submit_tab() {
        render_submit_tab(page, width, palette)
    } else {
        render_question_tab(page, width, palette)
    }
}

use crate::pages::question_submit::{push_tabs, render_submit_tab};

fn render_question_tab(page: &QuestionPage, width: usize, p: &Palette) -> Vec<Line<'static>> {
    let Some(q_idx) = page.current_question_index() else {
        return render_submit_tab(page, width, p);
    };
    let Some(question) = page.request.questions.get(q_idx) else {
        return Vec::new();
    };
    let accent = p.fg(p.primary);
    let dim = p.fg(p.text_dim);
    let success = p.fg(p.success);
    let w = width.max(1);
    let mut lines = vec![
        Line::from(Span::styled("─".repeat(w), accent)),
        Line::from(Span::styled(" question", p.bold(p.primary))),
        Line::from(""),
    ];
    push_tabs(&mut lines, page, p);
    lines.push(Line::from(""));
    push_wrapped(&mut lines, " ? ", "   ", &question.question, w, accent);
    if page.is_editing_other() {
        lines.push(Line::from(Span::styled(
            "   Type your answer, then press Enter to save.",
            dim,
        )));
    }
    if !question.body.trim().is_empty() {
        lines.push(Line::from(""));
        let body_lines: Vec<&str> = question.body.trim().split('\n').collect();
        for line in body_lines.iter().take(MAX_BODY_LINES) {
            push_wrapped(&mut lines, "   ", "   ", line, w, dim);
        }
        if body_lines.len() > MAX_BODY_LINES {
            lines.push(Line::from(Span::styled(
                format!("   … {} more lines", body_lines.len() - MAX_BODY_LINES),
                dim,
            )));
        }
    }
    lines.push(Line::from(""));
    let options = page.display_options(q_idx);
    if options.is_empty() {
        lines.push(Line::from(Span::styled(question_hint(page, q_idx), dim)));
        lines.push(Line::from(Span::styled("─".repeat(w), accent)));
        return lines;
    }
    let cursor = page.current_cursor().min(options.len() - 1);
    let visible_start = compute_visible_start(cursor, options.len());
    let visible_end = (visible_start + MAX_VISIBLE_OPTIONS).min(options.len());
    let multi_set = page.multi.get(q_idx).cloned().unwrap_or_default();
    let single_selection = page.single.get(q_idx).copied().flatten();
    for (i, option) in options
        .iter()
        .enumerate()
        .take(visible_end)
        .skip(visible_start)
    {
        let num = i + 1;
        let is_cursor = i == cursor;
        let is_other = option.is_other;
        let is_selected = if question.multi_select {
            multi_set.contains(&i)
        } else {
            single_selection == Some(i)
        };
        if page.is_editing_other() && is_cursor && is_other {
            lines.push(render_editing_other_line(
                page,
                q_idx,
                option,
                num,
                is_selected,
                w,
                question.multi_select,
                p,
            ));
            continue;
        }
        let label = render_option_label(page, q_idx, option, is_cursor);
        let (prefix, tone): (String, Style) = if question.multi_select {
            let checked = if is_selected { "✓" } else { " " };
            let prefix = format!("  [{checked}] ");
            let tone = if is_selected && is_cursor {
                p.bold(p.success)
            } else if is_selected {
                success
            } else if is_cursor {
                accent
            } else {
                dim
            };
            (prefix, tone)
        } else if is_selected && page.is_answered(q_idx) {
            let prefix = if is_cursor {
                format!("  → [{num}] ")
            } else {
                format!("    [{num}] ")
            };
            let tone = if is_cursor {
                p.bold(p.success)
            } else {
                success
            };
            (prefix, tone)
        } else if is_cursor {
            (format!("  → [{num}] "), accent)
        } else {
            (format!("    [{num}] "), dim)
        };
        let continuation = " ".repeat(display_width(&prefix));
        push_wrapped(&mut lines, &prefix, &continuation, &label, w, tone);
        if !option.description.is_empty() {
            push_wrapped(
                &mut lines,
                "        ",
                "        ",
                &option.description,
                w,
                dim,
            );
        }
    }
    if visible_start > 0 || visible_end < options.len() {
        lines.push(Line::from(Span::styled(
            format!(
                "   showing {}-{} of {}",
                visible_start + 1,
                visible_end,
                options.len()
            ),
            dim,
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(question_hint(page, q_idx), dim)));
    lines.push(Line::from(Span::styled("─".repeat(w), accent)));
    lines
}

fn render_option_label(
    page: &QuestionPage,
    q_idx: usize,
    option: &DisplayOption,
    is_cursor: bool,
) -> String {
    if !option.is_other {
        return option.label.clone();
    }
    let value = page.other_draft_value(q_idx);
    if page.is_editing_other() && is_cursor {
        return format!("{}: {value}", option.label);
    }
    if !value.is_empty() {
        return format!("{}: {value}", option.label);
    }
    option.label.clone()
}

#[allow(clippy::too_many_arguments)]
fn render_editing_other_line(
    page: &QuestionPage,
    q_idx: usize,
    option: &DisplayOption,
    num: usize,
    is_selected: bool,
    width: usize,
    multi: bool,
    p: &Palette,
) -> Line<'static> {
    let body = if multi {
        let checked = if is_selected { "✓" } else { " " };
        format!("  [{checked}] {}: ", option.label)
    } else {
        format!("  → [{num}] {}: ", option.label)
    };
    let prefix_style = if multi {
        if is_selected {
            p.bold(p.success)
        } else {
            p.fg(p.primary)
        }
    } else if is_selected && page.is_answered(q_idx) {
        p.bold(p.success)
    } else {
        p.fg(p.primary)
    };
    let input = &page.other_input;
    let cur = page.other_cursor.min(input.len());
    let mut rendered = String::with_capacity(input.len() + 4);
    rendered.push_str(&input[..cur]);
    rendered.push('█');
    rendered.push_str(&input[cur..]);
    let room = width.saturating_sub(display_width(&body)).max(1);
    Line::from(vec![
        Span::styled(body, prefix_style),
        Span::raw(clip_display(&rendered, room)),
    ])
}

fn push_wrapped(
    lines: &mut Vec<Line<'static>>,
    first_prefix: &str,
    continuation_prefix: &str,
    content: &str,
    width: usize,
    style: Style,
) {
    let prefix_width = display_width(first_prefix).max(display_width(continuation_prefix));
    let content_width = width.saturating_sub(prefix_width).max(1);
    let wrapped = wrap_plain(content, content_width);
    for (i, row) in wrapped.iter().enumerate() {
        let prefix = if i == 0 {
            first_prefix
        } else {
            continuation_prefix
        };
        lines.push(Line::from(Span::styled(format!("{prefix}{row}"), style)));
    }
}

pub(crate) fn push_wrapped_mixed(
    lines: &mut Vec<Line<'static>>,
    first_prefix: Vec<Span<'static>>,
    continuation_prefix: &str,
    content: &str,
    width: usize,
    content_style: Style,
) {
    let first_width: usize = first_prefix.iter().map(|s| display_width(&s.content)).sum();
    let prefix_width = first_width.max(display_width(continuation_prefix));
    let content_width = width.saturating_sub(prefix_width).max(1);
    let wrapped = wrap_plain(content, content_width);
    for (i, row) in wrapped.iter().enumerate() {
        let mut spans: Vec<Span<'static>> = if i == 0 {
            first_prefix.clone()
        } else {
            vec![Span::raw(continuation_prefix.to_string())]
        };
        spans.push(Span::styled(row.clone(), content_style));
        lines.push(Line::from(spans));
    }
}

fn question_hint(page: &QuestionPage, q_idx: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    if page.is_editing_other() {
        parts.push("type answer".into());
        parts.push("↵ save".into());
        if page.total_tabs() > 1 {
            parts.push("tab switch".into());
        }
        parts.push("esc cancel".into());
    } else {
        let option_count = page.display_options(q_idx).len().min(9);
        let number_hint = if option_count <= 1 {
            "1".to_string()
        } else {
            format!("1-{option_count}")
        };
        parts.push("↑↓ select".into());
        let action = if page
            .request
            .questions
            .get(q_idx)
            .is_some_and(|q| q.multi_select)
        {
            "toggle"
        } else {
            "choose"
        };
        parts.push(format!("{number_hint} / ↵ {action}"));
        if page.total_tabs() > 1 {
            parts.push("←/→/tab switch".into());
        }
        parts.push("esc cancel".into());
    }
    format!("  {}", parts.join("  "))
}

pub(crate) fn submit_hint(page: &QuestionPage) -> String {
    let mut parts = vec![
        "↑↓ select".to_string(),
        "1/2 choose".to_string(),
        "↵ confirm".to_string(),
    ];
    if page.total_tabs() > 1 {
        parts.push("←/→/tab switch".into());
    }
    parts.push("esc cancel".into());
    format!("  {}", parts.join("  "))
}

fn compute_visible_start(cursor: usize, total: usize) -> usize {
    if total <= MAX_VISIBLE_OPTIONS {
        return 0;
    }
    let half = MAX_VISIBLE_OPTIONS / 2;
    let max_start = total - MAX_VISIBLE_OPTIONS;
    cursor.saturating_sub(half).min(max_start)
}

fn clip_display(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let w = display_width(&ch.to_string());
        if used + w > width {
            break;
        }
        out.push(ch);
        used += w;
    }
    out
}
