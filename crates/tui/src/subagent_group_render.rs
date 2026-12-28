//! Old `AgentGroupComponent` branch-tree renderer for 2+ parallel Agent cards.

use ratatui::text::{Line, Span};

use crate::subagent_model::SubagentCard;
use crate::subagent_render::{format_elapsed, format_tokens, stats_text};
use crate::swarm_panel_text::truncate_spans;
use crate::theme::Palette;
use crate::transcript::SubagentStatus;

/// Old `AgentGroupComponent` branch tree for 2+ consecutive Agent cards.
pub fn render_subagent_group(
    cards: &[&SubagentCard],
    width: usize,
    now_ms: u64,
    palette: &Palette,
) -> Vec<Line<'static>> {
    let total = cards.len();
    let mut lines = vec![Line::from(""), group_header(cards, width, now_ms, palette)];
    for (index, card) in cards.iter().enumerate() {
        let is_last = index + 1 == total;
        let branch = if is_last { "└─" } else { "├─" };
        let mut spans = vec![
            Span::raw(format!("  {branch} ")),
            Span::styled(card.subagent_type.clone(), palette.fg(palette.primary)),
        ];
        if !card.description.is_empty() {
            spans.push(Span::styled(
                format!(" · {}", card.description),
                palette.fg(palette.text_dim),
            ));
        }
        spans.push(Span::styled(
            stats_text(card, now_ms, true),
            palette.fg(palette.text_dim),
        ));
        spans.push(Span::styled(
            " · ".to_string(),
            palette.fg(palette.text_dim),
        ));
        let (tail, tail_style) = match card.status {
            SubagentStatus::Completed => ("✓ Completed", palette.fg(palette.success)),
            SubagentStatus::Failed => ("✗ Failed", palette.fg(palette.error)),
            SubagentStatus::Stopped => ("■ Stopped", palette.fg(palette.warning)),
            SubagentStatus::Running => ("Running", palette.fg(palette.primary)),
        };
        spans.push(Span::styled(tail.to_string(), tail_style));
        lines.push(Line::from(truncate_spans(spans, width)));

        let branch2 = if is_last { "   " } else { "│  " };
        let prefix = format!("  {branch2}    ");
        match card.status {
            SubagentStatus::Failed => {
                let first = card
                    .summary
                    .lines()
                    .find(|line| !line.trim().is_empty())
                    .unwrap_or("Failed");
                lines.push(Line::from(truncate_spans(
                    vec![
                        Span::raw(prefix),
                        Span::styled(
                            format!("Error: {}", first.trim()),
                            palette.fg(palette.error),
                        ),
                    ],
                    width,
                )));
            }
            SubagentStatus::Running => {
                let activity = card
                    .latest_activity_line()
                    .unwrap_or_else(|| "Still working…".to_string());
                lines.push(Line::from(truncate_spans(
                    vec![
                        Span::raw(prefix),
                        Span::styled(activity, palette.fg(palette.text_dim)),
                    ],
                    width,
                )));
            }
            SubagentStatus::Completed | SubagentStatus::Stopped => {}
        }
    }
    lines
}

fn group_header(
    cards: &[&SubagentCard],
    width: usize,
    now_ms: u64,
    palette: &Palette,
) -> Line<'static> {
    let total = cards.len();
    let done = cards
        .iter()
        .filter(|card| card.status == SubagentStatus::Completed)
        .count();
    let failed = cards
        .iter()
        .filter(|card| {
            matches!(
                card.status,
                SubagentStatus::Failed | SubagentStatus::Stopped
            )
        })
        .count();
    let running = cards
        .iter()
        .filter(|card| card.status == SubagentStatus::Running)
        .count();
    let all_terminal = running == 0;
    let mut spans = vec![Span::styled(
        "● ".to_string(),
        if all_terminal {
            palette.fg(palette.success)
        } else {
            palette.fg(palette.text)
        },
    )];
    let label = if all_terminal {
        let types: std::collections::BTreeSet<&str> = cards
            .iter()
            .map(|card| card.subagent_type.as_str())
            .collect();
        if types.len() == 1 {
            format!(
                "{total} {} agents finished",
                types.iter().next().unwrap_or(&"")
            )
        } else {
            format!("{total} agents finished")
        }
    } else {
        let mut parts = Vec::new();
        if done > 0 {
            parts.push(format!("{done} done"));
        }
        if failed > 0 {
            parts.push(format!("{failed} failed"));
        }
        if running > 0 {
            parts.push(format!("{running} running"));
        }
        if parts.is_empty() {
            format!("Running {total} agents")
        } else {
            format!("Running {total} agents ({})", parts.join(", "))
        }
    };
    spans.push(Span::styled(label, palette.bold(palette.primary)));
    let total_tools: usize = cards.iter().map(|card| card.finished_tool_count()).sum();
    let total_tokens: u64 = cards.iter().filter_map(|card| card.tokens).sum();
    let max_elapsed = cards
        .iter()
        .filter_map(|card| card.elapsed_seconds(now_ms))
        .max();
    let mut tail_parts = Vec::new();
    if total_tools > 0 {
        tail_parts.push(format!(
            "{total_tools} tool{}",
            if total_tools == 1 { "" } else { "s" }
        ));
    }
    if total_tokens > 0 {
        tail_parts.push(format_tokens(total_tokens));
    }
    if let Some(seconds) = max_elapsed {
        tail_parts.push(format_elapsed(seconds));
    }
    if !tail_parts.is_empty() {
        spans.push(Span::styled(
            format!(" · {}", tail_parts.join(" · ")),
            palette.fg(palette.text_dim),
        ));
    }
    Line::from(truncate_spans(spans, width))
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
    fn group_tree_matches_old_header_rows_and_activity() {
        let palette = Palette::dark();
        let mut a = card("explore", "inspect project");
        a.started_at_ms = Some(0);
        a.record_tool_call("t1", "Read", &serde_json::json!({"path": "src/a.ts"}));
        let mut b = card("coder", "write tests");
        b.started_at_ms = Some(0);
        b.status = SubagentStatus::Completed;
        b.ended_at_ms = Some(12_000);
        let out = text(&render_subagent_group(&[&a, &b], 110, 12_000, &palette));
        assert!(
            out.contains("Running 2 agents (1 done, 1 running) · 12s"),
            "{out}"
        );
        assert!(
            out.contains("explore · inspect project · k2 · medium · 0 tools · 12s · Running"),
            "{out}"
        );
        assert!(out.contains("Using Read (src/a.ts)"), "{out}");
        assert!(
            out.contains("coder · write tests · k2 · medium · 0 tools · 12s · ✓ Completed"),
            "{out}"
        );
    }
}
