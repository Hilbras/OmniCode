//! Old `calculateAgentSwarmGridLayout` port: text grid (preferred 30-cell
//! cells, 2-cell gap) or compact bar-only grid when height/width cannot fit
//! text; fixed 3+ digit member ids.

pub(super) const TEXT_CELL_PREFERRED_WIDTH: usize = 30;
pub(super) const CELL_GAP: usize = 2;
pub(super) const TEXT_BRAILLE_BAR_MIN_WIDTH: usize = 6;
pub(super) const BRAILLE_BAR_MAX_WIDTH: usize = 8;
pub(super) const PHASE_LABEL_WIDTH: usize = "Completed".len();
pub(super) const MIN_LABEL_WIDTH: usize = PHASE_LABEL_WIDTH;
pub(super) const COMPACT_TERMINAL_MARK_WIDTH: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct GridLayout {
    pub(super) render_text: bool,
    pub(super) bar_cells: usize,
    pub(super) columns: usize,
    pub(super) rows: usize,
    pub(super) cell_width: usize,
    pub(super) column_gap: usize,
}

pub(super) fn calculate(width: usize, max_rows: Option<usize>, count: usize) -> GridLayout {
    if count == 0 {
        return GridLayout {
            render_text: true,
            bar_cells: 1,
            columns: 0,
            rows: 0,
            cell_width: 0,
            column_gap: 0,
        };
    }
    let id_width = id_width(count);
    let gap = CELL_GAP;
    let text_columns = columns_for_cell_width(width, count, TEXT_CELL_PREFERRED_WIDTH, gap);
    let text_rows = rows_for_columns(count, text_columns);
    let text_cell_width = cell_width(width, text_columns, gap);
    let text_fits = max_rows.is_none_or(|height| text_rows <= height);
    if text_fits && text_cell_width >= min_text_cell_width(id_width) {
        return text_layout(text_columns, text_rows, text_cell_width, gap, id_width);
    }
    if let Some(height) = max_rows
        && height > 0
    {
        let target_columns = count.min(count.div_ceil(height)).max(1);
        let target_width = cell_width(width, target_columns, gap);
        let target_rows = rows_for_columns(count, target_columns);
        if target_rows <= height && target_width >= min_text_cell_width(id_width) {
            return text_layout(target_columns, target_rows, target_width, gap, id_width);
        }
    }
    let max_compact_columns =
        columns_for_cell_width(width, count, compact_cell_width(id_width, 1), gap);
    let target_compact = match max_rows {
        Some(height) if height > 0 => count.min(count.div_ceil(height)).max(1),
        _ => max_compact_columns,
    };
    let compact_columns = target_compact.clamp(1, max_compact_columns.max(1));
    let budget = cell_width(width, compact_columns, gap);
    let bar_cells = budget
        .saturating_sub(compact_fixed_width(id_width))
        .saturating_sub(COMPACT_TERMINAL_MARK_WIDTH)
        .max(1);
    GridLayout {
        render_text: false,
        bar_cells,
        columns: compact_columns,
        rows: rows_for_columns(count, compact_columns),
        cell_width: compact_cell_width(id_width, bar_cells),
        column_gap: gap,
    }
}

fn text_layout(
    columns: usize,
    rows: usize,
    width: usize,
    gap: usize,
    id_width: usize,
) -> GridLayout {
    let fixed = id_width + 1 + 2 + 1 + MIN_LABEL_WIDTH;
    let available = width.saturating_sub(fixed);
    let bar_cells = if available >= TEXT_BRAILLE_BAR_MIN_WIDTH {
        available.min(BRAILLE_BAR_MAX_WIDTH)
    } else {
        TEXT_BRAILLE_BAR_MIN_WIDTH
    };
    GridLayout {
        render_text: true,
        bar_cells,
        columns,
        rows,
        cell_width: width,
        column_gap: gap,
    }
}

pub(super) fn id_width(count: usize) -> usize {
    let digits = count.max(1).to_string().len();
    digits.max(3)
}

fn columns_for_cell_width(width: usize, count: usize, preferred: usize, gap: usize) -> usize {
    if count <= 1 {
        return count;
    }
    let columns = (width + gap) / (preferred.max(1) + gap);
    columns.clamp(1, count)
}

fn rows_for_columns(count: usize, columns: usize) -> usize {
    if count == 0 {
        0
    } else {
        count.div_ceil(columns.max(1))
    }
}

fn cell_width(width: usize, columns: usize, gap: usize) -> usize {
    if columns == 0 {
        return 0;
    }
    let gaps = gap.saturating_mul(columns.saturating_sub(1));
    width.saturating_sub(gaps).div_euclid(columns).max(1)
}

fn min_text_cell_width(id_width: usize) -> usize {
    id_width + TEXT_BRAILLE_BAR_MIN_WIDTH + 4 + MIN_LABEL_WIDTH
}

fn compact_fixed_width(id_width: usize) -> usize {
    id_width + 1 + 2
}

pub(super) fn compact_cell_width(id_width: usize, bar_cells: usize) -> usize {
    compact_fixed_width(id_width) + bar_cells.max(1) + COMPACT_TERMINAL_MARK_WIDTH
}

/// Old `agentSwarmGridHeightForTerminalRows`: terminal rows minus rows after
/// the panel and the six non-grid lines (blanks/header/status).
pub fn grid_height_for_terminal_rows(rows: usize, following_rows: usize) -> usize {
    rows.saturating_sub(following_rows).saturating_sub(6)
}
