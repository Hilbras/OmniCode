//! Compaction engine (old `fullCompactionService.ts`): handoff summary request
//! with overflow retry, recovery footer, and durable lifecycle events.

use omnicode_config::Config;
use omnicode_providers::{Message, ModelRequest, Provider, StreamEvent};
use serde_json::json;

use crate::compaction_core::{CompactionStrategy, estimate_tokens_for_message};
use crate::compaction_env::{build_recovery_sections, journal_path, model_window_for_alias};
use crate::compaction_footer::{
    ContextRecoveryPointer, StateReminderGoal, StateReminderInput, StateReminderTodo,
    WireLineRange, render_context_recovery_pointer, render_state_reminder,
};
use crate::compaction_handoff::{ContextCompactionShapeInput, build_context_compaction_shape};
use crate::compaction_instr::{
    COMPACTION_OUTPUT_MIN_TOKENS, DEFAULT_COMPACTION_MAX_COMPLETION_TOKENS,
    MAX_COMPACTION_RETRY_ATTEMPTS, OVERFLOW_CONTEXT_SAFETY_RATIO,
};
use crate::compaction_recent::{build_recent_context_text, flatten_and_drop_oldest};
use crate::errors::SdkResult;
use crate::events::SdkEvent;
use crate::runtime::resolve_runtime;
use crate::session::SessionHandle;

/// Old `compaction-summary-prefix.md`.
pub use crate::compaction_handoff::COMPACTION_SUMMARY_PREFIX as SUMMARY_PREFIX;
pub use crate::compaction_instr::{
    COMPACTION_INSTRUCTION_TEMPLATE, render_compaction_instruction, summary_has_required_headings,
};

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
    /// Extra recovery footer sections supplied by the host (file restoration,
    /// subagent snapshot). Pre-rendered so the engine stays pure.
    pub extra_footer_sections: Vec<String>,
    /// The wire log path for the recovery pointer (None → no pointer).
    pub journal_path: Option<String>,
    /// `auto` for the automatic pre-turn compaction, `manual` for `/compact`.
    pub source: &'static str,
    /// Request overhead in tokens (system prompt + tool specs), counted in
    /// `tokens_before`/`tokens_after` like the old `requestTokens` basis.
    pub overhead_tokens: u64,
}

/// Run a manual compaction (`/compact [instruction]`) and record the durable
/// events. Returns the applied event + result.
pub fn compact_session(
    handle: &SessionHandle,
    config: &Config,
    instruction: Option<&str>,
) -> SdkResult<SdkEvent> {
    let events = handle.events().unwrap_or_default();
    let touched = crate::compaction_runtime::touched_files_from_events(&events);
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let subagents = crate::compaction_env::subagent_snapshot_from_events(&events);
    let extra_footer_sections = build_recovery_sections(&cwd, &touched, &subagents);
    let window = if config.model.context_window > 0 {
        config.model.context_window
    } else {
        handle
            .model_override()
            .and_then(|alias| model_window_for_alias(handle.home(), &alias))
            .unwrap_or(0)
    };
    let overhead_tokens = crate::compaction_env::request_overhead(handle, &cwd, false);
    let options = CompactOptions {
        instruction,
        window_tokens: window,
        extra_footer_sections,
        journal_path: Some(journal_path(handle)),
        source: "manual",
        overhead_tokens,
    };
    compact_session_with(handle, config, options)
}

/// Run compaction with explicit options (auto-compaction path, tests).
pub fn compact_session_with(
    handle: &SessionHandle,
    config: &Config,
    options: CompactOptions<'_>,
) -> SdkResult<SdkEvent> {
    let events = handle.events()?;
    let history = crate::runtime_history::history_from_events(&events);
    let tokens_before = request_tokens(&history) + options.overhead_tokens;
    if history.is_empty() {
        return Err(crate::errors::SdkError::runtime(
            "No messages to compact in current history.",
        ));
    }
    let resolved = config.compaction.resolve();
    let model_alias = resolved.model.clone().unwrap_or_else(|| {
        handle
            .model_override()
            .unwrap_or_else(|| config.model.model.clone())
    });
    let runtime = resolve_runtime(config, handle.home(), &model_alias)?;
    let provider = Provider::new(runtime.provider.clone(), runtime.policy.clone())
        .map_err(|e| crate::errors::SdkError::config(e.to_string()))?;

    handle.append_event(
        "compaction_started",
        json!({
            "source": options.source,
            "instruction": options.instruction,
        }),
    )?;
    crate::hooks_runtime_turn::pre_compact(handle, config, options.source, tokens_before);

    let strategy = CompactionStrategy::new(options.window_tokens);
    let instruction = render_compaction_instruction(options.instruction);
    let max_attempts = MAX_COMPACTION_RETRY_ATTEMPTS;
    let mut history_for_model: Vec<Message> = history.clone();
    let mut dropped_count = 0usize;
    let mut attempt: Option<String> = None;
    let mut request_attempts = 0usize;
    let mut last_error: Option<String> = None;

    // Pre-shrink the history to the window budget when the request is too large.
    let pre_shrunk = pre_shrink_history(&history_for_model, &instruction, options.window_tokens);
    if pre_shrunk.len() < history_for_model.len() {
        dropped_count += history_for_model.len() - pre_shrunk.len();
        history_for_model = pre_shrunk;
    }

    loop {
        request_attempts += 1;
        let mut messages: Vec<Message> = history_for_model.clone();
        messages.push(Message::user(instruction.clone()));
        let request = ModelRequest {
            model: runtime.model.clone(),
            messages,
            tools: Vec::new(),
            system: None,
            max_tokens: None,
            effort: Some(runtime.effort.clone()).filter(|s| !s.is_empty()),
            tool_choice: None,
        };
        let stream: Result<Vec<StreamEvent>, String> = crate::runtime::block_on(async {
            provider.stream(&request).await.map_err(|e| e.to_string())
        });
        match stream {
            Ok(stream) => {
                let response = omnicode_providers::adapter::assemble(&stream);
                let summary = response.text.trim().to_string();
                if summary.is_empty() {
                    last_error = Some(
                        "The compaction response did not contain a non-empty summary.".to_string(),
                    );
                } else {
                    attempt = Some(summary);
                    break;
                }
            }
            Err(message) => {
                last_error = Some(message);
            }
        }
        if request_attempts >= max_attempts || history_for_model.len() <= 1 {
            break;
        }
        // Overflow recovery: shrink further, flatten to one message, or drop
        // the oldest message, then retry.
        let reduced = strategy.reduce_compact_on_overflow(&history_for_model);
        let next: Vec<Message> = history_for_model
            .iter()
            .skip(reduced.min(history_for_model.len()))
            .cloned()
            .collect();
        if !next.is_empty() && next.len() < history_for_model.len() {
            dropped_count += history_for_model.len() - next.len();
            history_for_model = next;
            continue;
        }
        let target = (estimate_messages(&history_for_model) / 2).max(1);
        match flatten_and_drop_oldest(
            &history_for_model,
            target,
            resolved.tool_output_max_chars as usize,
        ) {
            Some((text, omitted)) => {
                dropped_count += omitted;
                history_for_model = vec![Message::injected(text)];
            }
            None => {
                if history_for_model.len() <= 1 {
                    break;
                }
                dropped_count += 1;
                history_for_model.remove(0);
            }
        }
    }

    let Some(raw_summary) = attempt else {
        // Failed: record the cancellation + surface the typed error.
        let _ = handle.append_event("compaction_cancelled", json!({ "error": last_error }));
        return Err(crate::errors::SdkError::runtime(
            last_error.unwrap_or_else(|| "Compaction failed.".to_string()),
        ));
    };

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
    let recent_budget =
        crate::compaction_core::recent_context_token_budget(&resolved, options.window_tokens);
    let recent_context = build_recent_context_text(
        &history,
        recent_budget,
        resolved.tool_output_max_chars as usize,
    );

    let shape = build_context_compaction_shape(
        &history,
        &ContextCompactionShapeInput {
            summary: summary.clone(),
            context_summary: Some(context_summary.clone()),
            recent_context: recent_context.clone(),
            compacted_count: history.len(),
            tokens_before,
            dropped_count: (dropped_count > 0).then_some(dropped_count),
            request_overhead_tokens: (options.overhead_tokens > 0)
                .then_some(options.overhead_tokens),
            ..Default::default()
        },
    );

    let mut payload = json!({
        "summary": summary,
        "context_summary": context_summary,
        "recent_context": recent_context,
        "compacted_count": history.len(),
        "tokens_before": tokens_before,
        "tokens_after": shape.tokens_after,
        "kept_user_message_count": shape.kept_user_message_count,
        "kept_head_user_message_count": shape.kept_head_user_message_count,
        "dropped_count": shape.dropped_count,
        "prefix": SUMMARY_PREFIX,
    });
    if let Some(instruction) = options.instruction.map(str::trim).filter(|s| !s.is_empty()) {
        payload["instruction"] = json!(instruction);
    }
    let applied = handle.append_event("compaction_applied", payload)?;
    crate::memory_runtime::capture_compaction(handle, config, &applied);
    let _ = handle.append_event(
        "compaction_completed",
        json!({
            "summary": shape.summary,
            "compacted_count": shape.compacted_count,
            "tokens_before": shape.tokens_before,
            "tokens_after": shape.tokens_after,
        }),
    )?;
    crate::hooks_runtime_turn::post_compact(handle, config, options.source, shape.tokens_after);
    Ok(applied)
}

pub fn request_tokens(history: &[Message]) -> u64 {
    history.iter().map(estimate_tokens_for_message).sum()
}

fn estimate_messages(history: &[Message]) -> u64 {
    request_tokens(history)
}

/// Old `preShrinkHistoryToWindowBudget`: when the summary request would
/// exceed the window, keep the newest messages that fit the budget.
pub fn pre_shrink_history(
    history: &[Message],
    instruction: &str,
    window_tokens: u64,
) -> Vec<Message> {
    if window_tokens == 0 {
        return history.to_vec();
    }
    let output_reserve = (window_tokens / 8).clamp(
        COMPACTION_OUTPUT_MIN_TOKENS,
        DEFAULT_COMPACTION_MAX_COMPLETION_TOKENS,
    );
    let budget = ((window_tokens as f64 - output_reserve as f64) * OVERFLOW_CONTEXT_SAFETY_RATIO)
        .floor()
        .max(0.0) as u64;
    let estimated =
        estimate_messages(history) + crate::compaction_core::estimate_tokens(instruction);
    if budget == 0 || estimated <= budget {
        return history.to_vec();
    }
    let mut start = history.len();
    let mut tokens = 0u64;
    for i in (0..history.len()).rev() {
        let message_tokens = estimate_tokens_for_message(&history[i]);
        if tokens + message_tokens > budget {
            break;
        }
        tokens += message_tokens;
        start = i;
    }
    if start == 0 && !history.is_empty() {
        start = 1;
    }
    // Drop leading tool results: a tool message with no preceding call is
    // invalid on the wire.
    while start < history.len() && history[start].role == omnicode_providers::Role::Tool {
        start += 1;
    }
    history[start..].to_vec()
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
