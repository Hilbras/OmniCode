//! Compaction summary model calls (spec 0045b): summary stream retry once on
//! the local fallback chain (primary compaction model → session model) with
//! one shrink retry, then a deterministic fallback summary on repeated
//! failure/stall. Never commits durable state itself.

use omnicode_config::{Config, ResolvedCompactionConfig};
use omnicode_providers::{Message, ModelRequest, Provider, StreamEvent};

use crate::compaction_core::{CompactionStrategy, estimate_tokens_for_messages};
use crate::compaction_engine::ContextEngine;
use crate::compaction_instr::{
    COMPACTION_OUTPUT_MIN_TOKENS, DEFAULT_COMPACTION_MAX_COMPLETION_TOKENS,
    OVERFLOW_CONTEXT_SAFETY_RATIO,
};
use crate::compaction_prune::PreparedCompaction;
use crate::compaction_recent::flatten_and_drop_oldest;
use crate::errors::{SdkError, SdkResult};
use crate::runtime_config::{ResolvedRuntime, resolve_runtime};
use crate::session::SessionHandle;

/// One resolved summary-call target in the fallback chain.
pub(crate) struct SummaryTarget {
    pub alias: String,
    pub runtime: ResolvedRuntime,
    pub provider: Provider,
}

/// Outcome of model summary generation (model summary or deterministic fallback).
pub(crate) struct SummaryOutcome {
    pub summary: String,
    pub used_fallback: bool,
    pub model_alias: Option<String>,
    pub dropped_count: usize,
    pub last_error: Option<String>,
    pub attempts: usize,
}

/// Resolve the local fallback chain: primary compaction model (config
/// `[compaction].model` or session model), then the session model when
/// different; same model is retried once in place. At least one target must resolve.
pub(crate) fn resolve_summary_targets(
    config: &Config,
    handle: &SessionHandle,
    resolved: &ResolvedCompactionConfig,
) -> SdkResult<Vec<SummaryTarget>> {
    let session_alias = handle
        .model_override()
        .unwrap_or_else(|| config.model.model.clone());
    let primary = resolved
        .model
        .clone()
        .unwrap_or_else(|| session_alias.clone());
    let mut aliases = vec![primary.clone()];
    if !session_alias.trim().is_empty() && session_alias != primary {
        aliases.push(session_alias);
    } else {
        aliases.push(primary.clone());
    }
    let mut targets: Vec<SummaryTarget> = Vec::new();
    let mut last_error: Option<SdkError> = None;
    for alias in aliases.into_iter().take(2) {
        match resolve_runtime(config, handle.home(), &alias) {
            Ok(runtime) => match Provider::new(runtime.provider.clone(), runtime.policy.clone()) {
                Ok(provider) => targets.push(SummaryTarget {
                    alias,
                    runtime,
                    provider,
                }),
                Err(err) => last_error = Some(SdkError::config(err.to_string())),
            },
            Err(err) => last_error = Some(err),
        }
    }
    if targets.is_empty() {
        return Err(last_error
            .unwrap_or_else(|| SdkError::config("no compaction summary model is configured")));
    }
    Ok(targets)
}

/// Generate the summary with one fallback-chain retry, then a deterministic
/// fallback summary when model generation still fails or stalls.
#[allow(clippy::too_many_arguments)]
pub(crate) fn generate_summary(
    window_tokens: u64,
    instruction: &str,
    custom_instruction: Option<&str>,
    resolved: &ResolvedCompactionConfig,
    prepared: &PreparedCompaction,
    engine: &dyn ContextEngine,
    fallback_history: &[Message],
    targets: &[SummaryTarget],
) -> SummaryOutcome {
    let strategy = CompactionStrategy::new(window_tokens);
    let mut history_for_model = prepared.messages.clone();
    let mut dropped_count = 0usize;
    let pre_shrunk = pre_shrink_history(&history_for_model, instruction, window_tokens);
    if pre_shrunk.len() < history_for_model.len() {
        dropped_count += history_for_model.len() - pre_shrunk.len();
        history_for_model = pre_shrunk;
    }
    let max_attempts = targets.len().min(2);
    let mut last_error: Option<String> = None;
    let mut attempts = 0usize;
    for (index, target) in targets.iter().enumerate().take(max_attempts) {
        attempts += 1;
        let mut messages = history_for_model.clone();
        messages.push(Message::user(instruction.to_string()));
        let request = ModelRequest {
            model: target.runtime.model.clone(),
            messages,
            tools: Vec::new(),
            system: None,
            max_tokens: None,
            effort: Some(target.runtime.effort.clone()).filter(|effort| !effort.is_empty()),
            tool_choice: None,
        };
        let stream: Result<Vec<StreamEvent>, String> = crate::runtime::block_on(async {
            target
                .provider
                .stream(&request)
                .await
                .map_err(|error| error.to_string())
        });
        match stream {
            Ok(stream) => {
                let response = omnicode_providers::adapter::assemble(&stream);
                let summary = response.text.trim().to_string();
                if !summary.is_empty() {
                    return SummaryOutcome {
                        summary,
                        used_fallback: false,
                        model_alias: Some(target.alias.clone()),
                        dropped_count,
                        last_error,
                        attempts,
                    };
                }
                last_error = Some(
                    "The compaction response did not contain a non-empty summary.".to_string(),
                );
            }
            Err(message) => last_error = Some(message),
        }
        if index + 1 < max_attempts {
            let (shrunk, dropped) = shrink_once(
                &strategy,
                &history_for_model,
                resolved.tool_output_max_chars as usize,
            );
            dropped_count += dropped;
            history_for_model = shrunk;
        }
    }
    let reason = last_error
        .clone()
        .unwrap_or_else(|| "summary model unavailable".to_string());
    let summary = engine.fallback_summary(fallback_history, custom_instruction, Some(&reason));
    SummaryOutcome {
        summary,
        used_fallback: true,
        model_alias: None,
        dropped_count,
        last_error,
        attempts,
    }
}

fn shrink_once(
    strategy: &CompactionStrategy,
    history: &[Message],
    max_chars: usize,
) -> (Vec<Message>, usize) {
    if history.len() <= 1 {
        return (history.to_vec(), 0);
    }
    let reduced = strategy.reduce_compact_on_overflow(history);
    let next: Vec<Message> = history
        .iter()
        .skip(reduced.min(history.len()))
        .cloned()
        .collect();
    if !next.is_empty() && next.len() < history.len() {
        let dropped = history.len() - next.len();
        return (next, dropped);
    }
    let target = (estimate_tokens_for_messages(history) / 2).max(1);
    match flatten_and_drop_oldest(history, target, max_chars) {
        Some((text, omitted)) => (vec![Message::injected(text)], omitted),
        None => (history[1..].to_vec(), 1),
    }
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
    let estimated = estimate_tokens_for_messages(history)
        + crate::compaction_core::estimate_tokens(instruction);
    if budget == 0 || estimated <= budget {
        return history.to_vec();
    }
    let mut start = history.len();
    let mut tokens = 0u64;
    for i in (0..history.len()).rev() {
        let message_tokens = crate::compaction_core::estimate_tokens_for_message(&history[i]);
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
