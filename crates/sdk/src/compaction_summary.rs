//! Compaction summary model calls (spec 0045b): summary stream retry once on
//! the local fallback chain (primary compaction model → session model) with
//! one shrink retry, then a deterministic fallback summary on repeated
//! failure/stall. Never commits durable state itself.

use omnicode_config::{Config, ResolvedCompactionConfig};
use omnicode_providers::{AuxRouteKind, AuxTask, Message, ModelRequest, Provider, route_is_pinned};

use crate::compaction_core::{CompactionStrategy, estimate_tokens_for_messages};
use crate::compaction_engine::ContextEngine;
use crate::compaction_instr::{
    COMPACTION_OUTPUT_MIN_TOKENS, DEFAULT_COMPACTION_MAX_COMPLETION_TOKENS,
    OVERFLOW_CONTEXT_SAFETY_RATIO,
};
use crate::compaction_prune::PreparedCompaction;
use crate::compaction_recent::flatten_and_drop_oldest;
use crate::errors::{SdkError, SdkResult};
use crate::runtime_config::{
    ResolvedAuxRuntime, ResolvedRuntime, auxiliary_fallback_entries, auxiliary_fallback_to_main,
    auxiliary_overrides, resolve_aux_explicit_route, resolve_aux_runtime, resolve_runtime,
    runtime_alias,
};
use crate::session::SessionHandle;

/// One resolved summary-call target in the fallback chain.
pub(crate) struct SummaryTarget {
    pub alias: String,
    pub runtime: ResolvedRuntime,
    pub provider: Provider,
    pub route_kind: AuxRouteKind,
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

/// Resolve the compression fallback chain: pinned `[auxiliary.compression]`
/// route, else `[compaction].model`, else the auto/main session route; then
/// the session model when different (same route is retried once in place).
/// At least one target must resolve.
pub(crate) fn resolve_summary_targets(
    config: &Config,
    handle: &SessionHandle,
    resolved: &ResolvedCompactionConfig,
) -> SdkResult<Vec<SummaryTarget>> {
    let home = handle.home();
    let session_alias = handle
        .model_override()
        .unwrap_or_else(|| config.model.model.clone());
    let overrides = auxiliary_overrides(config, AuxTask::Compression);
    let pinned = route_is_pinned(&overrides);
    let legacy_model = resolved.model.clone().filter(|m| !m.trim().is_empty());
    let mut targets: Vec<SummaryTarget> = Vec::new();
    let mut last_error: Option<SdkError> = None;
    let mut retry_kind = AuxRouteKind::Auto;

    // Primary target precedence: pinned aux compression → [compaction].model →
    // session override → auto route (main model with optional effort override).
    if pinned {
        retry_kind = AuxRouteKind::Pinned;
        match build_aux_target(config, home, AuxRouteKind::Pinned) {
            Ok(target) => targets.push(target),
            Err(err) => last_error = Some(err),
        }
    } else if let Some(model) = legacy_model.clone() {
        match build_target(config, home, &model, AuxRouteKind::Auto) {
            Ok(target) => targets.push(target),
            Err(err) => last_error = Some(err),
        }
    } else if handle.model_override().is_some() && !session_alias.trim().is_empty() {
        match build_target(config, home, &session_alias, AuxRouteKind::Auto) {
            Ok(target) => targets.push(target),
            Err(err) => last_error = Some(err),
        }
    } else {
        match build_aux_target(config, home, AuxRouteKind::Auto) {
            Ok(target) => targets.push(target),
            Err(err) => last_error = Some(err),
        }
    }

    // Configured `[[auxiliary.compression.fallback_chain]]` entries come next
    // in declared order (deduplicated against earlier candidates).
    for entry in auxiliary_fallback_entries(config, AuxTask::Compression) {
        match resolve_aux_explicit_route(config, home, AuxTask::Compression, &entry)
            .and_then(target_from_resolved)
        {
            Ok(target) => push_unique_target(&mut targets, target),
            Err(err) => last_error = Some(err),
        }
    }

    let include_main = auxiliary_fallback_to_main(config, AuxTask::Compression);
    let primary_alias = targets.first().map(|target| target.alias.clone());
    if include_main {
        if let Some(primary_alias) = primary_alias {
            // Main/session fallback when different; when it is the only target
            // (no configured fallback entries and same route), rebuild the
            // primary so the existing in-place retry works.
            let use_session_fallback =
                !session_alias.trim().is_empty() && session_alias != primary_alias;
            if use_session_fallback {
                match build_target(config, home, &session_alias, AuxRouteKind::Auto) {
                    Ok(target) => push_unique_target(&mut targets, target),
                    Err(err) => {
                        last_error = Some(err);
                        if targets.len() == 1
                            && let Ok(retry) = rebuild_primary(
                                config,
                                home,
                                pinned,
                                legacy_model.as_deref(),
                                &retry_kind,
                                &primary_alias,
                            )
                        {
                            targets.push(retry);
                        }
                    }
                }
            } else if targets.len() == 1
                && let Ok(retry) = rebuild_primary(
                    config,
                    home,
                    pinned,
                    legacy_model.as_deref(),
                    &retry_kind,
                    &primary_alias,
                )
            {
                targets.push(retry);
            }
        } else if !session_alias.trim().is_empty() {
            // Primary route failed to resolve (for example missing provider
            // key): fall back to the main/session model route before giving up.
            match build_target(config, home, &session_alias, AuxRouteKind::Auto) {
                Ok(target) => push_unique_target(&mut targets, target),
                Err(err) => last_error = Some(err),
            }
        }
    } else if targets.len() == 1 {
        // Disabled main fallback still keeps the single-target in-place retry.
        if let Some(alias) = targets.first().map(|target| target.alias.clone())
            && let Ok(retry) = rebuild_primary(
                config,
                home,
                pinned,
                legacy_model.as_deref(),
                &retry_kind,
                &alias,
            )
        {
            targets.push(retry);
        }
    }
    if targets.is_empty() {
        return Err(last_error
            .unwrap_or_else(|| SdkError::config("no compaction summary model is configured")));
    }
    Ok(targets)
}

fn push_unique_target(targets: &mut Vec<SummaryTarget>, target: SummaryTarget) {
    let duplicate = targets.iter().any(|existing| {
        existing.runtime.provider.id == target.runtime.provider.id
            && existing.runtime.provider.base_url == target.runtime.provider.base_url
            && existing.runtime.model == target.runtime.model
    });
    if !duplicate {
        targets.push(target);
    }
}

fn target_from_resolved(resolved: ResolvedAuxRuntime) -> SdkResult<SummaryTarget> {
    let provider = Provider::new(
        resolved.runtime.provider.clone(),
        resolved.runtime.policy.clone(),
    )
    .map_err(|err| SdkError::config(err.to_string()))?
    .with_model_info(resolved.runtime.model_info.clone());
    Ok(SummaryTarget {
        alias: runtime_alias(&resolved.runtime),
        runtime: resolved.runtime,
        provider,
        route_kind: resolved.kind,
    })
}

fn rebuild_primary(
    config: &Config,
    home: &std::path::Path,
    pinned: bool,
    legacy_model: Option<&str>,
    retry_kind: &AuxRouteKind,
    alias: &str,
) -> SdkResult<SummaryTarget> {
    if pinned {
        build_aux_target(config, home, AuxRouteKind::Pinned)
    } else if let Some(model) = legacy_model {
        build_target(config, home, model, AuxRouteKind::Auto)
    } else {
        build_target(config, home, alias, *retry_kind)
    }
}

fn build_target(
    config: &Config,
    home: &std::path::Path,
    alias: &str,
    route_kind: AuxRouteKind,
) -> SdkResult<SummaryTarget> {
    let runtime = resolve_runtime(config, home, alias)?;
    let provider = Provider::new(runtime.provider.clone(), runtime.policy.clone())
        .map_err(|err| SdkError::config(err.to_string()))?
        .with_model_info(runtime.model_info.clone());
    let alias = if alias.trim().is_empty() {
        runtime_alias(&runtime)
    } else {
        alias.to_string()
    };
    Ok(SummaryTarget {
        alias,
        runtime,
        provider,
        route_kind,
    })
}

fn build_aux_target(
    config: &Config,
    home: &std::path::Path,
    _route_kind: AuxRouteKind,
) -> SdkResult<SummaryTarget> {
    let resolved = resolve_aux_runtime(config, home, AuxTask::Compression)?;
    target_from_resolved(resolved)
}

/// Generate the summary with one fallback-chain retry, then a deterministic
/// fallback summary when model generation still fails or stalls.
#[allow(clippy::too_many_arguments)]
pub(crate) fn generate_summary(
    handle: &SessionHandle,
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
    let max_attempts = targets.len().min(8);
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
        let result = crate::auxiliary::call_aux(
            handle,
            AuxTask::Compression,
            target.route_kind,
            &target.runtime,
            &target.provider,
            &request,
        );
        match result {
            Ok(response) => {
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
