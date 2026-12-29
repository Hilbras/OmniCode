//! `[budgets]` configuration: session and per-agent token / turn / wall-clock
//! limits plus optional usage pricing (spec 0023e).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One scope's optional hard limits; absent or zero means unlimited.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BudgetLimitsSection {
    /// Cumulative token ceiling (input + output + cached tokens).
    pub max_tokens: Option<u64>,
    /// Turn ceiling (prompts started / agent runs).
    pub max_turns: Option<u64>,
    /// Wall-clock ceiling in seconds from session start.
    pub max_wall_clock_seconds: Option<u64>,
}

impl BudgetLimitsSection {
    pub fn is_empty(&self) -> bool {
        self.max_tokens.is_none()
            && self.max_turns.is_none()
            && self.max_wall_clock_seconds.is_none()
    }

    pub fn resolve(&self) -> BudgetLimits {
        BudgetLimits {
            max_tokens: self.max_tokens.filter(|v| *v > 0),
            max_turns: self.max_turns.filter(|v| *v > 0),
            max_wall_clock_ms: self
                .max_wall_clock_seconds
                .filter(|v| *v > 0)
                .map(|secs| secs.saturating_mul(1_000)),
        }
    }

    pub fn merge_from(&mut self, other: &BudgetLimitsSection) {
        if other.max_tokens.is_some() {
            self.max_tokens = other.max_tokens;
        }
        if other.max_turns.is_some() {
            self.max_turns = other.max_turns;
        }
        if other.max_wall_clock_seconds.is_some() {
            self.max_wall_clock_seconds = other.max_wall_clock_seconds;
        }
    }
}

/// Optional per-model-token pricing (USD per million tokens).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BudgetPricingSection {
    pub input_per_mtok: Option<f64>,
    pub output_per_mtok: Option<f64>,
    pub cache_read_per_mtok: Option<f64>,
    pub cache_write_per_mtok: Option<f64>,
}

impl BudgetPricingSection {
    pub fn is_empty(&self) -> bool {
        self.input_per_mtok.is_none()
            && self.output_per_mtok.is_none()
            && self.cache_read_per_mtok.is_none()
            && self.cache_write_per_mtok.is_none()
    }

    pub fn resolve(&self) -> ModelPricing {
        ModelPricing {
            input_per_mtok: positive_f64(self.input_per_mtok),
            output_per_mtok: positive_f64(self.output_per_mtok),
            cache_read_per_mtok: positive_f64(self.cache_read_per_mtok),
            cache_write_per_mtok: positive_f64(self.cache_write_per_mtok),
        }
    }

    pub fn merge_from(&mut self, other: &BudgetPricingSection) {
        if other.input_per_mtok.is_some() {
            self.input_per_mtok = other.input_per_mtok;
        }
        if other.output_per_mtok.is_some() {
            self.output_per_mtok = other.output_per_mtok;
        }
        if other.cache_read_per_mtok.is_some() {
            self.cache_read_per_mtok = other.cache_read_per_mtok;
        }
        if other.cache_write_per_mtok.is_some() {
            self.cache_write_per_mtok = other.cache_write_per_mtok;
        }
    }
}

fn positive_f64(value: Option<f64>) -> f64 {
    match value {
        Some(v) if v.is_finite() && v > 0.0 => v,
        _ => 0.0,
    }
}

/// `[budgets]` config table.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BudgetsSection {
    pub session: BudgetLimitsSection,
    pub agent: BudgetLimitsSection,
    pub pricing: Option<BudgetPricingSection>,
}

impl BudgetsSection {
    pub fn is_empty(&self) -> bool {
        self.session.is_empty()
            && self.agent.is_empty()
            && self
                .pricing
                .as_ref()
                .is_none_or(BudgetPricingSection::is_empty)
    }

    pub fn resolve(&self) -> ResolvedBudgetsConfig {
        ResolvedBudgetsConfig {
            session: self.session.resolve(),
            agent: self.agent.resolve(),
            pricing: self
                .pricing
                .as_ref()
                .filter(|p| !p.is_empty())
                .map(BudgetPricingSection::resolve),
        }
    }

    pub fn merge_from(&mut self, other: &BudgetsSection) {
        self.session.merge_from(&other.session);
        self.agent.merge_from(&other.agent);
        match (&mut self.pricing, &other.pricing) {
            (Some(mine), Some(theirs)) => mine.merge_from(theirs),
            (mine, Some(theirs)) => *mine = Some(theirs.clone()),
            _ => {}
        }
    }
}

/// Resolved hard limits for one scope (`None` = unlimited).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetLimits {
    pub max_tokens: Option<u64>,
    pub max_turns: Option<u64>,
    pub max_wall_clock_ms: Option<u64>,
}

impl BudgetLimits {
    pub fn is_empty(&self) -> bool {
        self.max_tokens.is_none() && self.max_turns.is_none() && self.max_wall_clock_ms.is_none()
    }
}

/// Resolved pricing in USD per million tokens (0 = unpriced class).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelPricing {
    pub input_per_mtok: f64,
    pub output_per_mtok: f64,
    pub cache_read_per_mtok: f64,
    pub cache_write_per_mtok: f64,
}

impl ModelPricing {
    pub fn is_empty(&self) -> bool {
        self.input_per_mtok == 0.0
            && self.output_per_mtok == 0.0
            && self.cache_read_per_mtok == 0.0
            && self.cache_write_per_mtok == 0.0
    }

    /// Cost in USD for the given token classes.
    pub fn cost_usd(
        &self,
        input_tokens: u64,
        output_tokens: u64,
        cache_read_tokens: u64,
        cache_write_tokens: u64,
    ) -> f64 {
        (input_tokens as f64 * self.input_per_mtok
            + output_tokens as f64 * self.output_per_mtok
            + cache_read_tokens as f64 * self.cache_read_per_mtok
            + cache_write_tokens as f64 * self.cache_write_per_mtok)
            / 1_000_000.0
    }
}

/// Resolved `[budgets]` configuration.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ResolvedBudgetsConfig {
    pub session: BudgetLimits,
    pub agent: BudgetLimits,
    pub pricing: Option<ModelPricing>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_resolve_to_unlimited() {
        let resolved = BudgetsSection::default().resolve();
        assert!(resolved.session.is_empty());
        assert!(resolved.agent.is_empty());
        assert!(resolved.pricing.is_none());
        assert!(BudgetsSection::default().is_empty());
    }

    #[test]
    fn limits_resolve_and_zero_is_unlimited() {
        let section = BudgetsSection {
            session: BudgetLimitsSection {
                max_tokens: Some(1000),
                max_turns: Some(0),
                max_wall_clock_seconds: Some(2),
            },
            ..Default::default()
        };
        let resolved = section.resolve();
        assert_eq!(resolved.session.max_tokens, Some(1000));
        assert_eq!(resolved.session.max_turns, None);
        assert_eq!(resolved.session.max_wall_clock_ms, Some(2000));
        assert!(!section.is_empty());
    }

    #[test]
    fn pricing_cost_math() {
        let pricing = ModelPricing {
            input_per_mtok: 3.0,
            output_per_mtok: 15.0,
            cache_read_per_mtok: 0.3,
            cache_write_per_mtok: 3.75,
        };
        let cost = pricing.cost_usd(1_000_000, 100_000, 500_000, 200_000);
        assert!((cost - (3.0 + 1.5 + 0.15 + 0.75)).abs() < 1e-9, "{cost}");
    }
}
