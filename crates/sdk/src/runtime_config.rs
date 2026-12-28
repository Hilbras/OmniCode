//! Runtime configuration resolution: model alias parsing and provider
//! resolution from `config.toml` + credentials (kept out of `runtime.rs`).

use std::path::Path;

use omnicode_config::{Config, ProviderEntry};
use omnicode_egress::{CredentialStore, EgressPolicy, resolve_api_key};
use omnicode_providers::{AuthStyle, ProviderConfig, Wire, infer_wire, preset};

use crate::errors::{SdkError, SdkResult};

/// Resolved runtime configuration for one prompt turn.
#[derive(Debug, Clone)]
pub struct ResolvedRuntime {
    pub provider: ProviderConfig,
    pub policy: EgressPolicy,
    pub model: String,
    pub effort: String,
    pub permission_mode: String,
}

/// Parse a model alias `provider/model` (or plain `model`).
pub fn split_model_alias(alias: &str, config: &Config) -> (String, String) {
    let alias = alias.trim();
    if let Some((provider, model)) = alias.split_once('/')
        && !provider.is_empty()
        && !model.is_empty()
    {
        return (provider.to_string(), model.to_string());
    }
    let provider = if config.model.provider.is_empty() {
        "anthropic".to_string()
    } else {
        config.model.provider.clone()
    };
    let model = if alias.is_empty() {
        config.model.model.clone()
    } else {
        alias.to_string()
    };
    (provider, model)
}

fn parse_auth(value: &str) -> AuthStyle {
    match value.trim().to_ascii_lowercase().as_str() {
        "bearer" => AuthStyle::Bearer,
        "api_key" | "api-key" | "x-api-key" => AuthStyle::ApiKey,
        "custom_header" | "custom-header" | "header" => AuthStyle::CustomHeader,
        "none" => AuthStyle::None,
        _ => AuthStyle::Bearer,
    }
}

fn parse_wire(value: &str) -> Option<Wire> {
    match value.trim().to_ascii_lowercase().as_str() {
        "openai-chat" | "openai_chat" | "openai" => Some(Wire::OpenAiChat),
        "openai-responses" | "openai_responses" | "responses" => Some(Wire::OpenAiResponses),
        "anthropic" => Some(Wire::Anthropic),
        "google-genai" | "google_genai" | "google" | "gemini" => Some(Wire::GoogleGenAi),
        _ => None,
    }
}

/// Resolve the provider configuration for a model alias from `config.toml`.
pub fn resolve_runtime(
    config: &Config,
    home: &Path,
    model_alias: &str,
) -> SdkResult<ResolvedRuntime> {
    let (provider_id, model) = split_model_alias(model_alias, config);
    let entry: Option<&ProviderEntry> = config.providers.get(&provider_id);
    let preset = preset(&provider_id);
    let base_url = entry
        .map(|e| e.base_url.clone())
        .filter(|u| !u.is_empty())
        .or_else(|| preset.map(|p| p.base_url.to_string()))
        .ok_or_else(|| {
            SdkError::config(format!(
                "no provider '{provider_id}' configured; run /provider to add it"
            ))
        })?;
    let wire = entry
        .and_then(|e| e.wire.as_deref())
        .and_then(parse_wire)
        .unwrap_or_else(|| infer_wire(&provider_id, &base_url, &model));
    let auth = entry
        .map(|e| parse_auth(&e.auth))
        .or_else(|| preset.map(|p| p.auth))
        .unwrap_or(AuthStyle::Bearer);
    let mut header = entry.and_then(|e| e.header.clone());
    if header.is_none() && wire == Wire::GoogleGenAi {
        header = Some("x-goog-api-key".to_string());
    }
    let api_key_env = entry
        .and_then(|e| e.api_key_env.clone())
        .or_else(|| preset.map(|p| p.api_key_env.to_string()));
    let api_key = resolve_api_key(&provider_id, api_key_env.as_deref(), Some(home));
    if api_key.is_none() && auth != AuthStyle::None {
        return Err(SdkError::config(format!(
            "missing API key for provider '{provider_id}'; run /provider and set the key \
             or export {}",
            api_key_env.unwrap_or_else(|| "the provider API key".into())
        )));
    }
    let allow_private = entry.map(|e| e.allow_private_network).unwrap_or(false);
    let policy = if allow_private {
        EgressPolicy::local()
    } else {
        EgressPolicy::strict()
    };
    Ok(ResolvedRuntime {
        provider: ProviderConfig {
            id: provider_id,
            base_url,
            wire,
            auth,
            header,
            api_key,
        },
        policy,
        model,
        effort: config.model.effort.clone(),
        permission_mode: config.permissions.mode.to_string(),
    })
}

/// Model alias for the runtime (`provider/model`).
pub fn runtime_alias(runtime: &ResolvedRuntime) -> String {
    format!("{}/{}", runtime.provider.id, runtime.model)
}

/// Whether the home has enough configuration to run the agent loop.
/// Unconfigured homes keep the M0 record-only prompt behavior.
pub fn runtime_configured(config: &Config, home: &Path) -> bool {
    if !config.providers.is_empty() || !config.model.model.trim().is_empty() {
        return true;
    }
    let creds = CredentialStore::new(home);
    // A stored key alone is not enough without a provider/model, but it means the
    // user started configuring; treat non-empty credentials as configured.
    creds.get("anthropic").is_some()
        || creds.get("openai").is_some()
        || creds.get("gemini").is_some()
        || creds.get("google-gemini").is_some()
}
