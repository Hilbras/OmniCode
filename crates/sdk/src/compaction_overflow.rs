//! Overflow-triggered compaction (spec 0045b): one provider-proven context
//! overflow before durable output triggers a single compaction and retry; a
//! second overflow in the same turn is terminal.

use std::path::Path;

use omnicode_config::Config;

use crate::compaction::{CompactOptions, compact_session_with};
use crate::compaction_env::{build_recovery_sections, journal_path};
use crate::compaction_runtime::{touched_files_from_events, turn_error_message};
use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// True when a failed turn result had no durable model/tool output yet.
fn failed_before_durable_output(result: &omnicode_agent::TurnResult) -> bool {
    result.outcome == omnicode_agent::TurnOutcome::Failed
        && !result.events.iter().any(|event| {
            matches!(
                event.kind.as_str(),
                "assistant_message" | "tool_call" | "tool_result"
            )
        })
}

/// If `result` is a pre-output provider context-overflow failure, run one
/// overflow compaction and return its lifecycle events so the caller can retry.
pub(crate) fn overflow_retry(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    window_tokens: u64,
    result: &omnicode_agent::TurnResult,
) -> Option<Vec<SdkEvent>> {
    if !failed_before_durable_output(result) {
        return None;
    }
    let error = turn_error_message(result)?;
    if !crate::compaction_thresholds::is_context_overflow_error(error) {
        return None;
    }
    let events = handle.events().unwrap_or_default();
    let before_seq = events.last().map(|e| e.seq).unwrap_or(0);
    let touched = touched_files_from_events(&events);
    let subagents = crate::compaction_env::subagent_snapshot_from_events(&events);
    let extra_footer_sections = build_recovery_sections(cwd, &touched, &subagents);
    let options = CompactOptions {
        instruction: None,
        window_tokens,
        extra_footer_sections,
        journal_path: Some(journal_path(handle)),
        source: "overflow",
        overhead_tokens: crate::compaction_env::request_overhead(handle, cwd, false),
        aggressive: false,
        keep_recent_exchanges: None,
    };
    compact_session_with(handle, config, options).ok()?;
    let events: Vec<SdkEvent> = handle
        .events()
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.seq > before_seq && e.kind.starts_with("compaction_"))
        .collect();
    (!events.is_empty()).then_some(events)
}
