//! `/tasks` page rendering (browser list, detail/preview panes and viewer).

use ratatui::text::{Line, Span};

use super::tasks::{TasksPage, is_terminal, status_label, status_style};
use crate::task_rows::{TaskRow, format_elapsed, read_output_tail};
use crate::theme::Palette;

impl TasksPage {
    pub fn lines(&self, width: u16, height: u16, palette: &Palette) -> Vec<Line<'static>> {
        if let Some(viewer) = self.activity.as_ref() {
            return viewer.lines(width, height, palette);
        }
        let w = (width as usize).max(48);
        if let Some((id, output)) = &self.detail {
            let body = output.lines().count().max(1);
            let mut lines = vec![
                frame_top(&format!("Task {id} output"), w, palette),
                Line::from(Span::styled(
                    " Esc/Enter back · preview",
                    palette.fg(palette.text_dim),
                )),
                frame_top("Output", w, palette),
            ];
            for line in output
                .lines()
                .take((height as usize).saturating_sub(5).max(4))
            {
                lines.push(Line::from(Span::styled(
                    format!(" {}", clip(line, w.saturating_sub(2))),
                    palette.fg(palette.text),
                )));
            }
            lines.push(Line::from(Span::styled(
                format!(" {body} lines"),
                palette.fg(palette.text_muted),
            )));
            return lines;
        }
        let visible: Vec<&TaskRow> = self.visible_rows();
        let counts = counts(&visible);
        let mut head_spans = vec![
            Span::styled(" TASK BROWSER ", palette.bold(palette.primary)),
            Span::styled(
                format!(" filter={} ", self.filter.label()),
                palette.fg(palette.text_muted),
            ),
        ];
        if counts.0 > 0 {
            head_spans.push(Span::styled(
                format!(" {} running ", counts.0),
                palette.fg(palette.success),
            ));
        }
        if counts.1 > 0 {
            head_spans.push(Span::styled(
                format!(" {} completed ", counts.1),
                palette.fg(palette.text_dim),
            ));
        }
        if counts.2 > 0 {
            head_spans.push(Span::styled(
                format!(" {} interrupted ", counts.2),
                palette.fg(palette.error),
            ));
        }
        head_spans.push(Span::styled(
            format!(" {} total ", visible.len()),
            palette.fg(palette.text_muted),
        ));
        let mut lines = vec![Line::from(head_spans)];

        // Two-column list + detail/preview frames (old layout); fall back to a
        // single list column when the terminal is narrow.
        let list_w = ((w as f64 * 0.42) as usize)
            .clamp(38, 52)
            .min(w.saturating_sub(26));
        let right_w = w.saturating_sub(list_w);
        let mut list_lines = render_list_frame(
            &visible,
            self.selected,
            self.filter.label(),
            list_w,
            palette,
        );
        let right_lines = render_right_stack(visible.get(self.selected).copied(), right_w, palette);
        let rows = list_lines.len().max(right_lines.len()).max(6);
        list_lines.resize(rows, Line::from(""));
        let mut body: Vec<Line<'static>> = Vec::new();
        for i in 0..rows {
            let left = line_to_string(list_lines.get(i));
            let right = right_lines.get(i).cloned().unwrap_or_default();
            let mut spans = vec![Span::raw(pad_cells(&left, list_w))];
            spans.extend(right.spans);
            body.push(Line::from(spans));
        }
        lines.extend(body);
        lines.push(frame_top(
            &format!("Schedule & Automations ({})", self.schedule.len()),
            w,
            palette,
        ));
        if self.schedule.is_empty() {
            lines.push(Line::from(Span::styled(
                " No scheduled cron jobs or automations.",
                palette.fg(palette.text_muted),
            )));
        } else {
            for row in self.schedule.iter().take(5) {
                let next = row.next.as_deref().unwrap_or("—");
                let stale = if row.stale { " · stale" } else { "" };
                let text = format!(
                    " {:<10} {:<12} {} · {} · {} · next {}{}",
                    row.kind, row.id, row.label, row.detail, row.status, next, stale
                );
                let style = if row.stale {
                    palette.fg(palette.error)
                } else if row.status == "paused" {
                    palette.fg(palette.warning)
                } else {
                    palette.fg(palette.text)
                };
                lines.push(Line::from(Span::styled(
                    clip(&text, w.saturating_sub(1)),
                    style,
                )));
            }
        }
        if let Some(notice) = &self.notice {
            lines.push(Line::from(Span::styled(
                format!(" {notice}"),
                palette.fg(palette.warning),
            )));
        }
        let footer = if let Some(id) = &self.stop_confirm {
            format!(" Stop {id}?  Y confirm  N/esc cancel ")
        } else {
            " ↑↓ select  Enter/O output  S stop  R refresh  Tab filter  Q/Esc cancel ".to_string()
        };
        lines.push(Line::from(Span::styled(
            footer,
            palette.fg(palette.text_muted),
        )));
        lines
    }
}

fn render_list_frame(
    visible: &[&TaskRow],
    selected: usize,
    filter: &str,
    width: usize,
    palette: &Palette,
) -> Vec<Line<'static>> {
    let inner = width.saturating_sub(2);
    let mut lines = vec![frame_top(&format!("Tasks [{filter}]"), width, palette)];
    if visible.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(
                " {}",
                clip(
                    "No background tasks in this session. Tab = show all.",
                    inner.saturating_sub(1)
                )
            ),
            palette.fg(palette.text_muted),
        )));
        return lines;
    }
    for (index, row) in visible.iter().enumerate() {
        let is_sel = index == selected;
        let pointer = if is_sel { "❯ " } else { "  " };
        let status_label = status_label(&row.status);
        let status_style = status_style(&row.status, palette);
        let id_color = if row.kind == "agent" {
            palette.success
        } else if row.kind == "question" {
            palette.warning
        } else {
            palette.accent
        };
        let mut spans = vec![
            Span::styled(
                pointer.to_string(),
                if is_sel {
                    palette.fg(palette.primary)
                } else {
                    palette.fg(palette.text_dim)
                },
            ),
            Span::styled(
                format!("{:<17}", clip(&row.id, 17)),
                if is_sel {
                    palette.bold(id_color)
                } else {
                    palette.fg(id_color)
                },
            ),
            Span::raw(" "),
            Span::styled(status_label, status_style),
            Span::raw(" "),
        ];
        let prefix_w = 2 + 17 + 1 + status_label_len(&row.status) + 1;
        let desc = if !row.description.is_empty() {
            row.description.clone()
        } else if let Some(cmd) = &row.command {
            cmd.clone()
        } else {
            "(no description)".into()
        };
        let room = inner.saturating_sub(prefix_w);
        spans.push(Span::styled(
            clip(&single_line(&desc), room),
            palette.fg(palette.text),
        ));
        lines.push(Line::from(spans));
    }
    lines
}

fn render_right_stack(
    row: Option<&TaskRow>,
    width: usize,
    palette: &Palette,
) -> Vec<Line<'static>> {
    if width < 12 {
        return Vec::new();
    }
    let mut lines = vec![frame_top("Detail", width, palette)];
    let Some(row) = row else {
        lines.push(Line::from(Span::styled(
            " Select a task from the list.",
            palette.fg(palette.text_muted),
        )));
        return lines;
    };
    let field = |name: &str, val: String, palette: &Palette| {
        Line::from(vec![
            Span::styled(format!(" {name:<13}"), palette.fg(palette.text_muted)),
            Span::styled(
                clip(&val, width.saturating_sub(16)),
                palette.fg(palette.text),
            ),
        ])
    };
    lines.push(field("Task ID:", row.id.clone(), palette));
    lines.push(Line::from(vec![
        Span::styled(" Status:      ", palette.fg(palette.text_muted)),
        Span::styled(
            status_label(&row.status).to_string(),
            status_style(&row.status, palette),
        ),
    ]));
    lines.push(field(
        "Description:",
        if row.description.is_empty() {
            "—".into()
        } else {
            single_line(&row.description)
        },
        palette,
    ));
    if row.kind == "process"
        && let Some(command) = &row.command
        && command != &row.description
    {
        lines.push(field("Command:", single_line(command), palette));
    }
    if row.kind == "question" && !row.agent.is_empty() {
        lines.push(field("Agent:", row.agent.clone(), palette));
    }
    if row.owner_turn.is_some() || row.kind == "agent" {
        lines.push(field("Agent:", row.agent.clone(), palette));
    }
    lines.push(field(
        "Time:",
        if is_terminal(&row.status) {
            format!("finished · {}", format_elapsed(row.elapsed_ms))
        } else {
            format!("running · {}", format_elapsed(row.elapsed_ms))
        },
        palette,
    ));
    if let Some(code) = row.exit_code {
        lines.push(field("Exit code:", code.to_string(), palette));
    }
    if let Some(error) = row.error.as_deref().filter(|e| !e.is_empty()) {
        lines.push(field("Reason:", error.to_string(), palette));
    }
    lines.push(frame_top("Preview Output", width, palette));
    let body = row
        .output_path
        .as_deref()
        .and_then(|p| read_output_tail(p, 4096))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "[no output captured]".into());
    let rows: Vec<&str> = body.lines().collect();
    let start = rows.len().saturating_sub(6);
    for line in &rows[start..] {
        lines.push(Line::from(Span::styled(
            format!(" {}", clip(line, width.saturating_sub(2))),
            palette.fg(palette.text_dim),
        )));
    }
    lines
}

fn frame_top(title: &str, width: usize, palette: &Palette) -> Line<'static> {
    let inner = width.saturating_sub(2);
    let title_seg = format!("─ {title} ");
    let title_w = crate::markdown::display_width(&title_seg);
    let dashes = inner.saturating_sub(title_w);
    Line::from(vec![
        Span::styled("┌", palette.fg(palette.primary)),
        Span::styled(title_seg, palette.bold(palette.text_strong)),
        Span::styled("─".repeat(dashes), palette.fg(palette.primary)),
        Span::styled("┐", palette.fg(palette.primary)),
    ])
}

fn counts(visible: &[&TaskRow]) -> (usize, usize, usize) {
    let mut running = 0;
    let mut completed = 0;
    let mut interrupted = 0;
    for row in visible {
        match row.status.as_str() {
            "completed" => completed += 1,
            "failed" | "timed_out" | "killed" | "stopped" => interrupted += 1,
            _ => running += 1,
        }
    }
    (running, completed, interrupted)
}

fn status_label_len(status: &str) -> usize {
    status_label(status).len()
}

fn single_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clip(text: &str, width: usize) -> String {
    if crate::markdown::display_width(text) <= width {
        return text.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + cw + 1 > width {
            break;
        }
        out.push(ch);
        used += cw;
    }
    out.push('…');
    out
}

fn pad_cells(text: &str, width: usize) -> String {
    let clipped = clip(text, width);
    let used = crate::markdown::display_width(&clipped);
    format!("{clipped}{}", " ".repeat(width.saturating_sub(used)))
}

fn line_to_string(line: Option<&Line>) -> String {
    line.map(|l| {
        l.spans
            .iter()
            .map(|s| s.content.as_ref())
            .collect::<String>()
    })
    .unwrap_or_default()
}
