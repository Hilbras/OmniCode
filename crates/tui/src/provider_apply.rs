//! Persisting provider entries (`config.toml` + `credentials.json`), model
//! refresh and removal. Re-exported from `provider_runtime`.

use omnicode_config::ProviderEntry;
use omnicode_egress::CredentialStore;
use omnicode_providers::{AuthStyle, Wire, catalog, preset, urls};

use crate::provider_runtime::{discover_models, save_api_key};
use crate::state::AppState;

/// Inputs for `apply_provider`.
pub struct AppliedProvider<'a> {
    pub id: &'a str,
    pub base_url: String,
    pub wire: Wire,
    pub api_key: &'a str,
    pub models: &'a [String],
    pub api_key_env: Option<&'a str>,
    pub source_url: Option<String>,
}

/// Persist one provider entry with the given models/credentials/source.
pub fn apply_provider(state: &mut AppState, input: AppliedProvider<'_>) -> Result<(), String> {
    let AppliedProvider {
        id,
        base_url,
        wire,
        api_key,
        models,
        api_key_env,
        source_url,
    } = input;
    let preset = preset(id);
    let parsed = urls::parse_base_url(&base_url)
        .ok()
        .map_err(|reason| format!("Base URL {reason}"))?;
    if parsed.is_empty() {
        return Err("Base URL cannot be empty.".into());
    }
    let (auth, header) = match preset.map(|p| p.auth) {
        Some(AuthStyle::ApiKey) => ("api_key".to_string(), None),
        Some(AuthStyle::CustomHeader) => (
            "custom_header".to_string(),
            preset.and_then(|p| p.auth_header.map(|s| s.to_string())),
        ),
        Some(AuthStyle::None) => ("none".to_string(), None),
        _ => {
            if wire == Wire::Anthropic {
                ("api_key".to_string(), None)
            } else if wire == Wire::GoogleGenAi {
                (
                    "custom_header".to_string(),
                    Some("x-goog-api-key".to_string()),
                )
            } else {
                ("bearer".to_string(), None)
            }
        }
    };
    if !api_key.trim().is_empty() {
        save_api_key(&state.home, id, api_key.trim())?;
    }
    let allow_private = urls::is_local_host(
        omnicode_egress::Url::parse(&base_url)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_string()))
            .as_deref()
            .unwrap_or(""),
    );
    let mut entry = ProviderEntry {
        base_url,
        auth,
        header,
        api_key_env: api_key_env.map(|s| s.to_string()),
        api_key_envs: Vec::new(),
        models: models.to_vec(),
        wire: Some(wire_to_config(wire).to_string()),
        allow_private_network: allow_private,
        source_url,
        custom_headers: Default::default(),
    };
    if entry.api_key_env.is_none() {
        entry.api_key_env = preset.map(|p| p.api_key_env.to_string());
    }
    state.config.providers.insert(id.to_string(), entry);
    state.save_config();
    Ok(())
}

/// Wire name written into config.toml.
pub fn wire_to_config(wire: Wire) -> &'static str {
    match wire {
        Wire::OpenAiChat => "openai-chat",
        Wire::OpenAiResponses => "openai-responses",
        Wire::Anthropic => "anthropic",
        Wire::GoogleGenAi => "google-genai",
        Wire::VertexAi => "vertex-ai",
    }
}

/// Refresh (discover) models for one provider and persist them.
///
/// `OMNICODE_TUI_SKIP_DISCOVERY=1` skips the network call (offline use/tests);
/// the provider keeps its declared or previously discovered models.
pub fn refresh_provider_models(state: &mut AppState, id: &str) -> Result<usize, String> {
    if std::env::var("OMNICODE_TUI_SKIP_DISCOVERY").ok().as_deref() == Some("1") {
        return Ok(state
            .config
            .providers
            .get(id)
            .map(|e| e.models.len())
            .unwrap_or(0));
    }
    refresh_provider_models_online(state, id)
}

/// Network discovery path without the `OMNICODE_TUI_SKIP_DISCOVERY` gate
/// (callers/tests that must exercise a real discovery attempt).
pub fn refresh_provider_models_online(state: &mut AppState, id: &str) -> Result<usize, String> {
    let discovered = discover_models(state, id)?;
    let Some(entry) = state.config.providers.get_mut(id) else {
        return Err(format!("unknown provider '{id}'"));
    };
    let merged = catalog::merge_models(&entry.models, &discovered);
    let count = merged.len();
    entry.models = merged;
    // A provider that answered /models works; keep its wire guess visible.
    state.save_config();
    Ok(count)
}

/// Probe a provider (model listing) and report ok/error text for the UI.
pub fn test_provider(state: &AppState, id: &str) -> Result<usize, String> {
    let models = discover_models(state, id)?;
    if models.is_empty() {
        return Ok(0);
    }
    Ok(models.len())
}

/// Delete a provider and its stored credential.
pub fn remove_provider(state: &mut AppState, id: &str) {
    state.config.providers.remove(id);
    if state.model_alias.starts_with(&format!("{id}/")) {
        state.model_alias.clear();
    }
    let _ = CredentialStore::new(&state.home).remove(id);
    state.save_config();
}
