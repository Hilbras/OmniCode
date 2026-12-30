//! Compaction engine (old `fullCompactionService.ts` + spec 0045b): prune old
//! tool results first (no LLM call), select boundaries, request a structured
//! handoff summary with one fallback-chain retry or deterministic fallback
//! summary, and record durable lifecycle events as the commit fence.

use omnicode_config::{Config, ResolvedCompactionConfig};
use omnicode_providers::Message;
use serde_json::json;

use crate::compaction_engine::{ContextEngine, default_engine};
use crate::compaction_env::build_recovery_sections;
use crate::compaction_footer::{
    ContextRecoveryPointer, StateReminderGoal, StateReminderInput, StateReminderTodo,
    WireLineRange, render_context_recovery_pointer, render_state_reminder,
};
use crate::compaction_handoff::{ContextCompactionShapeInput, build_context_compaction_shape};
use crate::compaction_modes::{CompactRequest, split_history_for_partial_compact};
use crate::compaction_summary::{generate_summary, resolve_summary_targets};
use crate::errors::SdkResult;
use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// Old `compaction-summary-prefix.md`.
pub use crate::compaction_handoff::COMPACTION_SUMMARY_PREFIX as SUMMARY_PREFIX;
pub use crate::compaction_instr::{
    COMPACTION_INSTRUCTION_TEMPLATE, render_compaction_instruction, summary_has_required_headings,
};
pub use crate::compaction_summary::pre_shrink_history;

/// Old `CompactionResult` (what the engine returns for the TUI + event).
#[derive(Debug, Clone, PartialEq)]
pub struct CompactionResult {
    pub summary: String,
    pub context_summary: String,
    pub recent_context: Option<String>,
    pub compacted_count: usize,
    pub tokens_before: u64,
    pub tokens_after: u64,
    pub kept_user_message_count: Option<usize>,
    pub kept_head_user_message_count: Option<usize>,
    pub dropped_count: Option<usize>,
    pub instruction: Option<String>,
}

/// Input for one compaction run.
#[derive(Default)]
pub struct CompactOptions<'a> {
    pub instruction: Option<&'a str>,
    /// The model window in tokens (0 = unknown: no strategy triggers).
    pub window_tokens: u64,
    /// Extra recovery footer sections supplied by the host (pre-rendered).
    pub extra_footer_sections: Vec<String>,
    /// The wire log path for the recovery pointer (None → no pointer).
    pub journal_path: Option<String>,
    /// `auto` / `manual` / `overflow` source label.
    pub source: &'static str,
    /// Request overhead in tokens (system prompt + tool specs).
    pub overhead_tokens: u64,
    /// Aggressive manual mode: omit recent context and prune more strongly.
    pub aggressive: bool,
    /// `here [N]` partial compaction: keep the newest N exchanges verbatim.
    pub keep_recent_exchanges: Option<usize>,
}

/// Run a manual compaction (`/compact [instruction]`) and record the durable
/// events. Returns the applied event.
pub fn compact_session(
    handle: &SessionHandle,
    config: &Config,
    instruction: Option<&str>,
) -> SdkResult<SdkEvent> {
    let request = CompactRequest {
        focus: instruction.map(str::to_string),
        ..Default::default()
    };
    compact_session_request(handle, config, &request)
}

/// Run a manual compaction request (parsed `/compact` modes).
pub fn compact_session_request(
    handle: &SessionHandle,
    config: &Config,
    request: &CompactRequest,
) -> SdkResult<SdkEvent> {
    let env_config =
        crate::runtime_config::env_overlay_config(config, handle.model_override().is_some())?;
    let config = env_config.as_ref().unwrap_or(config);
    let events = handle.events().unwrap_or_default();
    let touched = crate::compaction_runtime::touched_files_from_events(&events);
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let subagents = crate::compaction_env::subagent_snapshot_from_events(&events);
    let extra_footer_sections = build_recovery_sections(&cwd, &touched, &subagents);
    let alias = handle
        .model_override()
        .unwrap_or_else(|| config.model.model.clone());
    let window = crate::compaction_runtime::window_tokens(config, handle.home(), &alias);
    let overhead_tokens = crate::compaction_env::request_overhead(handle, &cwd, false);
    let options = CompactOptions {
        instruction: request.focus.as_deref(),
        window_tokens: window,
        extra_footer_sections,
        journal_path: Some(crate::compaction_env::journal_path(handle)),
        source: "manual",
        overhead_tokens,
        aggressive: request.aggressive,
        keep_recent_exchanges: request.partial.then_some(request.keep_last),
    };
    compact_session_with(handle, config, options)
}

/// Run compaction with explicit options and the default context engine.
pub fn compact_session_with(
    handle: &SessionHandle,
    config: &Config,
    options: CompactOptions<'_>,
) -> SdkResult<SdkEvent> {
    compact_session_with_engine(handle, config, options, default_engine())
}

/// Run compaction with an explicit `ContextEngine` (plugin seam).
pub fn compact_session_with_engine(
    handle: &SessionHandle,
    config: &Config,
    options: CompactOptions<'_>,
    engine: &dyn ContextEngine,
) -> SdkResult<SdkEvent> {
    let events = handle.events()?;
    let full_history = crate::runtime_history::history_from_events(&events);
    let tokens_before = request_tokens(&full_history) + options.overhead_tokens;
    if full_history.is_empty() {
        return Err(crate::errors::SdkError::runtime(
            "No messages to compact in current history.",
        ));
    }
    let resolved = config.compaction.resolve();
    // Summary targets resolve before the lifecycle fence (missing model → error, no events).
    let targets = resolve_summary_targets(config, handle, &resolved)?;
    let (head_history, tail_messages) = match options.keep_recent_exchanges {
        Some(keep_last) => split_history_for_partial_compact(&full_history, keep_last),
        None => (full_history.clone(), Vec::new()),
    };
    let tail_messages = if head_history.len() == full_history.len() && tail_messages.is_empty() {
        Vec::new()
    } else {
        tail_messages
    };
    // 1) Prune old tool results (deterministic, no LLM call) + protected boundaries.
    let prepared = engine.prepare(&head_history, &resolved, options.aggressive);
    handle.append_event(
        "compaction_started",
        json!({
            "source": options.source,
            "instruction": options.instruction,
            "engine": engine.name(),
            "pruned_tool_results": prepared.pruned_tool_results,
            "pruned_tokens": prepared.tokens_saved,
            "partial": options.keep_recent_exchanges.is_some(),
            "keep_last": options.keep_recent_exchanges,
            "aggressive": options.aggressive,
        }),
    )?;
    crate::hooks_runtime_turn::pre_compact(handle, config, options.source, tokens_before);

    // 2) Structured summary via chosen model with one fallback-chain retry,
    //    then deterministic fallback summary when model generation fails.
    let instruction_text = render_compaction_instruction(options.instruction);
    let outcome = generate_summary(
        handle,
        options.window_tokens,
        &instruction_text,
        options.instruction,
        &resolved,
        &prepared,
        engine,
        &head_history,
        &targets,
    );
    let raw_summary = outcome.summary;
    let dropped_count = outcome.dropped_count;

    // Post-process: append the live todo list as `## TODO List`.
    let todos = crate::todo::items_from_events(&events);
    let summary = if todos.is_empty() {
        raw_summary
    } else {
        let items: Vec<String> = todos
            .iter()
            .map(|t| format!("  [{}] {}", t.status.as_str(), t.title))
            .collect();
        format!(
            "{}\n\n## TODO List\n{}",
            raw_summary.trim(),
            items.join("\n")
        )
    };

    // Recovery footer: state reminder + extra sections + journal pointer.
    let mut footer_parts: Vec<String> = Vec::new();
    footer_parts.extend(options.extra_footer_sections.iter().cloned());
    let goal = crate::goal::goal_from_events(&events);
    let state_reminder = render_state_reminder(&StateReminderInput {
        goal: goal.as_ref().map(|g| StateReminderGoal {
            status: g.status.as_str().to_string(),
            objective: g.objective.clone(),
            turns_used: Some(g.turns_used),
        }),
        todos: todos
            .iter()
            .map(|t| StateReminderTodo {
                status: t.status.as_str().to_string(),
            })
            .collect(),
        active_tasks: 0,
        max_section_chars: None,
    });
    if let Some(state) = state_reminder {
        footer_parts.push(state);
    }
    if let Some(journal) = &options.journal_path {
        let wire_line = (events.len() as u64).saturating_add(1);
        let previous = previous_compaction_range(&events);
        let start = previous.map(|r| r.end).unwrap_or(0) + 1;
        let window = WireLineRange {
            start,
            end: wire_line,
        };
        let windows = previous
            .map(|r| vec![r, window])
            .unwrap_or_else(|| vec![window]);
        footer_parts.push(render_context_recovery_pointer(&ContextRecoveryPointer {
            journal_path: journal.clone(),
            windows,
        }));
    }
    let recovery_footer = (!footer_parts.is_empty()).then(|| footer_parts.join("\n\n"));
    let summary_text = crate::compaction_handoff::build_compaction_summary_text(&summary);
    let context_summary = match &recovery_footer {
        Some(footer) => format!("{summary_text}\n\n{footer}"),
        None => summary_text.clone(),
    };
    // 3) Boundaries + recent context (aggressive omits recent context).
    let recent_budget = if options.aggressive {
        0
    } else {
        crate::compaction_core::recent_context_token_budget(&resolved, options.window_tokens)
    };
    let recent_context = (recent_budget > 0)
        .then(|| {
            crate::compaction_recent::build_recent_context_text(
                &head_history,
                recent_budget,
                resolved.tool_output_max_chars as usize,
            )
        })
        .flatten();

    let shape = build_context_compaction_shape(
        &head_history,
        &ContextCompactionShapeInput {
            summary: summary.clone(),
            context_summary: Some(context_summary.clone()),
            recent_context: recent_context.clone(),
            compacted_count: head_history.len(),
            tokens_before,
            dropped_count: (dropped_count > 0).then_some(dropped_count),
            request_overhead_tokens: (options.overhead_tokens > 0)
                .then_some(options.overhead_tokens),
            ..Default::default()
        },
    );
    let tokens_after =
        shape.tokens_after + crate::compaction_core::estimate_tokens_for_messages(&tail_messages);
    let mut payload = json!({
        "summary": summary,
        "context_summary": context_summary,
        "recent_context": recent_context,
        "source": options.source,
        "compacted_count": head_history.len(),
        "tokens_before": tokens_before,
        "tokens_after": tokens_after,
        "kept_user_message_count": shape.kept_user_message_count,
        "kept_head_user_message_count": shape.kept_head_user_message_count,
        "dropped_count": shape.dropped_count,
        "prefix": SUMMARY_PREFIX,
        "pruned_tool_results": prepared.pruned_tool_results,
        "pruned_tokens": prepared.tokens_saved,
        "engine": engine.name(),
    });
    if outcome.used_fallback {
        payload["fallback"] = json!(true);
    } else if let Some(alias) = &outcome.model_alias {
        payload["summary_model"] = json!(alias);
    }
    payload["summary_attempts"] = json!(outcome.attempts);
    if let Some(error) = &outcome.last_error {
        payload["summary_error"] = json!(error);
    }
    if tail_messages.is_empty()
        && let Some(instruction) = options.instruction.map(str::trim).filter(|s| !s.is_empty())
    {
        payload["instruction"] = json!(instruction);
    }
    if !tail_messages.is_empty() {
        payload["partial"] = json!(true);
        if let Some(instruction) = options.instruction.map(str::trim).filter(|s| !s.is_empty()) {
            payload["instruction"] = json!(instruction);
        }
        payload["verbatim_tail"] = serde_json::to_value(&tail_messages).unwrap_or(json!([]));
    }
    if options.aggressive {
        payload["aggressive"] = json!(true);
    }
    let applied = handle.append_event("compaction_applied", payload)?;
    crate::memory_runtime::capture_compaction(handle, config, &applied);
    let _ = handle.append_event(
        "compaction_completed",
        json!({
            "summary": shape.summary,
            "compacted_count": shape.compacted_count,
            "tokens_before": shape.tokens_before,
            "tokens_after": tokens_after,
            "fallback": outcome.used_fallback,
        }),
    )?;
    crate::hooks_runtime_turn::post_compact(handle, config, options.source, tokens_after);
    Ok(applied)
}

pub fn request_tokens(history: &[Message]) -> u64 {
    history.iter().map(estimate_tokens_for_message).sum()
}

fn estimate_tokens_for_message(message: &Message) -> u64 {
    crate::compaction_core::estimate_tokens_for_message(message)
}

/// The previous compaction's wire line range, from the latest
/// `compaction_applied` payload (`wire_lines: {start, end}`).
fn previous_compaction_range(events: &[SdkEvent]) -> Option<WireLineRange> {
    events.iter().rev().find_map(|e| {
        if e.kind != "compaction_applied" {
            return None;
        }
        let range = e.payload.get("wire_lines")?;
        Some(WireLineRange {
            start: range.get("start")?.as_u64()?,
            end: range.get("end")?.as_u64()?,
        })
    })
}

/// Allow callers/tests to construct resolved config from raw compaction
/// options without duplicating defaults.
pub fn resolve_compaction_config(config: &Config) -> ResolvedCompactionConfig {
    config.compaction.resolve()
}
