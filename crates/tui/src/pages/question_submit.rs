//! Question dialog review/submit tab + shared tab strip/hint helpers.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::pages::question::QuestionPage;
use crate::pages::question_render::{push_wrapped_mixed, submit_hint};
use crate::theme::Palette;

const NOT_ANSWERED_LABEL: &str = "Not answered";
const REVIEW_TITLE: &str = "Review your answer before submit";
const SUBMIT_PROMPT: &str = "Ready to submit your answers?";
pub(crate) const SUBMIT_ACTIONS: [&str; 2] = ["Submit", "Cancel"];

pub(crate) fn render_submit_tab(
    page: &QuestionPage,
    width: usize,
    p: &Palette,
) -> Vec<Line<'static>> {
    let accent = p.fg(p.primary);
    let dim = p.fg(p.text_dim);
    let text = p.fg(p.text);
    let warning = p.fg(p.warning);
    let w = width.max(1);
    let mut lines = vec![
        Line::from(Span::styled("─".repeat(w), accent)),
        Line::from(Span::styled(" question", p.bold(p.primary))),
        Line::from(""),
    ];
    push_tabs(&mut lines, page, p);
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        format!(" {REVIEW_TITLE}"),
        p.bold(p.text),
    )));
    if let Some(message) = page.question_review_warning() {
        lines.push(Line::from(Span::styled(format!("  {message}"), warning)));
    }
    lines.push(Line::from(""));
    for (i, question) in page.request.questions.iter().enumerate() {
        let q_prefix = vec![Span::raw("  "), Span::styled("Q", dim), Span::raw("  ")];
        push_wrapped_mixed(&mut lines, q_prefix, "       ", &question.question, w, text);
        let answer = page
            .answers
            .get(i)
            .cloned()
            .flatten()
            .filter(|s| !s.is_empty());
        match answer {
            Some(answer) => {
                let a_prefix = vec![Span::raw("  "), Span::styled("→", accent), Span::raw("  ")];
                push_wrapped_mixed(&mut lines, a_prefix, "       ", &answer, w, text);
            }
            None => lines.push(Line::from(vec![
                Span::raw("  "),
                Span::styled("→", dim),
                Span::raw("  "),
                Span::styled(NOT_ANSWERED_LABEL, dim),
            ])),
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(format!(" {SUBMIT_PROMPT}"), text)));
    lines.push(Line::from(""));
    for (i, label) in SUBMIT_ACTIONS.iter().enumerate() {
        let num = i + 1;
        let line = if i == page.submit_action_idx {
            Line::from(Span::styled(format!("  → [{num}] {label}"), accent))
        } else {
            Line::from(Span::styled(format!("    [{num}] {label}"), dim))
        };
        lines.push(line);
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(submit_hint(page), dim)));
    lines.push(Line::from(Span::styled("─".repeat(w), accent)));
    lines
}

pub(crate) fn push_tabs(lines: &mut Vec<Line<'static>>, page: &QuestionPage, p: &Palette) {
    let active_style = Style::default()
        .bg(p.primary)
        .fg(p.text)
        .add_modifier(Modifier::BOLD);
    let dim = p.fg(p.text_dim);
    let success = p.fg(p.success);
    let mut spans: Vec<Span<'static>> = vec![Span::raw(" ")];
    for (i, question) in page.request.questions.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw("  "));
        }
        let label = if question.header.is_empty() {
            format!("Q{}", i + 1)
        } else {
            question.header.clone()
        };
        if i == page.current_tab {
            spans.push(Span::styled(format!(" {label} "), active_style));
        } else if page.is_answered(i) {
            spans.push(Span::styled(format!("(✓) {label}"), success));
        } else {
            spans.push(Span::styled(format!("(○) {label}"), dim));
        }
    }
    if !page.request.questions.is_empty() {
        spans.push(Span::raw("  "));
    }
    if page.is_submit_tab() {
        spans.push(Span::styled(
            format!(" {} ", SUBMIT_ACTIONS[0]),
            active_style,
        ));
    } else {
        spans.push(Span::styled(format!(" {} ", SUBMIT_ACTIONS[0]), dim));
    }
    lines.push(Line::from(spans));
}
