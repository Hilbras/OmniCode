//! Dual-layer compression thresholds (spec 0045a): usage-anchored effective
//! token accounting, agent compressor ratio (per-model), gateway/session
//! hygiene safety net, small-window rules, deferral to real usage and the
//! provider-overflow failure cooldown.

use std::collections::BTreeMap;

use omnicode_config::ResolvedCompactionConfig;
use omnicode_providers::Message;
use serde::{Deserialize, Serialize};

pub use crate::compaction_cooldown::{
    COOLDOWN_NOTE_KEY, OverflowCooldown, active_overflow_cooldown, clear_overflow_cooldown,
    is_context_overflow_error, latest_overflow_cooldown, record_overflow_cooldown,
};
use crate::compaction_core::estimate_tokens_for_messages;
use crate::events::SdkEvent;
use crate::usage_anchor;

/// Models under this context window use the raised small-window ratio floor.
pub const SMALL_WINDOW_LIMIT: u64 = 512_000;
/// Small-window trigger floor (>= 75% for windows under 512K).
pub const SMALL_WINDOW_RATIO: f64 = 0.75;
/// Trigger cap (85% of the window) when the minimum-context floor binds.
pub const THRESHOLD_CAP_RATIO: f64 = 0.85;
/// Hygiene layer only fires once the history has at least this many messages.
pub const HYGIENE_MIN_HISTORY: usize = 4;

/// Which compression layer a gate decision belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThresholdLayer {
    /// Agent compressor (default 50%, per-model override).
    Agent,
    /// Gateway/session hygiene safety net (85%, history >= 4).
    Hygiene,
}

/// Where the effective token figure came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenSource {
    /// Provider-reported usage anchor + rough delta since the response.
    Anchor,
    /// Whole-history heuristic estimate.
    Heuristic,
}

/// Derived trigger math for one layer/model/window.
#[derive(Debug, Clone, PartialEq)]
pub struct TriggerThreshold {
    pub layer: ThresholdLayer,
    pub provider: String,
    pub model: String,
    pub window_tokens: u64,
    pub base_ratio: f64,
    pub effective_ratio: f64,
    pub threshold_tokens: u64,
    pub protect_first: usize,
    pub protect_last: usize,
}

/// Combined decision from both compression layers.
#[derive(Debug, Clone, PartialEq)]
pub struct CompressionGate {
    pub due: bool,
    pub layer: Option<ThresholdLayer>,
    pub tokens: u64,
    pub source: TokenSource,
    pub agent: TriggerThreshold,
    pub hygiene: TriggerThreshold,
    pub deferred: bool,
    pub cooldown: Option<OverflowCooldown>,
}

/// Resolve the per-model trigger ratio: the longest matching substring key
/// wins; `<provider>:<substr>` keys apply only on that provider and break ties
/// against a bare key of the same length.
pub fn resolve_model_ratio(
    default_ratio: f64,
    thresholds: &BTreeMap<String, f64>,
    provider: &str,
    model: &str,
) -> f64 {
    if thresholds.is_empty() || model.is_empty() {
        return default_ratio;
    }
    let provider = provider.trim().to_ascii_lowercase();
    let mut best: Option<((usize, u8), &String)> = None;
    for key in thresholds.keys() {
        let (rank, phrase) = match key.split_once(':') {
            Some((scope, substr)) => {
                if scope.trim().to_ascii_lowercase() != provider || substr.is_empty() {
                    continue;
                }
                ((substr.chars().count(), 1u8), substr)
            }
            None => {
                if key.is_empty() {
                    continue;
                }
                ((key.chars().count(), 0u8), key.as_str())
            }
        };
        if !model.contains(phrase) {
            continue;
        }
        if best.is_none_or(|(existing, _)| rank > existing) {
            best = Some((rank, key));
        }
    }
    best.and_then(|(_, key)| thresholds.get(key).copied())
        .filter(|ratio| ratio.is_finite() && *ratio > 0.0 && *ratio <= 1.0)
        .unwrap_or(default_ratio)
}

/// Raise-only small-window floor: windows under 512K trigger at >= 75%.
pub fn effective_trigger_ratio(window_tokens: u64, base_ratio: f64) -> f64 {
    if window_tokens > 0 && window_tokens < SMALL_WINDOW_LIMIT {
        base_ratio.max(SMALL_WINDOW_RATIO)
    } else {
        base_ratio
    }
}

/// Trigger token count: `floor(window * effective_ratio)` floored at
/// `min_context`, with the floor capped at 85% of the window so small windows
/// can still fire; a percentage at/above the window resolves to the 85% cap.
pub fn threshold_tokens(window_tokens: u64, effective_ratio: f64, min_context: u64) -> u64 {
    if window_tokens == 0 {
        return 0;
    }
    let pct_value = (window_tokens as f64 * effective_ratio).floor() as u64;
    let trigger_cap = (window_tokens as f64 * THRESHOLD_CAP_RATIO).floor() as u64;
    let mut threshold = pct_value.max(min_context);
    if threshold > pct_value && threshold > trigger_cap {
        threshold = pct_value.max(trigger_cap);
    }
    if threshold >= window_tokens {
        threshold = trigger_cap.min(window_tokens.saturating_sub(1)).max(1);
    }
    threshold
}

/// Derive the agent compressor threshold for one model/window.
pub fn derive_agent_threshold(
    config: &ResolvedCompactionConfig,
    provider: &str,
    model: &str,
    window_tokens: u64,
) -> TriggerThreshold {
    let base_ratio = resolve_model_ratio(
        config.trigger_ratio,
        &config.model_thresholds,
        provider,
        model,
    );
    let effective_ratio = effective_trigger_ratio(window_tokens, base_ratio);
    TriggerThreshold {
        layer: ThresholdLayer::Agent,
        provider: provider.to_string(),
        model: model.to_string(),
        window_tokens,
        base_ratio,
        effective_ratio,
        threshold_tokens: threshold_tokens(window_tokens, effective_ratio, config.min_context),
        protect_first: config.protect_first,
        protect_last: config.protect_last,
    }
}

/// Derive the gateway/session hygiene safety-net threshold.
pub fn derive_hygiene_threshold(
    config: &ResolvedCompactionConfig,
    window_tokens: u64,
) -> TriggerThreshold {
    let base_ratio = config.hygiene_ratio;
    let effective_ratio = effective_trigger_ratio(window_tokens, base_ratio);
    TriggerThreshold {
        layer: ThresholdLayer::Hygiene,
        provider: String::new(),
        model: String::new(),
        window_tokens,
        base_ratio,
        effective_ratio,
        threshold_tokens: threshold_tokens(window_tokens, effective_ratio, config.min_context),
        protect_first: config.protect_first,
        protect_last: config.protect_last,
    }
}

/// Protected head/tail bounds: returns `(head_len, tail_start)` for a history
/// of `message_count` messages; the compactable middle is `[head_len..tail_start]`.
pub fn protected_bounds(
    message_count: usize,
    protect_first: usize,
    protect_last: usize,
) -> (usize, usize) {
    let head = protect_first.min(message_count);
    let tail_start = message_count.saturating_sub(protect_last).max(head);
    (head, tail_start)
}

/// Effective context tokens: prefer the usage anchor, else the whole-history
/// heuristic estimate.
pub fn effective_tokens(events: &[SdkEvent], history: &[Message]) -> (u64, TokenSource) {
    if let Some(tokens) = usage_anchor::anchored_tokens(events, history) {
        return (tokens, TokenSource::Anchor);
    }
    (
        estimate_tokens_for_messages(history),
        TokenSource::Heuristic,
    )
}

fn defer_rough(events: &[SdkEvent], history: &[Message], threshold_tokens: u64) -> bool {
    if history.is_empty() || threshold_tokens == 0 {
        return false;
    }
    let (tokens, source) = effective_tokens(events, history);
    if source == TokenSource::Anchor || tokens < threshold_tokens {
        return false;
    }
    // Right after compaction the last real reading is stale: wait one request.
    if usage_anchor::awaiting_real_usage_after_compaction(events) {
        return true;
    }
    // Provider proven to omit usage: heuristic stays the only signal.
    if usage_anchor::provider_omits_usage(events) {
        return false;
    }
    // A recent real reading already over threshold means compress now.
    if let Some(real) = usage_anchor::last_real_usage_tokens(events)
        && real >= threshold_tokens
    {
        return false;
    }
    true
}

/// True when a whole-context rough estimate over threshold must wait one
/// request for the provider's real usage. Anchored figures never defer;
/// providers that omit usage, or a real reading already over threshold, do not
/// defer either.
pub fn should_defer_preflight_to_real_usage(
    events: &[SdkEvent],
    history: &[Message],
    config: &ResolvedCompactionConfig,
    provider: &str,
    model: &str,
    window_tokens: u64,
) -> bool {
    let threshold = derive_agent_threshold(config, provider, model, window_tokens);
    defer_rough(events, history, threshold.threshold_tokens)
}

/// Evaluate both compression layers at `now_ms`.
pub fn evaluate_gate(
    events: &[SdkEvent],
    history: &[Message],
    config: &ResolvedCompactionConfig,
    provider: &str,
    model: &str,
    window_tokens: u64,
    now_ms: i64,
) -> CompressionGate {
    let agent = derive_agent_threshold(config, provider, model, window_tokens);
    let hygiene = derive_hygiene_threshold(config, window_tokens);
    let (tokens, source) = effective_tokens(events, history);
    let cooldown = active_overflow_cooldown(events, now_ms);
    if window_tokens == 0 || cooldown.is_some() {
        return CompressionGate {
            due: false,
            layer: None,
            tokens,
            source,
            agent,
            hygiene,
            deferred: false,
            cooldown,
        };
    }
    let over_agent = tokens >= agent.threshold_tokens;
    let mut deferred = false;
    let agent_due = if over_agent {
        if source == TokenSource::Anchor {
            true
        } else if defer_rough(events, history, agent.threshold_tokens) {
            deferred = true;
            false
        } else {
            true
        }
    } else {
        false
    };
    let hygiene_due = history.len() >= HYGIENE_MIN_HISTORY && tokens >= hygiene.threshold_tokens;
    let layer = if agent_due {
        Some(ThresholdLayer::Agent)
    } else if hygiene_due {
        Some(ThresholdLayer::Hygiene)
    } else {
        None
    };
    CompressionGate {
        due: layer.is_some(),
        layer,
        tokens,
        source,
        agent,
        hygiene,
        deferred,
        cooldown: None,
    }
}
