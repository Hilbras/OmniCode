//! Usage accounting and budget evaluation (spec 0023e): per-session, per-turn
//! and per-agent token totals from durable events (assistant messages and
//! subagent completions), optional pricing, and hard-limit evaluation.

use std::collections::BTreeMap;

use omnicode_config::ModelPricing;
use omnicode_providers::Usage;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::errors::SdkResult;
use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// Budget scopes and limit kinds recorded in `budget_reached` payloads.
pub const SCOPE_SESSION: &str = "session";
pub const SCOPE_AGENT: &str = "agent";
pub const LIMIT_TOKENS: &str = "tokens";
pub const LIMIT_TURNS: &str = "turns";
pub const LIMIT_WALL_CLOCK: &str = "wall_clock";

/// Aggregated token usage for one scope (session, agent or turn).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageTotals {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_write_tokens: u64,
    /// Provider responses (assistant messages or subagent completions).
    #[serde(default)]
    pub requests: u64,
    /// Prompt turns (or child agent runs) attributed to this scope.
    #[serde(default)]
    pub turns: u64,
}

impl UsageTotals {
    /// Accumulate one provider usage record as one request.
    pub fn add_usage(&mut self, usage: &Usage) {
        self.input_tokens = self.input_tokens.saturating_add(usage.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(usage.output_tokens);
        self.cache_read_tokens = self
            .cache_read_tokens
            .saturating_add(usage.cache_read_tokens);
        self.cache_write_tokens = self
            .cache_write_tokens
            .saturating_add(usage.cache_write_tokens);
        self.requests = self.requests.saturating_add(1);
    }

    pub fn add(&mut self, other: &UsageTotals) {
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.cache_read_tokens = self
            .cache_read_tokens
            .saturating_add(other.cache_read_tokens);
        self.cache_write_tokens = self
            .cache_write_tokens
            .saturating_add(other.cache_write_tokens);
        self.requests = self.requests.saturating_add(other.requests);
        self.turns = self.turns.saturating_add(other.turns);
    }

    /// Prompt-side tokens across uncached and cached classes.
    pub fn prompt_tokens(&self) -> u64 {
        self.input_tokens
            .saturating_add(self.cache_read_tokens)
            .saturating_add(self.cache_write_tokens)
    }

    /// All billed tokens: prompt classes plus output.
    pub fn total_tokens(&self) -> u64 {
        self.prompt_tokens().saturating_add(self.output_tokens)
    }

    pub fn is_empty(&self) -> bool {
        self.requests == 0 && self.turns == 0 && self.total_tokens() == 0
    }

    pub fn cost_usd(&self, pricing: &ModelPricing) -> f64 {
        pricing.cost_usd(
            self.input_tokens,
            self.output_tokens,
            self.cache_read_tokens,
            self.cache_write_tokens,
        )
    }
}

/// Usage accounting report for one session.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageReport {
    pub session: UsageTotals,
    /// Per-agent totals (main agent plus completed subagents).
    pub agents: BTreeMap<String, UsageTotals>,
    /// Usage of the latest prompt turn.
    pub current_turn: UsageTotals,
    /// Usage per 1-based prompt turn.
    pub by_turn: Vec<UsageTotals>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}

fn usage_from_value(value: Option<&Value>) -> Option<Usage> {
    let value = value?;
    if value.is_null() {
        return None;
    }
    serde_json::from_value::<Usage>(value.clone()).ok()
}

/// Provider usage on an `assistant_message` or `agent_completed` payload.
pub fn usage_from_event(event: &SdkEvent) -> Option<Usage> {
    match event.kind.as_str() {
        "assistant_message" | "agent_completed" => usage_from_value(event.payload.get("usage")),
        _ => None,
    }
}

/// Session totals across durable events: main `assistant_message` usage plus
/// subagent `agent_completed` usage (cached token classes included) and the
/// count of `prompt_submitted` turns.
pub fn usage_totals(events: &[SdkEvent]) -> UsageTotals {
    let mut totals = UsageTotals::default();
    for event in events {
        match event.kind.as_str() {
            "prompt_submitted" => totals.turns = totals.turns.saturating_add(1),
            "assistant_message" => {
                if let Some(usage) = usage_from_value(event.payload.get("usage")) {
                    totals.add_usage(&usage);
                } else {
                    totals.requests = totals.requests.saturating_add(1);
                }
            }
            "agent_completed" => {
                if let Some(usage) = usage_from_value(event.payload.get("usage")) {
                    totals.add_usage(&usage);
                }
            }
            _ => {}
        }
    }
    totals
}

/// Totals attributed to one agent id: the main agent's own prompts and
/// assistant messages, or a subagent's completed runs.
pub fn usage_for_agent(events: &[SdkEvent], agent_id: &str) -> UsageTotals {
    let mut totals = UsageTotals::default();
    for event in events {
        if event.kind == "agent_completed"
            && event.payload.get("agent_id").and_then(Value::as_str) == Some(agent_id)
        {
            totals.turns = totals.turns.saturating_add(1);
            if let Some(usage) = usage_from_value(event.payload.get("usage")) {
                totals.add_usage(&usage);
            }
            continue;
        }
        if event.agent_id != agent_id {
            continue;
        }
        match event.kind.as_str() {
            "prompt_submitted" => totals.turns = totals.turns.saturating_add(1),
            "assistant_message" => {
                if let Some(usage) = usage_from_value(event.payload.get("usage")) {
                    totals.add_usage(&usage);
                } else {
                    totals.requests = totals.requests.saturating_add(1);
                }
            }
            _ => {}
        }
    }
    totals
}

/// Usage recorded within prompt turn `turn` (1-based `prompt_submitted`
/// index), including assistant messages and subagent completions in that turn.
pub fn turn_usage(events: &[SdkEvent], turn: u64) -> UsageTotals {
    let mut totals = UsageTotals::default();
    if turn == 0 {
        return totals;
    }
    let mut current = 0u64;
    for event in events {
        if event.kind == "prompt_submitted" {
            current = current.saturating_add(1);
            continue;
        }
        if current != turn {
            continue;
        }
        match event.kind.as_str() {
            "assistant_message" => {
                if let Some(usage) = usage_from_value(event.payload.get("usage")) {
                    totals.add_usage(&usage);
                } else {
                    totals.requests = totals.requests.saturating_add(1);
                }
            }
            "agent_completed" => {
                if let Some(usage) = usage_from_value(event.payload.get("usage")) {
                    totals.add_usage(&usage);
                }
            }
            _ => {}
        }
    }
    totals
}

/// Build the full usage report for `events` with optional pricing.
pub fn usage_report(events: &[SdkEvent], pricing: Option<&ModelPricing>) -> UsageReport {
    let session = usage_totals(events);
    let mut agents: BTreeMap<String, UsageTotals> = BTreeMap::new();
    let main = usage_for_agent(events, omnicode_session::MAIN_AGENT);
    if !main.is_empty() {
        agents.insert(omnicode_session::MAIN_AGENT.to_string(), main);
    }
    for event in events {
        if event.kind != "agent_completed" {
            continue;
        }
        let Some(agent_id) = event.payload.get("agent_id").and_then(Value::as_str) else {
            continue;
        };
        agents.insert(agent_id.to_string(), usage_for_agent(events, agent_id));
    }
    let by_turn: Vec<UsageTotals> = (1..=session.turns)
        .map(|turn| turn_usage(events, turn))
        .collect();
    let current_turn = by_turn.last().cloned().unwrap_or_default();
    let cost_usd = pricing
        .filter(|pricing| !pricing.is_empty())
        .map(|pricing| session.cost_usd(pricing));
    UsageReport {
        session,
        agents,
        current_turn,
        by_turn,
        cost_usd,
    }
}

pub use crate::usage_budget::{
    BudgetBreach, budget_facts, budget_lines, check_budget, turn_budget,
};

impl SessionHandle {
    /// Usage report for this session (reads `[budgets.pricing]` for optional cost).
    pub fn usage_report(&self) -> SdkResult<UsageReport> {
        let config = omnicode_config::read_file(&self.options.home.join("config.toml"))
            .ok()
            .flatten()
            .unwrap_or_default();
        let pricing = config.budgets.resolve().pricing;
        let events = self.events()?;
        Ok(usage_report(&events, pricing.as_ref()))
    }

    /// Session-wide usage totals.
    pub fn usage_totals(&self) -> SdkResult<UsageTotals> {
        Ok(usage_totals(&self.events()?))
    }

    /// Usage of one 1-based prompt turn.
    pub fn turn_usage(&self, turn: u64) -> SdkResult<UsageTotals> {
        Ok(turn_usage(&self.events()?, turn))
    }
}
