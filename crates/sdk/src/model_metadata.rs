//! Resolved model metadata for SDK runtimes (spec 0029b).
//!
//! Merge order: `[models.<alias>]` override (plus the in-memory
//! `OMNICODE_MODEL_*` overlay) > local catalog caches > preset/heuristics.
//! Context window also honors the legacy `[model].context_window` when no
//! per-model override is present.

use std::path::Path;

use omnicode_config::{Config, ModelOverrideSection};
use omnicode_providers::{ModelCatalogEntry, ModelInfo, ModelOverrides, resolve_model_info};

/// Look up the override entries for `provider/model` (exact key wins over a
/// bare model id).
pub fn overrides_for_alias(config: &Config, provider: &str, model: &str) -> ModelOverrides {
    let exact = format!("{provider}/{model}");
    let section: Option<&ModelOverrideSection> = config
        .models
        .get(&exact)
        .or_else(|| config.models.get(model));
    let mut overrides = section.map(to_overrides).unwrap_or_default();
    if overrides.max_context_size.is_none() && config.model.context_window > 0 {
        overrides.max_context_size = Some(config.model.context_window);
    }
    overrides
}

fn to_overrides(section: &ModelOverrideSection) -> ModelOverrides {
    ModelOverrides {
        max_context_size: section.max_context_size,
        max_output_size: section.max_output_size,
        thinking_effort: section.thinking_effort.clone(),
        capabilities: section.capabilities.clone(),
        reasoning_key: section.reasoning_key.clone(),
        adaptive_thinking: section.adaptive_thinking,
        display_name: section.display_name.clone(),
    }
}

fn catalog_entry(home: &Path, provider: &str, model: &str) -> ModelCatalogEntry {
    let alias = format!("{provider}/{model}");
    let context_window = crate::context_lengths::resolve_for_alias_with_override(home, &alias, 0)
        .map(|resolved| resolved.tokens);
    ModelCatalogEntry {
        context_window,
        max_output: None,
        capabilities: None,
        reasoning_key: None,
        adaptive_thinking: None,
        display_name: None,
    }
}

/// Resolve metadata for `provider/model` using config overrides, local caches
/// and provider heuristics.
pub fn resolve_for(config: &Config, home: &Path, provider: &str, model: &str) -> ModelInfo {
    let overrides = overrides_for_alias(config, provider, model);
    let catalog = catalog_entry(home, provider, model);
    let mut info = resolve_model_info(provider, model, Some(&overrides), Some(&catalog));
    if overrides.capabilities.is_none()
        && let Some(cached) = crate::media_runtime::cached_media_capability(home, provider, model)
    {
        info.capabilities = cached;
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrides_apply_and_legacy_context_window_fills_gap() {
        let mut config = Config::default();
        config.model.context_window = 64_000;
        config.models.insert(
            "anthropic/claude-sonnet-4-5".into(),
            ModelOverrideSection {
                max_context_size: Some(200_000),
                max_output_size: Some(8_192),
                thinking_effort: Some("high".into()),
                capabilities: Some(vec!["image_in".into(), "thinking".into()]),
                reasoning_key: Some("reasoning_content".into()),
                adaptive_thinking: Some(true),
                display_name: Some("Sonnet".into()),
            },
        );
        let home = tempfile::tempdir().unwrap();
        let info = resolve_for(&config, home.path(), "anthropic", "claude-sonnet-4-5");
        assert_eq!(info.context_window, Some(200_000));
        assert_eq!(info.max_output, Some(8_192));
        assert_eq!(info.thinking_effort.as_deref(), Some("high"));
        assert_eq!(info.display_name, "Sonnet");
        assert!(info.capabilities.image_in && info.thinking);

        let other = resolve_for(&config, home.path(), "anthropic", "claude-haiku");
        assert_eq!(other.context_window, Some(64_000));
    }
}
