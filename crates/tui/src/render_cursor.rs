//! Editor cursor placement mirroring the panel layout in `render`.

use crate::app::App;

/// Cursor (x, y) in the editor when no page or approval panel is open.
pub fn editor_cursor(app: &App, width: u16, height: u16) -> Option<(u16, u16)> {
    if app.page.is_some()
        || app.pending_approval.is_some()
        || app.pending_question.is_some()
        || app.pending_loop_confirm.is_some()
    {
        return None;
    }
    let footer_len = 2usize;
    let band_w = (width as usize).saturating_sub(2).max(4);
    let queue_len = app.queue_lines(band_w, &app.palette).len();
    let todo_len = app.todo_lines(band_w, &app.palette).len();
    let notify_len = app.notify_panel.lines(band_w, &app.palette).len();
    let btw_len = app
        .btw_panel
        .as_ref()
        .map(|panel| {
            let rows = (height as usize / 3).saturating_sub(1).max(2);
            panel.lines(band_w, rows, &app.palette).len()
        })
        .unwrap_or(0);
    let band_len = crate::chrome::editor_lines_with_mode(
        &app.draft,
        app.cursor,
        band_w,
        &app.palette,
        &app.slash_matches,
        app.completion_selected,
        crate::chrome::EditorMode {
            bash: app.state.shell_mode,
            plan: app.state.plan_mode,
        },
    )
    .len();
    let fixed = todo_len + notify_len + btw_len + queue_len + band_len + footer_len;
    let band_top = (height as usize)
        .saturating_sub(fixed)
        .saturating_add(todo_len)
        .saturating_add(notify_len)
        .saturating_add(btw_len)
        .saturating_add(queue_len);
    let chars = app.draft.chars().count();
    let cursor = app.cursor.min(chars);
    let (x, y) = crate::chrome::editor_cursor(cursor, chars, band_w, band_top);
    Some((x + 1, y))
}
