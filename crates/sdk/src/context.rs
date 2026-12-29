//! Context-window controls (spec 0023e): `NewContextWindow` request handling
//! — run a full compaction at turn end with the caller's instruction so the
//! next request starts a fresh context segment from its summary and state.

use std::path::Path;

use omnicode_config::Config;

use crate::compaction::{CompactOptions, compact_session_with};
use crate::errors::{SdkError, SdkResult};
use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// Compaction source recorded for `NewContextWindow` fresh windows.
pub const NEW_CONTEXT_WINDOW_SOURCE: &str = "new_context_window";

/// Last `new_context_window_requested` instruction from one turn's events.
pub fn requested_instruction(events: &[omnicode_agent::AgentEvent]) -> Option<Option<String>> {
    let event = events
        .iter()
        .rev()
        .find(|event| event.kind == "new_context_window_requested")?;
    let instruction = event
        .payload
        .get("instruction")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string);
    Some(instruction)
}

/// Run the end-of-turn fresh-window compaction for a queued request.
///
/// The compaction pipeline produces a structured summary plus live state
/// (todos, goal reminder, recovery footer) and records the durable lifecycle
/// events; `history_from_events` then rebuilds the next request from that
/// summary instead of the pre-switch messages.
pub fn apply_new_context_window(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    instruction: Option<&str>,
) -> SdkResult<Option<SdkEvent>> {
    let events = handle.events()?;
    if crate::runtime_history::history_from_events(&events).is_empty() {
        return Err(SdkError::runtime(
            "No messages to compact in current history.",
        ));
    }
    let touched = crate::compaction_runtime::touched_files_from_events(&events);
    let subagents = crate::compaction_env::subagent_snapshot_from_events(&events);
    let extra_footer_sections =
        crate::compaction_env::build_recovery_sections(cwd, &touched, &subagents);
    let alias = handle
        .model_override()
        .unwrap_or_else(|| config.model.model.clone());
    let window = crate::compaction_runtime::window_tokens(config, handle.home(), &alias);
    let overhead_tokens = crate::compaction_env::request_overhead(handle, cwd, false);
    let options = CompactOptions {
        instruction,
        window_tokens: window,
        extra_footer_sections,
        journal_path: Some(crate::compaction_env::journal_path(handle)),
        source: NEW_CONTEXT_WINDOW_SOURCE,
        overhead_tokens,
        aggressive: false,
        keep_recent_exchanges: None,
    };
    let applied = compact_session_with(handle, config, options)?;
    Ok(Some(applied))
}
