//! Model metadata resolution (spec 0029b).
//!
//! Merge order: per-alias override > catalog entry > preset/heuristic.
//! The SDK builds the override from `[models.<alias>]` (and the in-memory
//! `OMNICODE_MODEL_*` overlay) and the catalog entry from the local model
//! caches, then stores the resolved [`ModelInfo`] on the runtime/provider.

use crate::capabilities::{ModelCapability, model_capability};

/// Per-model overrides (`[models.<alias>]` / env model).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelOverrides {
    pub max_context_size: Option<u64>,
    pub max_output_size: Option<u64>,
    pub thinking_effort: Option<String>,
    pub capabilities: Option<Vec<String>>,
    pub reasoning_key: Option<String>,
    pub adaptive_thinking: Option<bool>,
    pub display_name: Option<String>,
}

/// Metadata learned from a model catalog/cache.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelCatalogEntry {
    pub context_window: Option<u64>,
    pub max_output: Option<u64>,
    pub capabilities: Option<Vec<String>>,
    pub reasoning_key: Option<String>,
    pub adaptive_thinking: Option<bool>,
    pub display_name: Option<String>,
}

/// Fully resolved metadata for one model alias.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: String,
    pub context_window: Option<u64>,
    pub max_output: Option<u64>,
    pub capabilities: ModelCapability,
    pub thinking: bool,
    pub reasoning_key: Option<String>,
    pub adaptive_thinking: Option<bool>,
    pub thinking_effort: Option<String>,
}

impl ModelInfo {
    /// Media capability view used by `ReadMediaFile` gating.
    pub fn media_capability(&self) -> ModelCapability {
        self.capabilities
    }
}

/// Whether the model family is a reasoning/thinking model (heuristic).
pub fn thinking_model(provider_id: &str, model_id: &str) -> bool {
    let lower = model_id.trim().to_ascii_lowercase();
    let base = lower.rsplit('/').next().unwrap_or(&lower);
    const MARKERS: &[&str] = &[
        "claude",
        "gpt-5",
        "o1",
        "o3",
        "o4",
        "gemini-2.5",
        "gemini-3",
        "deepseek-r1",
        "deepseek-reasoner",
        "reasoner",
        "qwq",
        "thinking",
        "magistral",
        "minimax-m2",
        "glm-4.6",
        "glm-5",
        "k2-thinking",
        "grok-4",
        "grok-code",
    ];
    if MARKERS.iter().any(|marker| base.contains(marker)) {
        return true;
    }
    provider_id
        .to_ascii_lowercase()
        .contains("openai-responses")
}

fn parse_capability_list(list: &[String]) -> (ModelCapability, bool) {
    let mut image_in = false;
    let mut video_in = false;
    let mut thinking = false;
    for raw in list {
        match raw.trim().to_ascii_lowercase().as_str() {
            "image_in" | "image" | "vision" => image_in = true,
            "video_in" | "video" => video_in = true,
            "thinking" | "reasoning" | "reason" => thinking = true,
            _ => {}
        }
    }
    (ModelCapability { image_in, video_in }, thinking)
}

/// Resolve metadata for one model with merge order
/// override > catalog > preset/heuristic.
pub fn resolve_model_info(
    provider_id: &str,
    model_id: &str,
    overrides: Option<&ModelOverrides>,
    catalog: Option<&ModelCatalogEntry>,
) -> ModelInfo {
    let heuristic_cap = model_capability(provider_id, model_id);
    let heuristic_thinking = thinking_model(provider_id, model_id);

    let (capabilities, thinking) =
        if let Some(list) = overrides.and_then(|o| o.capabilities.as_ref()) {
            parse_capability_list(list)
        } else if let Some(list) = catalog.and_then(|c| c.capabilities.as_ref()) {
            parse_capability_list(list)
        } else {
            (heuristic_cap, heuristic_thinking)
        };

    let context_window = overrides
        .and_then(|o| o.max_context_size)
        .or_else(|| catalog.and_then(|c| c.context_window));
    let max_output = overrides
        .and_then(|o| o.max_output_size)
        .or_else(|| catalog.and_then(|c| c.max_output));
    let thinking_effort = overrides.and_then(|o| o.thinking_effort.clone());
    let reasoning_key = overrides
        .and_then(|o| o.reasoning_key.clone())
        .or_else(|| catalog.and_then(|c| c.reasoning_key.clone()));
    let adaptive_thinking = overrides
        .and_then(|o| o.adaptive_thinking)
        .or_else(|| catalog.and_then(|c| c.adaptive_thinking));
    let display_name = overrides
        .and_then(|o| o.display_name.clone())
        .or_else(|| catalog.and_then(|c| c.display_name.clone()))
        .unwrap_or_else(|| model_id.to_string());

    ModelInfo {
        id: model_id.to_string(),
        display_name,
        context_window,
        max_output,
        capabilities,
        thinking,
        reasoning_key,
        adaptive_thinking,
        thinking_effort,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn override_beats_catalog_beats_preset() {
        let catalog = ModelCatalogEntry {
            context_window: Some(128_000),
            max_output: Some(8_192),
            capabilities: Some(vec!["image_in".into(), "thinking".into()]),
            reasoning_key: Some("reasoning_details".into()),
            adaptive_thinking: Some(false),
            display_name: Some("Catalog Name".into()),
        };
        let info = resolve_model_info("anthropic", "claude-unknown", None, Some(&catalog));
        assert_eq!(info.context_window, Some(128_000));
        assert_eq!(info.max_output, Some(8_192));
        assert_eq!(info.display_name, "Catalog Name");
        assert!(info.capabilities.image_in);
        assert!(!info.capabilities.video_in);
        assert!(info.thinking);
        assert_eq!(info.reasoning_key.as_deref(), Some("reasoning_details"));
        assert_eq!(info.adaptive_thinking, Some(false));

        let over = ModelOverrides {
            max_context_size: Some(200_000),
            max_output_size: Some(4_096),
            thinking_effort: Some("high".into()),
            capabilities: Some(vec!["thinking".into()]),
            reasoning_key: Some("reasoning_content".into()),
            adaptive_thinking: Some(true),
            display_name: Some("Override".into()),
        };
        let info = resolve_model_info("anthropic", "claude-unknown", Some(&over), Some(&catalog));
        assert_eq!(info.context_window, Some(200_000));
        assert_eq!(info.max_output, Some(4_096));
        assert_eq!(info.thinking_effort.as_deref(), Some("high"));
        assert!(!info.capabilities.image_in);
        assert!(info.thinking);
        assert_eq!(info.reasoning_key.as_deref(), Some("reasoning_content"));
        assert_eq!(info.adaptive_thinking, Some(true));
        assert_eq!(info.display_name, "Override");
    }

    #[test]
    fn heuristics_cover_preset_families() {
        let info = resolve_model_info("google", "gemini-2.5-pro", None, None);
        assert!(info.capabilities.image_in && info.capabilities.video_in);
        assert!(info.thinking);
        assert_eq!(info.display_name, "gemini-2.5-pro");
        let plain = resolve_model_info("local", "llama-3.3-70b", None, None);
        assert!(!plain.capabilities.any());
        assert!(!plain.thinking);
    }
}
