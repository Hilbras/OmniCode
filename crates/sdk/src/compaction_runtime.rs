//! SDK runtime compaction wiring (old `fullCompaction` hooks in
//! `llmRequesterService` / `fullCompactionService`): auto-compaction before a
//! turn, per-request projection (microcompaction + stale tool-result clearing),
//! and touched-file tracking from the wire log.

use std::path::Path;
use std::sync::{Arc, Mutex};

use omnicode_config::Config;
use omnicode_providers::Message;

use crate::compaction::{CompactOptions, compact_session_with};
use crate::compaction_clear::ToolResultClearer;
use crate::compaction_env::{build_recovery_sections, journal_path};
use crate::compaction_files::{RecentlyTouchedFile, RecentlyTouchedFilesTracker};
use crate::compaction_micro::{MicrocompactionOptions, microcompact_context};
use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// Rebuild the touched-files tracker from the durable `tool_call` /
/// `tool_result` events (old `RecentlyTouchedFilesTracker` fed by the live
/// tool events).
pub fn touched_files_from_events(events: &[SdkEvent]) -> Vec<RecentlyTouchedFile> {
    let mut tracker =
        RecentlyTouchedFilesTracker::new(crate::compaction_files::DEFAULT_TRACKED_FILES);
    let mut pending: std::collections::BTreeMap<String, (String, serde_json::Value)> =
        std::collections::BTreeMap::new();
    for event in events {
        match event.kind.as_str() {
            "tool_call" => {
                if let Some(calls) = event.payload.get("calls").and_then(|v| v.as_array()) {
                    for call in calls {
                        let id = call.get("id").and_then(|v| v.as_str()).unwrap_or("");
                        let name = call.get("name").and_then(|v| v.as_str()).unwrap_or("");
                        let args = call.get("args").cloned().unwrap_or(serde_json::json!({}));
                        if !id.is_empty() {
                            pending.insert(id.to_string(), (name.to_string(), args));
                        }
                    }
                }
            }
            "tool_result" => {
                let call_id = event
                    .payload
                    .get("call_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let is_error = event
                    .payload
                    .get("is_error")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if let Some((name, args)) = pending.remove(call_id) {
                    tracker.record(&name, &args, is_error);
                }
            }
            _ => {}
        }
    }
    tracker.list()
}

/// Build the per-request projection closure for a turn: microcompaction
/// (evict old tool results to the target) + stale tool-result clearing
/// (old `clearStaleToolResults`). Runs on a clone of the history, so the
/// durable history is never rewritten.
pub fn request_projector(
    config: &Config,
    window_tokens: u64,
) -> Option<omnicode_agent::RequestProjector> {
    let resolved = config.compaction.resolve();
    let clear = resolved.clear_tool_results;
    if !clear && window_tokens == 0 {
        return None;
    }
    let clearer = Arc::new(Mutex::new(ToolResultClearer::new()));
    Some(Arc::new(move |messages: &mut Vec<Message>| {
        // Microcompaction: defaults 120k trigger / 70k target, no age signal
        // in v2 (per-message timestamps are not retained in the wire log).
        let options = MicrocompactionOptions::default();
        let result = microcompact_context(messages, &options);
        if result.truncated {
            *messages = result.messages;
        }
        if clear && let Ok(mut clearer) = clearer.lock() {
            *messages = clearer.apply(messages, window_tokens);
        }
    }))
}

/// The model window for compaction decisions: per-model override (including
/// the in-memory env model) > legacy [model].context_window > context-length
/// cache > builtin static table.
pub fn window_tokens(config: &Config, home: &Path, model_alias: &str) -> u64 {
    let (provider, model) = crate::runtime_config::split_model_alias(model_alias, config);
    crate::model_metadata::resolve_for(config, home, &provider, &model)
        .context_window
        .unwrap_or(0)
}

/// Whether auto-compaction is enabled (config `[compaction].auto`, default
/// true) and the turn should compact before running. Uses default model scope
/// and the current clock; runtime turns call `maybe_auto_compact_for`.
pub fn auto_compaction_due(events: &[SdkEvent], config: &Config, window_tokens: u64) -> bool {
    auto_compaction_due_for(
        events,
        config,
        window_tokens,
        "",
        "",
        omnicode_kernel::now_ms(),
    )
}

/// Gate decision for one explicit provider/model/window/clock: usage-anchored
/// dual-layer thresholds, deferral to real usage, and overflow cooldown.
pub fn auto_compaction_due_for(
    events: &[SdkEvent],
    config: &Config,
    window_tokens: u64,
    provider: &str,
    model: &str,
    now_ms: i64,
) -> bool {
    let resolved = config.compaction.resolve();
    if !resolved.auto || window_tokens == 0 {
        return false;
    }
    let history = crate::runtime_history::history_from_events(events);
    if history.is_empty() {
        return false;
    }
    let gate = crate::compaction_thresholds::evaluate_gate(
        events,
        &history,
        &resolved,
        provider,
        model,
        window_tokens,
        now_ms,
    );
    if !gate.due {
        return false;
    }
    // Skip when the last compaction already covers everything since: nothing
    // new to compact (old `lastCompactedTokenCount` guard).
    let last_compaction = events.iter().rposition(|e| e.kind == "compaction_applied");
    if let Some(idx) = last_compaction
        && !events[idx + 1..]
            .iter()
            .any(|e| e.kind == "assistant_message" || e.kind == "tool_result")
    {
        return false;
    }
    true
}

/// Last durable model-error note message from a turn result.
pub(crate) fn turn_error_message(result: &omnicode_agent::TurnResult) -> Option<&str> {
    result.events.iter().rev().find_map(|event| {
        (event.kind == "note")
            .then(|| event.payload.get("error").and_then(|v| v.as_str()))
            .flatten()
    })
}

/// Record durable turn-end compaction state: provider-overflow failure
/// cooldown and the persisted usage anchor.
pub fn record_turn_compaction_state(
    handle: &SessionHandle,
    config: &Config,
    result: &omnicode_agent::TurnResult,
) -> Vec<SdkEvent> {
    let mut events = Vec::new();
    if result.outcome == omnicode_agent::TurnOutcome::Failed
        && let Some(error) = turn_error_message(result)
        && crate::compaction_thresholds::is_context_overflow_error(error)
        && let Ok(Some(event)) = crate::compaction_thresholds::record_overflow_cooldown(
            handle,
            config,
            omnicode_kernel::now_ms(),
            error,
        )
    {
        events.push(event);
    }
    if let Ok(Some(event)) = crate::usage_anchor::persist_from_events(handle) {
        events.push(event);
    }
    events
}

/// Run auto-compaction before a turn when due. Returns the events recorded
/// (empty when nothing ran).
pub fn maybe_auto_compact(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    window_tokens: u64,
) -> Vec<SdkEvent> {
    maybe_auto_compact_for(handle, config, cwd, window_tokens, "")
}

/// Auto-compaction for one session model alias (per-model thresholds).
pub fn maybe_auto_compact_for(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    window_tokens: u64,
    model_alias: &str,
) -> Vec<SdkEvent> {
    let (provider, model) = crate::runtime_config::split_model_alias(model_alias, config);
    let events = match handle.events() {
        Ok(events) => events,
        Err(_) => return Vec::new(),
    };
    if !auto_compaction_due_for(
        &events,
        config,
        window_tokens,
        &provider,
        &model,
        omnicode_kernel::now_ms(),
    ) {
        return Vec::new();
    }
    compact_and_collect(handle, config, cwd, window_tokens, "auto")
}

fn compact_and_collect(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    window_tokens: u64,
    source: &'static str,
) -> Vec<SdkEvent> {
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
        source,
        overhead_tokens: crate::compaction_env::request_overhead(handle, cwd, false),
        aggressive: false,
        keep_recent_exchanges: None,
    };
    if compact_session_with(handle, config, options).is_err() {
        return Vec::new();
    }
    handle
        .events()
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.seq > before_seq && e.kind.starts_with("compaction_"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ev(kind: &str, payload: serde_json::Value) -> SdkEvent {
        SdkEvent {
            seq: 1,
            kind: kind.into(),
            ts: 0,
            session_id: "s".into(),
            agent_id: "main".into(),
            payload,
            hash: String::new(),
        }
    }

    #[test]
    fn touched_files_replay_from_events() {
        let events = vec![
            ev(
                "tool_call",
                json!({"calls": [{"id": "c1", "name": "Read", "args": {"path": "a.ts"}}]}),
            ),
            ev(
                "tool_result",
                json!({"call_id": "c1", "name": "Read", "output": "x", "is_error": false}),
            ),
            ev(
                "tool_call",
                json!({"calls": [{"id": "c2", "name": "Edit", "args": {"path": "b.ts"}}]}),
            ),
            ev(
                "tool_result",
                json!({"call_id": "c2", "name": "Edit", "output": "ok", "is_error": false}),
            ),
            ev(
                "tool_call",
                json!({"calls": [{"id": "c3", "name": "Write", "args": {"path": "c.ts"}}]}),
            ),
            ev(
                "tool_result",
                json!({"call_id": "c3", "name": "Write", "output": "boom", "is_error": true}),
            ),
        ];
        let files = touched_files_from_events(&events);
        let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, vec!["b.ts", "a.ts"]);
    }

    #[test]
    fn auto_compaction_due_respects_window_and_last_compaction() {
        let big = "x".repeat(4_000);
        let events = vec![
            ev("prompt_submitted", json!({"text": big})),
            ev("assistant_message", json!({"text": "ok"})),
        ];
        let mut config = Config::default();
        assert!(!auto_compaction_due(&events, &config, 0));
        assert!(auto_compaction_due(&events, &config, 500));
        // Disabled by config.
        config.compaction.auto = Some(false);
        assert!(!auto_compaction_due(&events, &config, 500));
        config.compaction.auto = Some(true);
        // A compaction with nothing after it → skip.
        let mut compacted = events.clone();
        compacted.push(ev(
            "compaction_applied",
            json!({"summary": "s", "compacted_count": 1}),
        ));
        assert!(!auto_compaction_due(&compacted, &config, 500));
        // New assistant activity after the compaction → due again.
        compacted.push(ev("assistant_message", json!({"text": "more"})));
        assert!(auto_compaction_due(&compacted, &config, 500));
    }

    #[test]
    fn projector_clears_stale_tool_results_on_request_clone() {
        let mut config = Config::default();
        let big = "x".repeat(20_000);
        let make_tool = |id: &str| Message {
            role: omnicode_providers::Role::Tool,
            blocks: vec![omnicode_providers::Block::ToolResult {
                call_id: id.into(),
                name: "Read".into(),
                content: big.clone(),
                is_error: false,
            }],
            origin: omnicode_providers::MessageOrigin::User,
        };
        let mut messages = vec![Message::user("start")];
        for i in 0..6 {
            messages.push(Message {
                role: omnicode_providers::Role::Assistant,
                blocks: vec![omnicode_providers::Block::ToolCall {
                    id: format!("c{i}"),
                    name: "Read".into(),
                    args: json!({"path": format!("f{i}.ts")}),
                }],
                origin: omnicode_providers::MessageOrigin::User,
            });
            messages.push(make_tool(&format!("c{i}")));
        }
        messages.push(Message::user("latest"));
        let project = request_projector(&config, 20_000).unwrap();
        let mut clone = messages.clone();
        project(&mut clone);
        assert!(clone.iter().any(|m| m
            .blocks
            .iter()
            .any(|b| matches!(b, omnicode_providers::Block::ToolResult { content, .. } if content.contains("Earlier tool result cleared")))));
        // Original history untouched.
        assert!(!messages.iter().any(|m| m
            .blocks
            .iter()
            .any(|b| matches!(b, omnicode_providers::Block::ToolResult { content, .. } if content.contains("Earlier tool result cleared")))));
        // Disabled clear with no window → no projector.
        config.compaction.clear_tool_results = Some(false);
        assert!(request_projector(&config, 0).is_none());
    }
}
