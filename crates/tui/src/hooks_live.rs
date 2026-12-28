//! TUI host-side hook triggers: `SessionHeartbeat` timer (spec 0024a).

use crate::app::App;

/// Fire `SessionHeartbeat` every 60 s while a session is live (only when a
/// `SessionHeartbeat` hook rule is configured).
pub(crate) fn tick_session_heartbeat(app: &mut App, now_ms: u64) {
    if app.next_heartbeat_ms == 0 {
        app.next_heartbeat_ms = now_ms.saturating_add(60_000);
        return;
    }
    if now_ms < app.next_heartbeat_ms {
        return;
    }
    app.next_heartbeat_ms = now_ms.saturating_add(60_000);
    let Some(session_id) = app.state.session_id.clone() else {
        return;
    };
    let title = app
        .state
        .store()
        .and_then(|store| store.open_session(&session_id).ok())
        .map(|meta| meta.title)
        .unwrap_or_default();
    let uptime_ms = now_ms.saturating_sub(app.started_at.elapsed().as_millis() as u64);
    omnicode_sdk::hooks_runtime::session_heartbeat(
        &app.state.home,
        &app.state.config,
        &app.state.work_dir,
        &session_id,
        &title,
        uptime_ms,
    );
}
