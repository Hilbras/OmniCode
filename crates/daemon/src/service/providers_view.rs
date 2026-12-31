//! Provider and model views (spec 0025d R36–R37): derived provider listings,
//! the offline model catalog and each provider's known models. `providers.rs`
//! owns the runtime check, discovery and refresh operations.

use std::path::Path;

use omnicode_config::layered::Layered;
use omnicode_config::{Config, ProviderEntry};
use omnicode_egress::resolve_api_keys;
use omnicode_providers::presets::PRESETS;
use omnicode_providers::{AuthStyle, Wire, infer_wire, preset};
use omnicode_sdk::policy_gate::PolicyGate;

use crate::models::{ModelRef, ModelsCatalog, ProviderModels, ProviderView, ProvidersResponse};

pub(crate) fn wire_name(wire: &Wire) -> &'static str {
    match wire {
        Wire::OpenAiChat => "openai-chat",
        Wire::OpenAiResponses => "openai-responses",
        Wire::Anthropic => "anthropic",
        Wire::GoogleGenAi => "google-genai",
        Wire::VertexAi => "vertex-ai",
    }
}

pub(crate) fn auth_name(auth: &AuthStyle) -> &'static str {
    match auth {
        AuthStyle::Bearer => "bearer",
        AuthStyle::ApiKey => "api_key",
        AuthStyle::CustomHeader => "custom_header",
        AuthStyle::None => "none",
    }
}

fn env_names(id: &str, entry: Option<&ProviderEntry>) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(entry) = entry {
        names.extend(
            entry
                .api_key_env
                .iter()
                .chain(entry.api_key_envs.iter())
                .filter(|env| !env.trim().is_empty())
                .cloned(),
        );
    }
    if names.is_empty()
        && let Some(preset) = preset(id)
    {
        names.push(preset.api_key_env.to_string());
    }
    names
}

/// A preset entry materialized into `[providers.<id>]` defaults.
pub(crate) fn preset_entry(preset: &omnicode_providers::presets::ProviderPreset) -> ProviderEntry {
    ProviderEntry {
        base_url: preset.base_url.to_string(),
        auth: auth_name(&preset.auth).to_string(),
        header: preset.auth_header.map(str::to_string),
        api_key_env: Some(preset.api_key_env.to_string()),
        ..ProviderEntry::default()
    }
}

pub(crate) fn view(
    id: &str,
    entry: Option<&ProviderEntry>,
    config: &Config,
    home: &Path,
) -> ProviderView {
    let preset = preset(id);
    let base_url = entry
        .map(|e| e.base_url.trim())
        .filter(|url| !url.is_empty())
        .map(str::to_string)
        .or_else(|| preset.map(|p| p.base_url.to_string()))
        .unwrap_or_default();
    let first = entry
        .and_then(|e| e.models.first().map(String::as_str))
        .or_else(|| preset.and_then(|p| p.models.first().copied()))
        .unwrap_or("");
    let wire = entry
        .and_then(|e| e.wire.as_deref())
        .filter(|wire| !wire.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| wire_name(&infer_wire(id, &base_url, first)).to_string());
    let auth = entry
        .map(|e| e.auth.trim())
        .filter(|auth| !auth.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            preset
                .map(|p| auth_name(&p.auth))
                .unwrap_or("bearer")
                .to_string()
        });
    let header = entry
        .and_then(|e| e.header.clone())
        .or_else(|| preset.and_then(|p| p.auth_header.map(str::to_string)));
    let api_key_env = entry
        .and_then(|e| e.api_key_env.clone())
        .or_else(|| preset.map(|p| p.api_key_env.to_string()));
    let models = entry
        .filter(|e| !e.models.is_empty())
        .map(|e| e.models.clone())
        .unwrap_or_else(|| {
            preset
                .map(|p| p.models.iter().map(|m| m.to_string()).collect())
                .unwrap_or_default()
        });
    let has_key = !resolve_api_keys(id, &env_names(id, entry), Some(home)).is_empty();
    let denied = !PolicyGate::from_config(config).provider_use(id);
    ProviderView {
        id: id.to_string(),
        label: preset
            .map(|p| p.label.to_string())
            .unwrap_or_else(|| id.to_string()),
        base_url,
        wire,
        auth,
        header,
        api_key_env,
        models,
        preset: preset.is_some(),
        configured: entry.is_some(),
        has_key,
        denied,
    }
}

/// Every vendor preset plus every configured entry (entries win for presets).
pub fn list(layered: &Layered, home: &Path) -> ProvidersResponse {
    let config = &layered.effective;
    let mut ids: Vec<String> = PRESETS.iter().map(|p| p.id.to_string()).collect();
    for id in config.providers.keys() {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    let providers = ids
        .iter()
        .map(|id| view(id, config.providers.get(id), config, home))
        .collect();
    ProvidersResponse {
        providers,
        managed: layered.is_managed("providers"),
    }
}

/// The offline model catalog: preset models and configured entries.
pub fn catalog(config: &Config) -> ModelsCatalog {
    let default = (!config.model.provider.is_empty() && !config.model.model.is_empty())
        .then(|| format!("{}/{}", config.model.provider, config.model.model));
    let mut ids: Vec<String> = PRESETS.iter().map(|p| p.id.to_string()).collect();
    for id in config.providers.keys() {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    let providers = ids
        .into_iter()
        .map(|id| {
            let models = config
                .providers
                .get(&id)
                .filter(|e| !e.models.is_empty())
                .map(|e| e.models.clone())
                .unwrap_or_else(|| {
                    preset(&id)
                        .map(|p| p.models.iter().map(|m| m.to_string()).collect())
                        .unwrap_or_default()
                });
            ProviderModels {
                models: models
                    .into_iter()
                    .map(|model| ModelRef {
                        alias: format!("{id}/{model}"),
                        id: model,
                    })
                    .collect(),
                id,
            }
        })
        .collect();
    ModelsCatalog { default, providers }
}

/// Known model ids of one provider (configured entry, else preset), `None`
/// when the id is neither configured nor a preset.
pub fn models_for(config: &Config, id: &str) -> Option<Vec<String>> {
    catalog(config)
        .providers
        .into_iter()
        .find(|provider| provider.id == id)
        .map(|provider| provider.models.into_iter().map(|model| model.id).collect())
}

/// Resolve the provider with the first configured (or the given) model exactly
/// as a turn would; the error text is the SDK's own (already key-free).
#[cfg(test)]
mod tests {
    use super::*;
    use omnicode_config::ProviderEntry;

    #[test]
    fn catalog_lists_presets_then_entries_and_the_default_alias() {
        let mut config = Config::default();
        config.model.provider = "zeta".into();
        config.model.model = "z-1".into();
        config.providers.insert(
            "zeta".into(),
            ProviderEntry {
                models: vec!["z-1".into(), "z-2".into()],
                ..ProviderEntry::default()
            },
        );
        let catalog = catalog(&config);
        assert_eq!(catalog.default.as_deref(), Some("zeta/z-1"));
        let zeta = catalog
            .providers
            .iter()
            .find(|provider| provider.id == "zeta")
            .expect("zeta");
        assert_eq!(zeta.models.len(), 2);
        assert_eq!(zeta.models[1].alias, "zeta/z-2");
        assert!(
            catalog
                .providers
                .iter()
                .any(|provider| provider.id == "cline")
        );
        assert_eq!(
            models_for(&config, "zeta"),
            Some(vec!["z-1".to_string(), "z-2".to_string()])
        );
        assert!(models_for(&config, "nope").is_none());
    }
}
