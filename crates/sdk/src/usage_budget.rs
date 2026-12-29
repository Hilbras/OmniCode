//! Budget limit evaluation and reporting (spec 0023e), kept out of `usage.rs`.

use omnicode_config::{BudgetLimits, ResolvedBudgetsConfig};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::events::SdkEvent;
use crate::usage::{
    LIMIT_TOKENS, LIMIT_TURNS, LIMIT_WALL_CLOCK, SCOPE_AGENT, SCOPE_SESSION, UsageTotals,
    usage_for_agent, usage_totals,
};

/// Hard-limit breach reported in a durable `budget_reached` payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetBreach {
    pub scope: String,
    pub limit: String,
    pub used: u64,
    pub limit_value: u64,
}

impl BudgetBreach {
    pub fn payload(&self) -> Value {
        json!({
            "scope": self.scope,
            "limit": self.limit,
            "used": self.used,
            "limit_value": self.limit_value,
        })
    }
}

/// Check `totals` against `limits` at `now_ms` (session started at
/// `started_at_ms`). Orders tokens, turns, then wall clock.
pub fn check_budget(
    scope: &str,
    limits: &BudgetLimits,
    totals: &UsageTotals,
    started_at_ms: i64,
    now_ms: i64,
) -> Option<BudgetBreach> {
    let tokens = totals.total_tokens();
    if let Some(max) = limits.max_tokens
        && tokens >= max
    {
        return Some(BudgetBreach {
            scope: scope.to_string(),
            limit: LIMIT_TOKENS.to_string(),
            used: tokens,
            limit_value: max,
        });
    }
    if let Some(max) = limits.max_turns
        && totals.turns >= max
    {
        return Some(BudgetBreach {
            scope: scope.to_string(),
            limit: LIMIT_TURNS.to_string(),
            used: totals.turns,
            limit_value: max,
        });
    }
    if let Some(max) = limits.max_wall_clock_ms {
        let elapsed = now_ms.saturating_sub(started_at_ms).max(0) as u64;
        if elapsed >= max {
            return Some(BudgetBreach {
                scope: scope.to_string(),
                limit: LIMIT_WALL_CLOCK.to_string(),
                used: elapsed,
                limit_value: max,
            });
        }
    }
    None
}

fn earliest_ts(events: &[SdkEvent], fallback: i64) -> i64 {
    events.first().map(|event| event.ts).unwrap_or(fallback)
}

/// Per-turn budget for an upcoming main-agent turn, derived from the session
/// totals and the main agent's own totals in `events_before`.
pub fn turn_budget(
    budgets: &ResolvedBudgetsConfig,
    events_before: &[SdkEvent],
    now_ms: i64,
) -> Option<omnicode_agent::TurnBudget> {
    let session_usage = usage_totals(events_before);
    let main_usage = usage_for_agent(events_before, omnicode_session::MAIN_AGENT);
    let started_at = earliest_ts(events_before, now_ms);
    let elapsed = now_ms.saturating_sub(started_at).max(0) as u64;
    let mut tokens: Option<(u64, omnicode_agent::BudgetLimit)> = None;
    for (scope, max, spent) in [
        (
            SCOPE_SESSION,
            budgets.session.max_tokens,
            session_usage.total_tokens(),
        ),
        (
            SCOPE_AGENT,
            budgets.agent.max_tokens,
            main_usage.total_tokens(),
        ),
    ] {
        if let Some(max) = max {
            let remaining = max.saturating_sub(spent);
            let candidate = omnicode_agent::BudgetLimit {
                scope: scope.to_string(),
                limit_value: max,
                base: spent,
            };
            if tokens.as_ref().is_none_or(|(best, _)| remaining < *best) {
                tokens = Some((remaining, candidate));
            }
        }
    }
    let mut wall: Option<(u64, omnicode_agent::BudgetLimit)> = None;
    for (scope, max) in [
        (SCOPE_SESSION, budgets.session.max_wall_clock_ms),
        (SCOPE_AGENT, budgets.agent.max_wall_clock_ms),
    ] {
        if let Some(max) = max {
            let remaining = max.saturating_sub(elapsed);
            let candidate = omnicode_agent::BudgetLimit {
                scope: scope.to_string(),
                limit_value: max,
                base: elapsed,
            };
            if wall.as_ref().is_none_or(|(best, _)| remaining < *best) {
                wall = Some((remaining, candidate));
            }
        }
    }
    let budget = omnicode_agent::TurnBudget {
        tokens: tokens.map(|(_, limit)| limit),
        wall_clock_ms: wall.map(|(_, limit)| limit),
    };
    (budget.tokens.is_some() || budget.wall_clock_ms.is_some()).then_some(budget)
}

/// JSON facts for `GetContextRemaining` describing configured budgets.
pub fn budget_facts(
    budgets: &ResolvedBudgetsConfig,
    events: &[SdkEvent],
    now_ms: i64,
) -> Option<Value> {
    if budgets.session.is_empty() && budgets.agent.is_empty() {
        return None;
    }
    let started_at = earliest_ts(events, now_ms);
    let elapsed = now_ms.saturating_sub(started_at).max(0) as u64;
    let session_usage = usage_totals(events);
    let main_usage = usage_for_agent(events, omnicode_session::MAIN_AGENT);
    let mut out = serde_json::Map::new();
    for (scope, limits, totals) in [
        (SCOPE_SESSION, budgets.session, &session_usage),
        (SCOPE_AGENT, budgets.agent, &main_usage),
    ] {
        let mut entry = serde_json::Map::new();
        if let Some(max) = limits.max_tokens {
            let used = totals.total_tokens();
            entry.insert(
                LIMIT_TOKENS.to_string(),
                json!({"used": used, "limit": max, "remaining": max.saturating_sub(used)}),
            );
        }
        if let Some(max) = limits.max_turns {
            entry.insert(
                LIMIT_TURNS.to_string(),
                json!({"used": totals.turns, "limit": max, "remaining": max.saturating_sub(totals.turns)}),
            );
        }
        if let Some(max) = limits.max_wall_clock_ms {
            entry.insert(
                LIMIT_WALL_CLOCK.to_string(),
                json!({"used": elapsed, "limit": max, "remaining": max.saturating_sub(elapsed)}),
            );
        }
        if !entry.is_empty() {
            out.insert(scope.to_string(), Value::Object(entry));
        }
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

/// Human-readable budget status lines for `/usage` (empty when unconfigured).
pub fn budget_lines(
    budgets: &ResolvedBudgetsConfig,
    events: &[SdkEvent],
    now_ms: i64,
) -> Vec<String> {
    let Some(facts) = budget_facts(budgets, events, now_ms) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    for scope in [SCOPE_SESSION, SCOPE_AGENT] {
        let Some(entry) = facts.get(scope) else {
            continue;
        };
        for (kind, label) in [
            (LIMIT_TOKENS, "tokens"),
            (LIMIT_TURNS, "turns"),
            (LIMIT_WALL_CLOCK, "wall clock"),
        ] {
            let Some(value) = entry.get(kind) else {
                continue;
            };
            let used = value.get("used").and_then(Value::as_u64).unwrap_or(0);
            let limit = value.get("limit").and_then(Value::as_u64).unwrap_or(0);
            let remaining = value.get("remaining").and_then(Value::as_u64).unwrap_or(0);
            if kind == LIMIT_WALL_CLOCK {
                lines.push(format!(
                    "  {scope} {label}: {}s / {}s ({}s left)",
                    used / 1000,
                    limit / 1000,
                    remaining / 1000
                ));
            } else {
                lines.push(format!(
                    "  {scope} {label}: {used} / {limit} ({remaining} left)"
                ));
            }
        }
    }
    lines
}
