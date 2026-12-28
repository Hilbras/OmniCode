//! Render the live `Agent Swarm` progress panel (old
//! `AgentSwarmProgressComponent`: blank/header/blank/grid/blank/status/blank,
//! grid-height-aware text or compact cells).

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use super::swarm_panel_layout as layout;
use super::swarm_panel_model::SwarmProgress;
use super::swarm_panel_status::render_status_line;
use super::swarm_panel_text::{pad_spans, spans_width, truncate_spans};
use crate::theme::Palette;

const LEFT_INDENT: &str = " ";
const RIGHT_GAP: usize = 1;

/// Render the panel block (blank top padding, header, grid, status, blank tail).
pub fn render_lines(
    panel: &SwarmProgress,
    width: usize,
    max_grid_rows: Option<usize>,
    now_ms: u64,
    spinner_text: Option<&str>,
    palette: &Palette,
) -> Vec<Line<'static>> {
    let outer_width = width.max(1);
    let inner_width = outer_width
        .saturating_sub(LEFT_INDENT.len())
        .saturating_sub(RIGHT_GAP)
        .max(1);
    let mut raw: Vec<Vec<Span<'static>>> = Vec::new();
    raw.push(Vec::new());
    raw.push(render_header(panel, inner_width, palette));
    raw.push(Vec::new());
    if panel.members.is_empty() {
        raw.push(render_status_line(
            panel,
            inner_width,
            spinner_text,
            palette,
        ));
    } else {
        raw.extend(render_grid(
            panel,
            inner_width,
            max_grid_rows,
            now_ms,
            palette,
        ));
        raw.push(Vec::new());
        raw.push(render_status_line(
            panel,
            inner_width,
            spinner_text,
            palette,
        ));
    }
    raw.push(Vec::new());
    raw.into_iter()
        .map(|spans| {
            let mut line_spans = vec![Span::raw(LEFT_INDENT)];
            line_spans.extend(truncate_spans(spans, inner_width));
            Line::from(line_spans)
        })
        .collect()
}

fn render_header(panel: &SwarmProgress, width: usize, palette: &Palette) -> Vec<Span<'static>> {
    if width <= 3 {
        return vec![Span::styled("─".repeat(width), palette.fg(palette.primary))];
    }
    let prefix = Span::styled("─ ", palette.fg(palette.primary));
    let label_width = width.saturating_sub(2 + 1).max(1);
    let mut label: Vec<Span<'static>> = gradient_title(palette);
    if !panel.description.is_empty() {
        label.push(Span::styled(" ─ ".to_string(), palette.fg(palette.primary)));
        label.push(Span::styled(
            panel.description.clone(),
            palette.fg(palette.text),
        ));
    }
    let model_text = match (panel.model.as_deref(), panel.effort.as_deref()) {
        (Some(model), Some(effort)) if !model.is_empty() && !effort.is_empty() => {
            format!("{model} · {effort}")
        }
        (Some(model), _) if !model.is_empty() => model.to_string(),
        _ => String::new(),
    };
    if !model_text.is_empty() {
        label.push(Span::styled(" ─ ".to_string(), palette.fg(palette.primary)));
        label.push(Span::styled(model_text, palette.fg(palette.text_dim)));
    }
    let label = truncate_spans(label, label_width);
    let label_display_width = spans_width(&label);
    let mut spans = vec![prefix];
    spans.extend(label);
    let suffix_width = width.saturating_sub(2).saturating_sub(label_display_width);
    if suffix_width > 0 {
        let dashes = "─".repeat(suffix_width.saturating_sub(1));
        spans.push(Span::styled(
            format!(" {dashes}"),
            palette.fg(palette.primary),
        ));
    }
    spans
}

fn gradient_title(palette: &Palette) -> Vec<Span<'static>> {
    let chars: Vec<char> = "Agent Swarm".chars().collect();
    let len = chars.len();
    chars
        .into_iter()
        .enumerate()
        .map(|(index, ch)| {
            let t = if len <= 1 {
                0.0
            } else {
                ((index as f32 / (len - 1) as f32) * 1.3).clamp(0.0, 1.0)
            };
            let color = interpolate(palette.primary, palette.accent, t);
            Span::styled(
                ch.to_string(),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            )
        })
        .collect()
}

fn interpolate(low: Color, high: Color, t: f32) -> Color {
    match (low, high) {
        (Color::Rgb(lr, lg, lb), Color::Rgb(hr, hg, hb)) => {
            let lerp = |a: u8, b: u8| -> u8 {
                (f32::from(a) + (f32::from(b) - f32::from(a)) * t)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            Color::Rgb(lerp(lr, hr), lerp(lg, hg), lerp(lb, hb))
        }
        _ => low,
    }
}

fn render_grid(
    panel: &SwarmProgress,
    width: usize,
    max_grid_rows: Option<usize>,
    now_ms: u64,
    palette: &Palette,
) -> Vec<Vec<Span<'static>>> {
    let layout = layout::calculate(width, max_grid_rows, panel.members.len());
    let columns = layout.columns.max(1);
    let rows = layout.rows;
    let mut lines = Vec::new();
    for row in 0..rows {
        let mut spans = Vec::new();
        for col in 0..columns {
            let index = row * columns + col;
            let Some(member) = panel.members.get(index) else {
                continue;
            };
            if col > 0 {
                spans.push(Span::raw(" ".repeat(layout.column_gap)));
            }
            let cell = super::swarm_panel_cells::render_cell(
                member,
                &panel.members,
                layout,
                now_ms,
                palette,
            );
            spans.extend(pad_spans(cell, layout.cell_width));
        }
        lines.push(truncate_spans(spans, width));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel_with_members(count: usize) -> SwarmProgress {
        let mut panel = SwarmProgress::new("call", "Review changed files");
        panel.update_args(&serde_json::json!({
            "description": "Review changed files",
            "prompt_template": "Review {{item}}",
            "items": (1..=count).map(|i| format!("f{i}.ts")).collect::<Vec<_>>(),
        }));
        panel
    }

    fn text(lines: &[Line<'_>]) -> Vec<String> {
        lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect()
    }

    #[test]
    fn renders_orchestrating_prompting_and_pending_layout() {
        let palette = Palette::dark();
        let mut panel = SwarmProgress::new("call", "Review changed files");
        let rendered = text(&render_lines(&panel, 80, None, 0, None, &palette));
        assert!(rendered.iter().any(|l| l.contains("Orchestrating…")));
        assert!(rendered.iter().any(|l| l == " "));

        panel.update_args(&serde_json::json!({
            "description": "Review changed files",
            "items": ["src/a.ts", "src/b.ts"]
        }));
        let rendered = text(&render_lines(&panel, 80, None, 0, None, &palette));
        assert!(
            rendered.iter().any(|l| l.contains("001 src/a.ts")),
            "{rendered:?}"
        );
        assert!(
            rendered.iter().any(|l| l.contains("002 src/b.ts")),
            "{rendered:?}"
        );

        let mut prompting = SwarmProgress::new("call", "Review changed files");
        prompting.update_args(&serde_json::json!({
            "description": "Review changed files",
            "prompt_template": "Review the changed TypeScript files carefully"
        }));
        let rendered = text(&render_lines(&prompting, 80, None, 0, None, &palette));
        let prompt_line = rendered
            .iter()
            .find(|l| l.contains("Prompting…"))
            .expect("prompting line");
        assert!(prompt_line.contains("Review the changed"), "{prompt_line}");
        assert!(prompt_line.find("Review the changed").unwrap() > 0);
    }

    #[test]
    fn compact_grid_fits_height_and_hides_text() {
        let palette = Palette::dark();
        let mut panel = panel_with_members(30);
        panel.mark_input_complete();
        for index in 1..=30 {
            panel.mark_started_at(index, 0);
        }
        let rendered = text(&render_lines(&panel, 102, Some(5), 0, None, &palette));
        let grid_lines: Vec<&String> = rendered
            .iter()
            .filter(|l| l.contains('[') && l.contains(']'))
            .collect();
        assert_eq!(grid_lines.len(), 5, "{rendered:#?}");
        let row = grid_lines[0];
        assert!(row.contains("001 [") && row.contains("006 ["), "{row}");
        assert!(!row.contains("Running"), "{row}");
        for line in &rendered {
            assert!(
                crate::markdown::display_width(line) <= 101,
                "line exceeds right gap: {line:?}"
            );
        }
    }

    #[test]
    fn activity_spinner_moves_into_status_line_and_placeholder_after_end() {
        let palette = Palette::dark();
        let mut panel = panel_with_members(1);
        panel.mark_input_complete();
        panel.mark_started_at(1, 0);
        let rendered = text(&render_lines(&panel, 80, None, 0, Some("🌗"), &palette));
        let status = rendered
            .iter()
            .find(|l| l.contains("Working…"))
            .expect("status line");
        assert!(status.starts_with(" 🌗 Working…"), "{status:?}");
        panel.mark_tool_call_ended();
        let rendered = text(&render_lines(&panel, 80, None, 0, Some("🌘"), &palette));
        let status = rendered
            .iter()
            .find(|l| l.contains("Working…"))
            .expect("status line");
        assert!(status.starts_with("    Working…"), "{status:?}");
        assert!(!status.contains('🌘'));
    }

    #[test]
    fn strips_nested_swarm_failure_prefixes_and_keeps_three_dot_line_clips() {
        let palette = Palette::dark();
        let mut panel = panel_with_members(1);
        panel.mark_input_complete();
        let output = [
            "<agent_swarm_result>",
            "<summary>failed: 1</summary>",
            "<subagent index=\"1\" outcome=\"failed\">agent_swarm: failed",
            "description: Nested review",
            "",
            "[agent 1]",
            "status: failed",
            "",
            "subagent error: [provider.rate_limit] 429 request reached user+model max RPM.</subagent>",
            "</agent_swarm_result>",
        ]
        .join("\n");
        assert!(panel.apply_result_at(&output, 0));
        let rendered = text(&render_lines(&panel, 120, None, 0, None, &palette));
        let joined = rendered.join("\n");
        assert!(joined.contains("✗ [provider.rate_limit] 429"), "{joined}");
        assert!(!joined.contains("agent_swarm:"), "{joined}");
        // A narrow header clips with the old default `...`, not a one-cell ellipsis.
        let narrow = text(&render_lines(&panel, 30, None, 0, None, &palette));
        assert!(narrow[1].contains("..."), "{narrow:?}");
    }

    #[test]
    fn status_labels_and_pip_bar_match_phase_status() {
        let palette = Palette::dark();
        let mut panel = panel_with_members(2);
        panel.mark_input_complete();
        panel.mark_started_at(1, 0);
        panel.record_tool_call_at(1, "c1", 0);
        panel.mark_completed_at(1, Some("Imports are stable"), 0);
        panel.mark_failed_at(2, Some("Agent timed out"), 0);
        panel.mark_tool_call_ended();
        let rendered = text(&render_lines(&panel, 80, None, 0, None, &palette));
        assert!(
            rendered.iter().any(|l| l.starts_with("  ✓ Completed.")),
            "{rendered:#?}"
        );
        let cells = rendered.iter().find(|l| l.contains("001 [")).unwrap();
        assert!(cells.contains("✓ Imports are stable"), "{cells}");
        assert!(cells.contains("✗ Agent timed out"), "{cells}");

        let mut panel = panel_with_members(1);
        panel.mark_input_complete();
        panel.mark_cancelled_at(1, 0);
        let rendered = text(&render_lines(&panel, 80, None, 0, None, &palette));
        let cells = rendered.iter().find(|l| l.contains("001 ")).unwrap();
        assert!(cells.contains("⊘ Cancelled."), "{cells}");
        assert!(!cells.contains('['), "{cells}");

        let mut panel = panel_with_members(1);
        panel.mark_input_complete();
        panel.mark_started_at(1, 0);
        panel.members[0].agent_id = Some("agent-1".into());
        panel.append_agent_delta("agent-1", "Inspecting src/a.ts", 0);
        panel.mark_cancelled_at(1, 0);
        let rendered = text(&render_lines(&panel, 80, None, 0, None, &palette));
        let cells = rendered.iter().find(|l| l.contains("001 [")).unwrap();
        assert!(cells.contains("⊘ Inspecting src/a.ts"), "{cells}");
        assert!(!cells.contains("⊘ Aborted."), "{cells}");
    }
}
