//! `[models.<alias>]` per-model overrides (spec 0029b).
//!
//! Keyed by model alias (`provider/model` or a bare model id). Resolution
//! order is override > catalog > preset/heuristic; layers merge field-wise
//! (managed replaces the whole map).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One model alias's override fields.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ModelOverrideSection {
    /// Context window override in tokens.
    pub max_context_size: Option<u64>,
    /// Maximum output tokens override.
    pub max_output_size: Option<u64>,
    /// Default thinking effort override (`low`/`medium`/`high`/...).
    pub thinking_effort: Option<String>,
    /// Capability list override (e.g. `["image_in", "thinking"]`).
    pub capabilities: Option<Vec<String>>,
    /// OpenAI-compatible reasoning field override (`reasoning_content`,
    /// `reasoning_details`, `reasoning`, or a custom key).
    pub reasoning_key: Option<String>,
    /// Whether Anthropic adaptive thinking is supported (`thinking: adaptive`).
    pub adaptive_thinking: Option<bool>,
    /// Human-readable display name override.
    pub display_name: Option<String>,
}

impl ModelOverrideSection {
    pub fn is_empty(&self) -> bool {
        self.max_context_size.is_none()
            && self.max_output_size.is_none()
            && self.thinking_effort.is_none()
            && self.capabilities.is_none()
            && self.reasoning_key.is_none()
            && self.adaptive_thinking.is_none()
            && self.display_name.is_none()
    }

    pub fn merge_from(&mut self, other: &ModelOverrideSection) {
        if other.max_context_size.is_some() {
            self.max_context_size = other.max_context_size;
        }
        if other.max_output_size.is_some() {
            self.max_output_size = other.max_output_size;
        }
        if other.thinking_effort.is_some() {
            self.thinking_effort = other.thinking_effort.clone();
        }
        if other.capabilities.is_some() {
            self.capabilities = other.capabilities.clone();
        }
        if other.reasoning_key.is_some() {
            self.reasoning_key = other.reasoning_key.clone();
        }
        if other.adaptive_thinking.is_some() {
            self.adaptive_thinking = other.adaptive_thinking;
        }
        if other.display_name.is_some() {
            self.display_name = other.display_name.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn override_empty_and_merge() {
        let mut target = ModelOverrideSection {
            max_context_size: Some(100_000),
            display_name: Some("Old".into()),
            ..Default::default()
        };
        assert!(!target.is_empty());
        assert!(ModelOverrideSection::default().is_empty());
        target.merge_from(&ModelOverrideSection {
            max_context_size: Some(200_000),
            reasoning_key: Some("reasoning".into()),
            ..Default::default()
        });
        assert_eq!(target.max_context_size, Some(200_000));
        assert_eq!(target.display_name.as_deref(), Some("Old"));
        assert_eq!(target.reasoning_key.as_deref(), Some("reasoning"));
    }
}
