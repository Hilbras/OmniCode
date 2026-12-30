//! Runtime configuration resolution: model alias parsing and provider
//! resolution from `config.toml` + credentials (kept out of `runtime.rs`).

use std::path::Path;

use omnicode_config::{Config, ProviderEntry};
use omnicode_egress::{CredentialStore, EgressPolicy, Url, resolve_api_keys};
use omnicode_providers::urls::is_local_host;
use omnicode_providers::{
    AuthStyle, AuxRouteKind, AuxTask, ProviderConfig, Wire, infer_wire, preset,
};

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

/// Resolved auxiliary task route plus its provider runtime.
#[derive(Debug, Clone)]
pub struct ResolvedAuxRuntime {
    pub task: AuxTask,
    pub kind: AuxRouteKind,
    pub runtime: ResolvedRuntime,
}

pub use crate::auxiliary_ladder::{
    auxiliary_fallback_entries, auxiliary_fallback_plan, auxiliary_fallback_to_main,
    auxiliary_overrides, auxiliary_task_configured, resolve_aux_explicit_route, resolve_aux_ladder,
    resolve_aux_runtime,
};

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

fn is_local_url(url: &str) -> bool {
    Url::parse(url.trim())
        .ok()
        .and_then(|parsed| parsed.host_str().map(is_local_host))
        .unwrap_or(false)
}

/// Resolve the provider configuration for a model alias from `config.toml`.
pub fn resolve_runtime(
    config: &Config,
    home: &Path,
    model_alias: &str,
) -> SdkResult<ResolvedRuntime> {
    let (provider_id, model) = split_model_alias(model_alias, config);
    let effort = config.model.effort.clone();
    let permission_mode = config.permissions.mode.to_string();
    resolve_provider_runtime(
        config,
        home,
        &provider_id,
        &model,
        None,
        &effort,
        &permission_mode,
    )
}

pub(crate) fn resolve_provider_runtime(
    config: &Config,
    home: &Path,
    provider_id: &str,
    model: &str,
    base_url_override: Option<&str>,
    effort: &str,
    permission_mode: &str,
) -> SdkResult<ResolvedRuntime> {
    if !crate::policy_gate::PolicyGate::from_config(config).provider_use(provider_id) {
        return Err(SdkError::config(format!(
            "provider '{provider_id}' is denied by configuration policy"
        )));
    }
    let entry: Option<&ProviderEntry> = config.providers.get(provider_id);
    let preset = preset(provider_id);
    let base_url = base_url_override
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(str::to_string)
        .or_else(|| entry.map(|e| e.base_url.clone()).filter(|u| !u.is_empty()))
        .or_else(|| preset.map(|p| p.base_url.to_string()))
        .ok_or_else(|| {
            SdkError::config(format!(
                "no provider '{provider_id}' configured; run /provider to add it"
            ))
        })?;
    let wire = entry
        .and_then(|e| e.wire.as_deref())
        .and_then(parse_wire)
        .unwrap_or_else(|| infer_wire(provider_id, &base_url, model));
    let known_provider = entry.is_some() || preset.is_some();
    let auth = entry
        .map(|e| parse_auth(&e.auth))
        .or_else(|| preset.map(|p| p.auth))
        .unwrap_or(AuthStyle::None);
    let mut header = entry.and_then(|e| e.header.clone());
    if header.is_none() && wire == Wire::GoogleGenAi {
        header = Some("x-goog-api-key".to_string());
    }
    let mut env_names: Vec<String> = Vec::new();
    if let Some(entry) = entry {
        if let Some(env) = entry.api_key_env.as_deref().map(str::trim)
            && !env.is_empty()
        {
            env_names.push(env.to_string());
        }
        for env in &entry.api_key_envs {
            let env = env.trim();
            if !env.is_empty() && !env_names.iter().any(|existing| existing == env) {
                env_names.push(env.to_string());
            }
        }
    }
    if env_names.is_empty()
        && let Some(p) = preset
    {
        env_names.push(p.api_key_env.to_string());
    }
    let api_keys = resolve_api_keys(provider_id, &env_names, Some(home));
    let mut api_key = api_keys.first().cloned();
    let managed = omnicode_auth::is_managed_provider(provider_id);
    if api_key.is_none() && managed {
        // Managed account: API key (credential store) or stored OAuth token
        // (refreshed when near expiry). The token lookup never logs values.
        let account = omnicode_auth::ManagedAccount::new(home);
        if let Ok(token) = crate::runtime_helpers::block_on(account.bearer()) {
            api_key = Some(token);
        }
    }
    if api_key.is_none() && auth != AuthStyle::None && known_provider {
        if managed {
            return Err(SdkError::config(format!(
                "missing credentials for managed provider '{provider_id}'; \
                 run `omnicode login` or `/login`"
            )));
        }
        return Err(SdkError::config(format!(
            "missing API key for provider '{provider_id}'; run /provider and set the key \
             or export {}",
            env_names
                .first()
                .cloned()
                .unwrap_or_else(|| "the provider API key".into())
        )));
    }
    let allow_private = entry.map(|e| e.allow_private_network).unwrap_or(false)
        || base_url_override.is_some_and(is_local_url);
    let policy = if allow_private {
        EgressPolicy::local()
    } else {
        EgressPolicy::strict()
    };
    Ok(ResolvedRuntime {
        provider: ProviderConfig {
            id: provider_id.to_string(),
            base_url,
            wire,
            auth,
            header,
            api_key,
            api_keys,
        },
        policy,
        model: model.to_string(),
        effort: effort.to_string(),
        permission_mode: permission_mode.to_string(),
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
        || omnicode_auth::TokenStorage::new(home)
            .load(omnicode_auth::TOKEN_SLOT)
            .ok()
            .flatten()
            .is_some()
}
