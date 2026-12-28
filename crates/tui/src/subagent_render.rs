//! Render the old single Agent card and parallel AgentGroup branch tree.

use ratatui::text::{Line, Span};

use crate::footer::format_token_count;
use crate::motion::SpinnerStyle;
use crate::subagent_model::{StreamTone, SubagentCard, SubagentToolStatus};
use crate::swarm_panel_text::truncate_spans;
use crate::theme::Palette;
use crate::transcript::SubagentStatus;

const MAX_SUBAGENT_DESCRIPTION_LENGTH: usize = 60;
const WINDOW_PREFIX: &str = "  │ ";
const WINDOW_ROWS: usize = 2;

pub(super) fn format_subagent_label(agent_name: &str) -> String {
    let raw = agent_name.trim();
    if raw.is_empty() {
        return "SubAgent".to_string();
    }
    let label = raw
        .split(|ch: char| ch == '-' || ch == '_' || ch.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    if label.to_ascii_lowercase().ends_with("agent") {
        label
    } else {
        format!("{label} Agent")
    }
}

pub(super) fn format_elapsed(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds}s")
    } else {
        format!("{}m {}s", seconds / 60, seconds % 60)
    }
}

pub(super) fn format_tokens(tokens: u64) -> String {
    format!("{} tok", format_token_count(tokens))
}

pub(super) fn clip_description(description: &str) -> String {
    let count = description.chars().count();
    if count <= MAX_SUBAGENT_DESCRIPTION_LENGTH {
        return description.to_string();
    }
    let mut out: String = description
        .chars()
        .take(MAX_SUBAGENT_DESCRIPTION_LENGTH.saturating_sub(1))
        .collect();
    out.push('…');
    out
}

pub(super) fn stats_text(card: &SubagentCard, now_ms: u64, group: bool) -> String {
    let mut parts = Vec::new();
    if let Some(model) = card.model.as_deref().filter(|model| !model.is_empty()) {
        parts.push(model.to_string());
    }
    if let Some(effort) = card.effort.as_deref().filter(|effort| !effort.is_empty()) {
        parts.push(effort.to_string());
    }
    let tools = if group {
        card.finished_tool_count()
    } else {
        card.tools.len()
    };
    parts.push(format!("{tools} tool{}", if tools == 1 { "" } else { "s" }));
    if let Some(seconds) = card.elapsed_seconds(now_ms) {
        parts.push(format_elapsed(seconds));
    }
    if let Some(tokens) = card.tokens.filter(|tokens| *tokens > 0) {
        parts.push(format_tokens(tokens));
    }
    format!(" · {}", parts.join(" · "))
}

pub(super) fn status_word(status: SubagentStatus) -> &'static str {
    match status {
        SubagentStatus::Running => "Running",
        SubagentStatus::Completed => "Completed",
        SubagentStatus::Failed => "Failed",
        SubagentStatus::Stopped => "Stopped",
    }
}

/// Old single-card view: header, one-line tool summary, fixed two-row window.
pub fn render_subagent_card(
    card: &SubagentCard,
    width: usize,
    now_ms: u64,
    palette: &Palette,
) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from("")];
    lines.push(header_line(card, width, now_ms, palette));
    lines.push(summary_line(card, palette));
    lines.extend(window_lines(card, width, palette));
    lines
}

fn header_line(card: &SubagentCard, width: usize, now_ms: u64, palette: &Palette) -> Line<'static> {
    let label = format_subagent_label(&card.subagent_type);
    let description = clip_description(&card.description);
    let description_plain = if description.is_empty() {
        String::new()
    } else {
        format!(" ({description})")
    };
    let stats = stats_text(card, now_ms, false);
    let mut spans = Vec::new();
    match card.status {
        SubagentStatus::Completed => {
            spans.push(Span::styled("● ".to_string(), palette.fg(palette.success)));
            spans.push(Span::styled(label, palette.bold(palette.success)));
            spans.push(Span::styled(
                format!(" Completed{description_plain}{stats}"),
                palette.fg(palette.success),
            ));
        }
        status => {
            let (marker, style) = match status {
                SubagentStatus::Failed => ("✗ ", palette.fg(palette.error)),
                SubagentStatus::Stopped => ("■ ", palette.fg(palette.warning)),
                SubagentStatus::Running => ("", palette.fg(palette.primary)),
                SubagentStatus::Completed => unreachable!(),
            };
            if status == SubagentStatus::Running {
                let frame = SpinnerStyle::Braille.frame_at(now_ms);
                spans.push(Span::styled(
                    format!("{frame} "),
                    palette.fg(palette.primary),
                ));
            } else {
                spans.push(Span::styled(marker.to_string(), style));
            }
            spans.push(Span::styled(label, palette.bold(palette.primary)));
            let status_style = match status {
                SubagentStatus::Failed => palette.fg(palette.error),
                SubagentStatus::Stopped => palette.fg(palette.warning),
                _ => palette.fg(palette.primary),
            };
            spans.push(Span::styled(
                format!(" {}", status_word(status)),
                status_style,
            ));
            if !description_plain.is_empty() {
                spans.push(Span::styled(
                    description_plain,
                    palette.fg(palette.text_dim),
                ));
            }
            spans.push(Span::styled(stats, palette.fg(palette.text_dim)));
        }
    }
    Line::from(truncate_spans(spans, width))
}

fn summary_line(card: &SubagentCard, palette: &Palette) -> Line<'static> {
    let count = card.tools.len();
    let count_label = format!("{count} tool{}", if count == 1 { "" } else { "s" });
    let Some(tool) = card.current_tool() else {
        return Line::from(Span::styled(
            format!("  · {count_label}"),
            palette.fg(palette.text_dim),
        ));
    };
    let verb = if tool.status == SubagentToolStatus::Running {
        "Using"
    } else {
        "Used"
    };
    let mut spans = vec![
        Span::styled(
            format!("  · {count_label} · "),
            palette.fg(palette.text_dim),
        ),
        Span::raw(format!("{verb} ")),
        Span::styled(tool.name.clone(), palette.fg(palette.primary)),
    ];
    if let Some(arg) = tool.key_arg.as_deref().filter(|arg| !arg.is_empty()) {
        spans.push(Span::styled(
            format!(" ({arg})"),
            palette.fg(palette.text_dim),
        ));
    }
    match tool.status {
        SubagentToolStatus::Failed => {
            spans.push(Span::styled(" ✗".to_string(), palette.fg(palette.error)));
        }
        SubagentToolStatus::Done => {
            spans.push(Span::styled(" ✓".to_string(), palette.fg(palette.success)));
        }
        SubagentToolStatus::Running => {}
    }
    Line::from(spans)
}

fn window_lines(card: &SubagentCard, width: usize, palette: &Palette) -> Vec<Line<'static>> {
    let content_width = width.saturating_sub(WINDOW_PREFIX.len()).max(1);
    let (source, style, fallback_dots) = match card.status {
        SubagentStatus::Running => match card.active_content() {
            Some((text, tone)) => (
                text,
                if tone == StreamTone::Thinking {
                    palette.dim(palette.text_dim)
                } else {
                    palette.fg(palette.text_dim)
                },
                true,
            ),
            None => ("…".to_string(), palette.fg(palette.text_dim), false),
        },
        SubagentStatus::Failed => {
            let source = if !card.summary.trim().is_empty() {
                card.summary.clone()
            } else {
                card.activity_text.clone()
            };
            (source, palette.fg(palette.error), false)
        }
        SubagentStatus::Completed | SubagentStatus::Stopped => {
            let source = if !card.activity_text.trim().is_empty() {
                card.activity_text.clone()
            } else {
                card.summary.clone()
            };
            (source, palette.fg(palette.text), false)
        }
    };
    let mut rows = tail_rows(&source, content_width, WINDOW_ROWS);
    if rows.is_empty() && fallback_dots {
        rows.push("…".to_string());
    }
    let mut lines = Vec::new();
    for row in 0..WINDOW_ROWS {
        let mut spans = vec![Span::styled(
            WINDOW_PREFIX.to_string(),
            palette.fg(palette.text_dim),
        )];
        if let Some(text) = rows.get(row) {
            spans.push(Span::styled(text.clone(), style));
        }
        lines.push(Line::from(spans));
    }
    lines
}

fn tail_rows(text: &str, width: usize, max_rows: usize) -> Vec<String> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let mut rows = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        rows.extend(crate::markdown::wrap_plain(line.trim_end(), width.max(1)));
    }
    if rows.len() > max_rows {
        rows.split_off(rows.len() - max_rows)
    } else {
        rows
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn card(kind: &str, description: &str) -> SubagentCard {
        let mut card = SubagentCard::from_spawn_payload(&serde_json::json!({
            "agent_id": "agent-1",
            "subagent_type": kind,
            "description": description,
            "model": {"provider": "p", "model": "k2", "effort": "medium"}
        }))
        .unwrap();
        card.started_at_ms = Some(0);
        card
    }

    fn text(lines: &[Line<'_>]) -> String {
        lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn single_card_matches_old_header_stats_and_window() {
        let palette = Palette::dark();
        let mut c = card("explore", "explore project xxx");
        c.started_at_ms = Some(10_000);
        let out = text(&render_subagent_card(&c, 110, 20_000, &palette));
        assert!(
            out.contains(
                "Explore Agent Running (explore project xxx) · k2 · medium · 0 tools · 10s"
            ),
            "{out}"
        );
        c.record_tool_call("t1", "Read", &serde_json::json!({"path": "src/a.ts"}));
        c.started_at_ms = Some(0);
        let out = text(&render_subagent_card(&c, 110, 10_000, &palette));
        assert!(
            out.contains(
                "Explore Agent Running (explore project xxx) · k2 · medium · 1 tool · 10s"
            ),
            "{out}"
        );
        assert!(out.contains("Using Read (src/a.ts)"), "{out}");
        c.append_delta(Some("answer1\nanswer2\nanswer3"), None);
        let out = text(&render_subagent_card(&c, 110, 10_000, &palette));
        assert!(out.contains("│ answer3"), "{out}");
        c.apply_completed_at(&serde_json::json!({"result_preview": "ignored"}), 12_000);
        let out = text(&render_subagent_card(&c, 110, 12_000, &palette));
        assert!(
            out.contains(
                "Explore Agent Completed (explore project xxx) · k2 · medium · 1 tool · 12s"
            ),
            "{out}"
        );
        assert!(out.contains("│ answer3"), "{out}");
        c.apply_failed_at(
            &serde_json::json!({"error": "subagent exceeded max_steps"}),
            13_000,
        );
        let out = text(&render_subagent_card(&c, 110, 13_000, &palette));
        assert!(
            out.contains("Explore Agent Failed (explore project xxx)"),
            "{out}"
        );
        assert!(out.contains("│ subagent exceeded max_steps"), "{out}");
    }
}
