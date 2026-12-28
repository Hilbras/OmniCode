//! Box-drawn Markdown table rendering (old `renderTable` parity):
//! natural column widths, min word width cap 30, proportional shrink with
//! leftover distribution, wrapped cell lines, header bold, separator between
//! every row, 3n+1 border overhead, raw-markdown fallback when too narrow.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::markdown::render::display_width;
use crate::markdown::style_text::{merge, parse_runs, wrap_runs};
use crate::theme::Palette;

const MAX_UNBROKEN_WORD_WIDTH: usize = 30;

pub(super) fn render_table(
    headers: &[String],
    rows: &[Vec<String>],
    raw: &str,
    width: usize,
    palette: &Palette,
    base: Style,
) -> Vec<Line<'static>> {
    let cols = headers.len();
    if cols == 0 {
        return Vec::new();
    }
    let border_overhead = 3 * cols + 1;
    let available_for_cells = width as isize - border_overhead as isize;
    if available_for_cells < cols as isize {
        // Too narrow: fall back to the raw markdown wrapped to the width.
        let runs = vec![crate::markdown::style_text::StyledText::new(
            raw.to_string(),
            base,
        )];
        return wrap_runs(&runs, width.max(1), "", "");
    }
    let available_for_cells = available_for_cells as usize;

    // Render each cell once to styled runs so width math sees visible text.
    let header_runs: Vec<Vec<crate::markdown::style_text::StyledText>> = headers
        .iter()
        .map(|h| parse_runs(h, palette, base))
        .collect();
    let row_runs: Vec<Vec<Vec<crate::markdown::style_text::StyledText>>> = rows
        .iter()
        .map(|row| {
            (0..cols)
                .map(|i| {
                    let cell = row.get(i).map(String::as_str).unwrap_or("");
                    parse_runs(cell, palette, base)
                })
                .collect()
        })
        .collect();

    let mut natural_widths: Vec<usize> = header_runs
        .iter()
        .map(|r| display_width(&runs_text(r)))
        .collect();
    let mut min_word_widths: Vec<usize> = header_runs
        .iter()
        .map(|r| longest_word_width(&runs_text(r)))
        .collect();
    for row in &row_runs {
        for (i, cell) in row.iter().enumerate() {
            if i >= cols {
                break;
            }
            let text = runs_text(cell);
            natural_widths[i] = natural_widths[i].max(display_width(&text));
            min_word_widths[i] = min_word_widths[i].max(longest_word_width(&text));
        }
    }

    let mut min_column_widths = min_word_widths.clone();
    let mut min_cells_width: usize = min_column_widths.iter().sum();
    if min_cells_width > available_for_cells {
        min_column_widths = vec![1; cols];
        if available_for_cells > cols {
            let remaining = available_for_cells - cols;
            let total_weight: usize = min_word_widths.iter().map(|w| w.saturating_sub(1)).sum();
            let growth: Vec<usize> = min_word_widths
                .iter()
                .map(|w| {
                    let weight = w.saturating_sub(1);
                    (weight * remaining).checked_div(total_weight).unwrap_or(0)
                })
                .collect();
            for (i, g) in growth.iter().enumerate() {
                min_column_widths[i] += *g;
            }
            let allocated: usize = growth.iter().sum();
            let mut leftover = remaining - allocated;
            let mut i = 0usize;
            while leftover > 0 && i < cols {
                min_column_widths[i] += 1;
                leftover -= 1;
                i += 1;
            }
            min_cells_width = min_column_widths.iter().sum();
        } else {
            min_cells_width = min_column_widths.iter().sum();
        }
    }

    let total_natural: usize = natural_widths.iter().sum::<usize>() + border_overhead;
    let column_widths: Vec<usize> = if total_natural <= width {
        natural_widths
            .iter()
            .enumerate()
            .map(|(i, w)| (*w).max(min_column_widths[i]))
            .collect()
    } else {
        let total_grow_potential: usize = natural_widths
            .iter()
            .enumerate()
            .map(|(i, w)| w.saturating_sub(min_column_widths[i]))
            .sum();
        let extra_width = available_for_cells.saturating_sub(min_cells_width);
        let mut widths: Vec<usize> = min_column_widths
            .iter()
            .enumerate()
            .map(|(i, min_w)| {
                let natural = natural_widths[i];
                let delta = natural.saturating_sub(*min_w);
                let grow = if total_grow_potential > 0 {
                    (delta as u128 * extra_width as u128 / total_grow_potential as u128) as usize
                } else {
                    0
                };
                min_w + grow
            })
            .collect();
        let allocated: usize = widths.iter().sum();
        let mut remaining = available_for_cells.saturating_sub(allocated);
        while remaining > 0 {
            let mut grew = false;
            for i in 0..cols {
                if remaining == 0 {
                    break;
                }
                if widths[i] < natural_widths[i] {
                    widths[i] += 1;
                    remaining -= 1;
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        widths
    };

    let border_style = Style::default().fg(palette.text);
    let bold = merge(base, Style::default().add_modifier(Modifier::BOLD));
    let mut out: Vec<Line<'static>> = Vec::new();
    out.push(border_line(&column_widths, "┌", "┬", "┐", border_style));
    // Header (bold), possibly wrapped over several lines.
    let header_cells: Vec<Vec<Line<'static>>> = header_runs
        .iter()
        .enumerate()
        .map(|(i, runs)| wrap_cell(runs, column_widths[i], bold))
        .collect();
    let header_lines = header_cells.iter().map(Vec::len).max().unwrap_or(1);
    for line_idx in 0..header_lines {
        out.push(cell_row(
            &header_cells,
            line_idx,
            &column_widths,
            border_style,
        ));
    }
    let separator = border_line(&column_widths, "├", "┼", "┤", border_style);
    out.push(separator.clone());
    for (row_idx, row) in row_runs.iter().enumerate() {
        let cells: Vec<Vec<Line<'static>>> = row
            .iter()
            .enumerate()
            .map(|(i, runs)| wrap_cell(runs, column_widths[i], base))
            .collect();
        let row_lines = cells.iter().map(Vec::len).max().unwrap_or(1);
        for line_idx in 0..row_lines {
            out.push(cell_row(&cells, line_idx, &column_widths, border_style));
        }
        if row_idx + 1 < rows.len() {
            out.push(separator.clone());
        }
    }
    out.push(border_line(&column_widths, "└", "┴", "┘", border_style));
    out
}

fn runs_text(runs: &[crate::markdown::style_text::StyledText]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

fn longest_word_width(text: &str) -> usize {
    let longest = text
        .split_whitespace()
        .map(display_width)
        .max()
        .unwrap_or(0);
    longest.clamp(1, MAX_UNBROKEN_WORD_WIDTH)
}

fn border_line(
    widths: &[usize],
    left: &str,
    mid: &str,
    right: &str,
    style: Style,
) -> Line<'static> {
    let cells: Vec<String> = widths.iter().map(|w| "─".repeat(*w)).collect();
    Line::from(Span::styled(
        format!("{left}─{}─{right}", cells.join(&format!("─{mid}─"))),
        style,
    ))
}

/// Wrap a cell to `col_width` with no prefix. Empty cell → one empty line.
fn wrap_cell(
    runs: &[crate::markdown::style_text::StyledText],
    col_width: usize,
    _base: Style,
) -> Vec<Line<'static>> {
    if runs.iter().all(|r| r.text.is_empty()) {
        return vec![Line::from("")];
    }
    wrap_runs(runs, col_width.max(1), "", "")
}

/// One physical row line: `│ cell │ cell │` with padding.
fn cell_row(
    cells: &[Vec<Line<'static>>],
    line_idx: usize,
    widths: &[usize],
    border_style: Style,
) -> Line<'static> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    for (i, cell_lines) in cells.iter().enumerate() {
        let sep = if i == 0 { "│ " } else { " │ " };
        spans.push(Span::styled(sep.to_string(), border_style));
        let content_w = widths[i];
        if let Some(line) = cell_lines.get(line_idx) {
            for span in &line.spans {
                spans.push(span.clone());
            }
            let used = line
                .spans
                .iter()
                .map(|s| display_width(&s.content))
                .sum::<usize>();
            if content_w > used {
                spans.push(Span::raw(" ".repeat(content_w - used)));
            }
        } else {
            spans.push(Span::raw(" ".repeat(content_w)));
        }
    }
    spans.push(Span::styled(" │".to_string(), border_style));
    Line::from(spans)
}
