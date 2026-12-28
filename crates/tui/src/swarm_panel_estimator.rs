//! Stateless port of the old `AgentSwarmProgressEstimator` (ticks, active
//! elapsed time, completed-sample prior, decayed local tool-call rate,
//! geometric interpolation). Rendering estimates the smoothed display ticks
//! from wall-clock time; raw ticks and timestamps live in `SwarmMember`.

use super::swarm_panel_model::{SwarmMember, SwarmPhase};

const RATE_WINDOW_MS: f64 = 45_000.0;
const WORKLOAD_SPREAD_FACTOR: f64 = 1.5;
const UNFINISHED_PROGRESS_CAP: f64 = 0.85;
const MAX_BOOST_GAIN: f64 = 0.75;
const RATE_TOOL_CONFIDENCE_SCALE: f64 = 4.0;
const BOOST_TOOL_CONFIDENCE_SCALE: f64 = 3.0;
const MIN_RATE_FACTOR: f64 = 0.25;

#[derive(Debug, Clone, Copy)]
pub(super) struct Prior {
    pub(super) completed_count: usize,
    pub(super) typical_total_ms: f64,
    pub(super) typical_tool_calls: f64,
    pub(super) typical_rate_per_ms: f64,
}

pub(super) fn start_work(member: &mut SwarmMember, now_ms: u64) {
    member.started_at_ms.get_or_insert(now_ms);
    finish_paused_interval(member, now_ms);
    if member.phase == SwarmPhase::Pending
        || member.phase == SwarmPhase::Queued
        || member.phase == SwarmPhase::Suspended
    {
        member.phase = SwarmPhase::Running;
    }
    member.terminal_at_ms = None;
}

pub(super) fn mark_started(member: &mut SwarmMember, now_ms: u64) {
    start_work(member, now_ms);
    if member.ticks == 0 {
        member.ticks = 1;
    }
}

pub(super) fn mark_queued(member: &mut SwarmMember, now_ms: u64) {
    if member.started_at_ms.is_none() || member.terminal_at_ms.is_some() {
        return;
    }
    member.paused_at_ms.get_or_insert(now_ms);
}

pub(super) fn record_tool_call(member: &mut SwarmMember, tool_call_id: &str, now_ms: u64) -> bool {
    start_work(member, now_ms);
    if member
        .seen_tool_call_ids
        .iter()
        .any(|id| id == tool_call_id)
    {
        return false;
    }
    member.seen_tool_call_ids.push(tool_call_id.to_string());
    member
        .tool_call_times_ms
        .push(active_elapsed_ms(member, now_ms));
    member.ticks = member.ticks.saturating_add(1);
    true
}

pub(super) fn finish_terminal(member: &mut SwarmMember, now_ms: u64) {
    finish_paused_interval(member, now_ms);
    member.terminal_at_ms = Some(now_ms);
}

fn finish_paused_interval(member: &mut SwarmMember, now_ms: u64) {
    if let Some(paused) = member.paused_at_ms.take() {
        member.paused_duration_ms = member
            .paused_duration_ms
            .saturating_add(now_ms.saturating_sub(paused));
    }
}

pub(super) fn active_elapsed_ms(member: &SwarmMember, now_ms: u64) -> u64 {
    let Some(started) = member.started_at_ms else {
        return 0;
    };
    let current_paused = member
        .paused_at_ms
        .map(|paused| now_ms.saturating_sub(paused))
        .unwrap_or(0);
    now_ms
        .saturating_sub(started)
        .saturating_sub(member.paused_duration_ms)
        .saturating_sub(current_paused)
}

pub(super) fn prior(members: &[SwarmMember]) -> Option<Prior> {
    let mut total_ms = Vec::new();
    let mut raw_ticks = Vec::new();
    let mut rates = Vec::new();
    for member in members {
        if member.phase != SwarmPhase::Completed {
            continue;
        }
        let (Some(started), Some(terminal)) = (member.started_at_ms, member.terminal_at_ms) else {
            continue;
        };
        if member.ticks == 0 || terminal <= started {
            continue;
        }
        let active = active_elapsed_ms(member, terminal);
        if active == 0 {
            continue;
        }
        total_ms.push(active as f64);
        raw_ticks.push(member.ticks as f64);
        rates.push((member.ticks as f64 + 0.5) / active as f64);
    }
    if total_ms.is_empty() {
        return None;
    }
    Some(Prior {
        completed_count: total_ms.len(),
        typical_total_ms: log_median(&total_ms),
        typical_tool_calls: log_median(&raw_ticks),
        typical_rate_per_ms: log_median(&rates),
    })
}

pub(super) fn display_ticks(
    member: &SwarmMember,
    prior: Option<&Prior>,
    capacity_ticks: f64,
    now_ms: u64,
) -> f64 {
    let raw_ticks = member.ticks as f64;
    if member.phase != SwarmPhase::Running || raw_ticks <= 0.0 {
        return raw_ticks;
    }
    let Some(prior) = prior else {
        return raw_ticks;
    };
    let capacity_ticks = capacity_ticks.max(1.0);
    let completed_confidence =
        confidence(prior.completed_count as f64, 1.0 + WORKLOAD_SPREAD_FACTOR);
    let estimated_total = estimate_total_tool_calls(member, prior, now_ms, completed_confidence);
    let estimated_progress = (raw_ticks / estimated_total).min(UNFINISHED_PROGRESS_CAP);
    let raw_progress = (raw_ticks / capacity_ticks).min(1.0);
    if estimated_progress <= raw_progress {
        return raw_ticks;
    }
    let tool_confidence = confidence(raw_ticks, BOOST_TOOL_CONFIDENCE_SCALE);
    let boost_gain = MAX_BOOST_GAIN * completed_confidence * tool_confidence;
    let target_progress = raw_progress + boost_gain * (estimated_progress - raw_progress);
    raw_ticks.max(target_progress * capacity_ticks)
}

fn estimate_total_tool_calls(
    member: &SwarmMember,
    prior: &Prior,
    now_ms: u64,
    completed_confidence: f64,
) -> f64 {
    let elapsed_ms = active_elapsed_ms(member, now_ms);
    let local_rate = local_rate_per_ms(member, elapsed_ms);
    let rate_weight = confidence(member.ticks as f64, RATE_TOOL_CONFIDENCE_SCALE);
    let clamped_local = local_rate.max(prior.typical_rate_per_ms * MIN_RATE_FACTOR);
    let rate_per_ms = geometric_interpolate(prior.typical_rate_per_ms, clamped_local, rate_weight);
    let total_ms = prior
        .typical_total_ms
        .max(elapsed_ms as f64 / UNFINISHED_PROGRESS_CAP);
    let estimated = rate_per_ms * total_ms;
    let lower = prior.typical_tool_calls / WORKLOAD_SPREAD_FACTOR;
    let upper = prior.typical_tool_calls * WORKLOAD_SPREAD_FACTOR;
    let bounded = estimated.clamp(lower, upper);
    let bounded = if (bounded - estimated).abs() > f64::EPSILON {
        geometric_interpolate(estimated, bounded, completed_confidence)
    } else {
        estimated
    };
    bounded
        .max(member.ticks as f64 / UNFINISHED_PROGRESS_CAP)
        .max(1.0)
}

fn local_rate_per_ms(member: &SwarmMember, elapsed_ms: u64) -> f64 {
    if elapsed_ms == 0 || member.tool_call_times_ms.is_empty() {
        return 0.0;
    }
    let elapsed = elapsed_ms as f64;
    let decayed_calls: f64 = member
        .tool_call_times_ms
        .iter()
        .map(|time| (-(elapsed - *time as f64).max(0.0) / RATE_WINDOW_MS).exp())
        .sum();
    let decayed_elapsed = RATE_WINDOW_MS * (1.0 - (-elapsed / RATE_WINDOW_MS).exp());
    if decayed_elapsed <= 0.0 {
        0.0
    } else {
        decayed_calls / decayed_elapsed
    }
}

fn confidence(count: f64, scale: f64) -> f64 {
    1.0 - (-count.max(0.0) / scale).exp()
}

fn geometric_interpolate(low: f64, high: f64, weight: f64) -> f64 {
    let low = low.max(f64::EPSILON);
    let high = high.max(f64::EPSILON);
    ((1.0 - weight) * low.ln() + weight * high.ln()).exp()
}

fn log_median(values: &[f64]) -> f64 {
    let mut logs: Vec<f64> = values
        .iter()
        .filter(|value| value.is_finite() && **value > 0.0)
        .map(|value| value.ln())
        .collect();
    if logs.is_empty() {
        return 1.0;
    }
    logs.sort_by(f64::total_cmp);
    let middle = logs.len() / 2;
    if logs.len() % 2 == 1 {
        logs[middle].exp()
    } else {
        ((logs[middle - 1] + logs[middle]) / 2.0).exp()
    }
}
