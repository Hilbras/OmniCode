//! Debug views (spec 0025e R53): raw store and runtime facts for the
//! inspector, gated behind `[daemon].debug` / `OMNICODE_DAEMON_DEBUG=1` and
//! admin-only even then. Everything here is read-only.

use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::error::{ApiError, ApiErrorCode};
use crate::state::DaemonState;

/// `403 debug_disabled` unless the flag or environment enables debug routes.
/// The layered config is re-read per call, so `PUT /api/v1/config` with
/// `{"daemon":{"debug":true}}` takes effect without a restart.
pub fn require_enabled(state: &DaemonState) -> Result<(), ApiError> {
    let env_on = std::env::var("OMNICODE_DAEMON_DEBUG")
        .map(|value| value == "1" || value.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let config_on = state.config.debug
        || crate::service::settings::load_config(&state.home)
            .map(|layered| layered.effective.daemon.debug)
            .unwrap_or(false);
    if config_on || env_on {
        return Ok(());
    }
    Err(ApiError::new(
        ApiErrorCode::DebugDisabled,
        "debug routes are disabled; set [daemon].debug = true or OMNICODE_DAEMON_DEBUG=1",
    ))
}

/// Subsystem facts: paths, counts, addresses and feed/broker state.
pub fn subsystems(state: &Arc<DaemonState>) -> Value {
    let sessions = state.sessions.list_sessions(true).unwrap_or_default();
    let active = sessions
        .iter()
        .filter(|session| session["archived"] == false)
        .count();
    json!({
        "home": state.home.display().to_string(),
        "http_addr": state.http_addr.to_string(),
        "socket_path": state.socket_path.as_ref().map(|path| path.display().to_string()),
        "started_at_ms": state.started_at_ms,
        "feed_encoded": state.sessions.feed().encoded(),
        "sessions": { "total": sessions.len(), "active": active },
        "config": {
            "debug": state.config.debug,
            "max_body_bytes": state.max_body_bytes,
            "rate_limit_per_second": state.config.rate_limit_per_second,
            "rate_limit_burst": state.config.rate_limit_burst,
        },
    })
}

/// Recent events of one session straight from its wire log.
pub fn events(state: &DaemonState, session_id: &str, limit: usize) -> Result<Value, ApiError> {
    let runtime = state.sessions.runtime(session_id)?;
    let log = runtime
        .handle
        .log_after(0, false)
        .map_err(crate::service::map_sdk_error)?;
    let mut events: Vec<Value> = log
        .replay
        .iter()
        .filter_map(|event| serde_json::to_value(event).ok())
        .collect();
    if events.len() > limit {
        events.drain(..events.len() - limit);
    }
    Ok(json!({
        "session_id": session_id,
        "watermark": log.watermark,
        "total": log.replay.len(),
        "events": events,
    }))
}

/// Transcript rows of one session (the last `limit` entries).
pub fn transcript(state: &DaemonState, session_id: &str, limit: usize) -> Result<Value, ApiError> {
    let runtime = state.sessions.runtime(session_id)?;
    let events = runtime
        .handle
        .events_after(0, &omnicode_sdk::EventFilter::all())
        .map_err(crate::service::map_sdk_error)?;
    let mut entries: Vec<crate::view_models::TranscriptEntry> = events
        .iter()
        .filter_map(crate::routes::messages::transcript_entry)
        .collect();
    if entries.len() > limit {
        entries.drain(..entries.len() - limit);
    }
    Ok(json!({ "session_id": session_id, "entries": entries }))
}

/// Pending approvals/questions and the broker's connection count.
pub fn interactions(state: &DaemonState) -> Value {
    let broker = state.sessions.broker();
    json!({
        "approvals": broker.pending_approvals(),
        "questions": broker.pending_questions(),
        "connections": broker.connection_count(),
    })
}

/// Resolved model metadata for one provider/model pair.
pub fn model(
    state: &DaemonState,
    config: &omnicode_config::Config,
    provider: &str,
    model: &str,
) -> Result<Value, ApiError> {
    let info = omnicode_sdk::model_metadata::resolve_for(config, &state.home, provider, model);
    Ok(json!({
        "provider": provider,
        "model": model,
        "id": info.id,
        "display_name": info.display_name,
        "context_window": info.context_window,
        "max_output": info.max_output,
        "capabilities": {
            "image_in": info.capabilities.image_in,
            "video_in": info.capabilities.video_in,
        },
        "thinking": info.thinking,
        "reasoning_key": info.reasoning_key,
        "adaptive_thinking": info.adaptive_thinking,
        "thinking_effort": info.thinking_effort,
    }))
}

/// Paths the daemon writes to, for an inspector.
pub fn paths(home: &Path) -> Value {
    json!({
        "config": home.join("config.toml").display().to_string(),
        "mcp": home.join("mcp.json").display().to_string(),
        "uploads": home.join("uploads").display().to_string(),
        "gui_state": home.join("gui").join("state.json").display().to_string(),
        "oauth": home.join("oauth").join("mcp.json").display().to_string(),
        "sessions": home.join("sessions").display().to_string(),
        "blobs": home.join("blobs").display().to_string(),
    })
}
