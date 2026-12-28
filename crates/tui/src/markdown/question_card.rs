//! `AskUserQuestion` tool-card rendering (old `ToolCallComponent` question
//! card), kept out of `card.rs` for size.

use ratatui::text::{Line, Span};

use crate::markdown::card::{ToolCard, ToolStatus, clip_head};
use crate::markdown::render::{GUTTER, MESSAGE_INDENT, wrap_plain};
use crate::theme::Palette;

/// Old `AskUserQuestion` card: `● Waiting for your input` →
/// `● Collected your answers` (or `✗ Could not collect your input`), with the
/// JSON result rendered as a friendly Q/A list instead of a raw dump.
pub(crate) fn render_question_card(
    card: &ToolCard,
    width: usize,
    palette: &Palette,
    expanded: bool,
) -> Vec<Line<'static>> {
    let background = serde_json::from_str::<serde_json::Value>(&card.args)
        .ok()
        .and_then(|v| v.get("background").and_then(|b| b.as_bool()))
        .unwrap_or(false);
    let (bullet, bullet_style, label, label_style) = match card.status {
        ToolStatus::Running => (
            "● ",
            palette.fg(palette.text),
            if background {
                "Starting background question".to_string()
            } else {
                "Waiting for your input".to_string()
            },
            palette.bold(palette.primary),
        ),
        ToolStatus::Ok => (
            "● ",
            palette.fg(palette.success),
            if background {
                "Started background question".to_string()
            } else {
                "Collected your answers".to_string()
            },
            palette.bold(palette.primary),
        ),
        ToolStatus::Error => (
            "✗ ",
            palette.fg(palette.error),
            "Could not collect your input".to_string(),
            palette.bold(palette.error),
        ),
    };
    let dim = palette.fg(palette.text_dim);
    let prefix = format!("{GUTTER}{MESSAGE_INDENT}");
    let mut lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::raw(GUTTER),
            Span::styled(bullet, bullet_style),
            Span::styled(label, label_style),
        ]),
    ];
    if card.status == ToolStatus::Running || card.status == ToolStatus::Error {
        let rows: Vec<String> = card
            .output
            .lines()
            .map(|l| l.trim_end().to_string())
            .filter(|l| !l.trim().is_empty())
            .collect();
        if card.status == ToolStatus::Error {
            for row in rows.iter().take(if expanded { usize::MAX } else { 3 }) {
                lines.push(Line::from(Span::styled(
                    format!("{prefix}{}", clip_head(row, width.saturating_sub(3))),
                    palette.fg(palette.error),
                )));
            }
        }
        return lines;
    }
    // Success: parse {"answers": {...}, "note": "..."} into readable Q/A lines.
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&card.output) else {
        for row in card.output.lines().filter(|l| !l.trim().is_empty()) {
            lines.push(Line::from(Span::styled(
                format!("{prefix}{}", clip_head(row, width.saturating_sub(3))),
                dim,
            )));
        }
        return lines;
    };
    let answers = value.get("answers").and_then(|a| a.as_object());
    let has_answers = answers.is_some_and(|a| !a.is_empty());
    if !has_answers {
        let note = value
            .get("note")
            .and_then(|n| n.as_str())
            .filter(|n| !n.is_empty())
            .unwrap_or("User dismissed the question.");
        lines.push(Line::from(Span::styled(format!("{prefix}{note}"), dim)));
        return lines;
    }
    let accent = palette.fg(palette.primary);
    let text = palette.fg(palette.text);
    for (question, answer) in answers.into_iter().flatten() {
        let answer_text = answer
            .as_str()
            .map(|s| s.to_string())
            .unwrap_or_else(|| answer.to_string());
        for row in wrap_plain(question, width.saturating_sub(3).max(8)) {
            lines.push(Line::from(vec![
                Span::styled(format!("{prefix}Q  "), dim),
                Span::styled(row, dim),
            ]));
        }
        for row in wrap_plain(&answer_text, width.saturating_sub(3).max(8)) {
            lines.push(Line::from(vec![
                Span::styled(format!("{prefix}→  "), accent),
                Span::styled(row, text),
            ]));
        }
    }
    lines
}
