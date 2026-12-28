//! `ExitPlanMode` plan box (old `PlanBoxComponent`): the submitted plan in a
//! bordered Markdown box titled ` plan: <basename> · <status> `.

use std::path::Path;

use ratatui::text::{Line, Span};

use crate::theme::Palette;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanBox {
    pub plan: String,
    pub path: Option<String>,
    pub status: Option<String>,
}

impl PlanBox {
    pub fn new(plan: impl Into<String>, path: Option<String>, status: Option<String>) -> Self {
        Self {
            plan: plan.into(),
            path,
            status,
        }
    }
}

/// Parse the approved plan + path out of an `ExitPlanMode` tool result
/// (`Plan saved to: <path>\n\n## Approved Plan:\n<content>`).
pub fn parse_exit_plan_output(output: &str) -> Option<PlanBox> {
    let marker = "## Approved Plan:";
    let start = output.find(marker)?;
    let plan = output[start + marker.len()..]
        .trim_start_matches(['\r', '\n'])
        .trim()
        .to_string();
    if plan.is_empty() {
        return None;
    }
    let path = output
        .lines()
        .find_map(|line| line.trim().strip_prefix("Plan saved to:"))
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string);
    let status = output
        .lines()
        .find_map(|line| line.trim().strip_prefix("Plan status:"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Some(PlanBox::new(plan, path, status))
}

/// Render the plan box at `width` (the transcript gutter is added by the
/// caller's normal line pipeline; old component adds its own 2-space margin).
pub fn render_plan_box(plan: &PlanBox, width: usize, palette: &Palette) -> Vec<Line<'static>> {
    if width < 10 {
        return crate::markdown::render_markdown(&plan.plan, width.max(1), palette);
    }
    let indent = "  ";
    let horz_len = width.saturating_sub(indent.len() + 2).max(2);
    let content_width = horz_len.saturating_sub(2).max(1);
    let border = palette.fg(palette.primary);
    let title = box_title(plan, horz_len, palette);
    let title_width: usize = title
        .iter()
        .map(|s| crate::markdown::display_width(&s.content))
        .sum();
    let trailing = horz_len.saturating_sub(1 + title_width);
    let mut top_spans = vec![Span::raw(indent), Span::styled("┌─", border)];
    top_spans.extend(title);
    top_spans.push(Span::styled("─".repeat(trailing), border));
    top_spans.push(Span::styled("┐", border));

    let mut lines = vec![Line::from(""), Line::from(top_spans)];
    for row in crate::markdown::render_markdown(&plan.plan, content_width, palette) {
        let row_width: usize = row
            .spans
            .iter()
            .map(|s| crate::markdown::display_width(&s.content))
            .sum();
        let pad = content_width.saturating_sub(row_width);
        let mut spans = vec![Span::raw(indent), Span::styled("│", border), Span::raw(" ")];
        spans.extend(row.spans);
        spans.push(Span::raw(" ".repeat(pad + 1)));
        spans.push(Span::styled("│", border));
        lines.push(Line::from(spans));
    }
    lines.push(Line::from(vec![
        Span::raw(indent),
        Span::styled("└", border),
        Span::styled("─".repeat(horz_len), border),
        Span::styled("┘", border),
    ]));
    lines
}

fn box_title(plan: &PlanBox, horz_len: usize, palette: &Palette) -> Vec<Span<'static>> {
    let status_suffix = plan
        .status
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|s| format!(" · {s}"))
        .unwrap_or_default();
    let fallback = format!(" plan{status_suffix} ");
    let budget = horz_len.saturating_sub(1).max(1);
    if crate::markdown::display_width(&fallback) <= budget {
        let spans = vec![Span::styled(fallback, palette.bold(palette.primary))];
        let basename = plan
            .path
            .as_deref()
            .filter(|p| !p.is_empty())
            .and_then(|p| Path::new(p).file_name())
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty());
        if let Some(basename) = basename {
            let mut spans = vec![
                Span::raw(" "),
                Span::styled("plan: ", palette.fg(palette.primary)),
                Span::styled(basename.to_string(), palette.bold(palette.text_strong)),
            ];
            if let Some(status) = plan.status.as_deref().filter(|s| !s.is_empty()) {
                let color = if status.eq_ignore_ascii_case("rejected") {
                    palette.error
                } else {
                    palette.success
                };
                spans.push(Span::raw(" · "));
                spans.push(Span::styled(status.to_string(), palette.fg(color)));
            }
            spans.push(Span::raw(" "));
            if spans
                .iter()
                .map(|s| crate::markdown::display_width(&s.content))
                .sum::<usize>()
                <= budget
            {
                return spans;
            }
        }
        spans
    } else {
        vec![Span::styled(" plan ", palette.bold(palette.primary))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_approved_plan_and_path() {
        let out = "Plan mode deactivated.\nPlan saved to: /tmp/s/plan.md\n\n## Approved Plan:\n# Plan\n\n- do it\n";
        let parsed = parse_exit_plan_output(out).unwrap();
        assert_eq!(parsed.path.as_deref(), Some("/tmp/s/plan.md"));
        assert!(parsed.plan.starts_with("# Plan"));
        assert!(parse_exit_plan_output("no plan").is_none());
    }

    #[test]
    fn renders_bordered_markdown_box() {
        let plan = PlanBox::new(
            "# Plan\n\n- step one",
            Some("/home/x/plan.md".into()),
            Some("approved".into()),
        );
        let palette = Palette::dark();
        let lines = render_plan_box(&plan, 70, &palette);
        let text: String = lines
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("plan: plan.md"), "{text}");
        assert!(text.contains("┌─"), "{text}");
        assert!(text.contains("└"), "{text}");
        assert!(text.contains("Plan"), "{text}");
        assert!(text.contains("step one"), "{text}");
    }
}
