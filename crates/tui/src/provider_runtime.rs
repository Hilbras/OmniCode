//! Provider runtime for the TUI: wire inference, credential resolution,
//! `/models` discovery, catalog/registry fetch and config persistence helpers.
//!
//! UI code stays synchronous by blocking on a short-lived thread runtime (the
//! same pattern as `omnicode_sdk::runtime::block_on`).

use std::path::Path;

use omnicode_config::{Config, ProviderEntry};
use omnicode_egress::{CredentialStore, EgressPolicy, resolve_api_key};
use omnicode_providers::{
    AuthStyle, Provider, ProviderConfig, Wire, catalog, infer_wire, preset, urls,
};

use crate::state::AppState;

pub use crate::provider_apply::{
    AppliedProvider, apply_provider, refresh_provider_models, refresh_provider_models_online,
    remove_provider, test_provider, wire_to_config,
};

fn block_on<F: std::future::Future + Send>(fut: F) -> F::Output
where
    F::Output: Send,
{
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("runtime build");
                rt.block_on(fut)
            })
            .join()
            .expect("runtime thread panicked")
    })
}

/// Parsed `provider/model` alias, falling back to config defaults.
pub fn split_alias(alias: &str, config: &Config) -> (String, String) {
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

/// Resolve the `Wire` configured for a provider entry (or infer it).
pub fn entry_wire(id: &str, entry: &ProviderEntry) -> Wire {
    if let Some(w) = entry.wire.as_deref().and_then(catalog::parse_wire_name) {
        return w;
    }
    infer_wire(
        id,
        &entry.base_url,
        entry.models.first().map(|s| s.as_str()).unwrap_or(""),
    )
}

fn auth_for(id: &str, entry: &ProviderEntry) -> AuthStyle {
    let raw = entry.auth.trim().to_ascii_lowercase();
    match raw.as_str() {
        "api_key" | "api-key" | "x-api-key" => AuthStyle::ApiKey,
        "custom_header" | "custom-header" | "header" => AuthStyle::CustomHeader,
        "none" => AuthStyle::None,
        "bearer" => AuthStyle::Bearer,
        _ => preset(id).map(|p| p.auth).unwrap_or(AuthStyle::Bearer),
    }
}

fn auth_header(id: &str, entry: &ProviderEntry) -> Option<String> {
    if let Some(h) = entry.header.clone().filter(|h| !h.trim().is_empty()) {
        return Some(h);
    }
    if auth_for(id, entry) == AuthStyle::CustomHeader {
        return preset(id)
            .and_then(|p| p.auth_header.map(|s| s.to_string()))
            .or_else(|| Some("x-goog-api-key".to_string()));
    }
    preset(id).and_then(|p| p.auth_header.map(|s| s.to_string()))
}

/// Read the API key for a provider: stored key, then env var, then preset env.
pub fn api_key_for(state: &AppState, id: &str, entry: &ProviderEntry) -> Option<String> {
    let store = CredentialStore::new(&state.home);
    if let Some(key) = store.get(id) {
        return Some(key);
    }
    let env = entry
        .api_key_env
        .as_deref()
        .or_else(|| preset(id).map(|p| p.api_key_env));
    resolve_api_key(id, env, Some(&state.home))
}

/// Build a `ProviderConfig` for an entry (used for discovery and tests).
pub fn provider_config(state: &AppState, id: &str, entry: &ProviderEntry) -> ProviderConfig {
    let api_key = api_key_for(state, id, entry);
    ProviderConfig {
        id: id.to_string(),
        base_url: entry.base_url.clone(),
        wire: entry_wire(id, entry),
        auth: auth_for(id, entry),
        header: auth_header(id, entry),
        api_keys: api_key.iter().cloned().collect(),
        custom_headers: entry
            .custom_headers
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect(),
        api_key,
    }
}

/// Egress policy for a provider entry (strict unless private network allowed).
pub fn egress_policy(entry: &ProviderEntry) -> EgressPolicy {
    if entry.allow_private_network {
        EgressPolicy::local()
    } else {
        EgressPolicy::strict()
    }
}

/// Save a provider API key to the local credential store (mode 0600).
pub fn save_api_key(home: &Path, id: &str, key: &str) -> Result<(), String> {
    CredentialStore::new(home)
        .set(id, key)
        .map_err(|e| e.to_string())
}

/// Fetch the `/models` list for one configured provider.
pub fn discover_models(state: &AppState, id: &str) -> Result<Vec<String>, String> {
    let entry = state
        .config
        .providers
        .get(id)
        .ok_or_else(|| format!("unknown provider '{id}'"))?
        .clone();
    let cfg = provider_config(state, id, &entry);
    let policy = egress_policy(&entry);
    let provider = Provider::new(cfg, policy).map_err(|e| e.to_string())?;
    let models = block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(25), provider.list_models())
            .await
            .map_err(|_| "model discovery timed out".to_string())?
            .map_err(|e| e.to_string())
    })?;
    let models = match preset(id) {
        Some(p) => omnicode_providers::presets::filter_models(p, models),
        None => models,
    };
    Ok(models)
}

/// Fetch, validate and import one provider from the models.dev catalog.
pub fn import_catalog_provider(
    state: &mut AppState,
    provider_id: &str,
    base_url_override: Option<&str>,
    api_key: &str,
) -> Result<(String, usize), String> {
    let url = omnicode_providers::catalog::DEFAULT_CATALOG_URL;
    let policy = EgressPolicy::strict();
    let client = omnicode_egress::EgressClient::new(policy).map_err(|e| e.to_string())?;
    let headers =
        omnicode_egress::headers(&[("accept", "application/json")]).map_err(|e| e.to_string())?;
    let response = block_on(async {
        tokio::time::timeout(
            std::time::Duration::from_secs(30),
            client.get_json(url, &headers),
        )
        .await
        .map_err(|_| "catalog fetch timed out".to_string())?
        .map_err(|e| e.to_string())
    })?;
    if !response.ok() {
        return Err(format!("catalog fetch failed: HTTP {}", response.status));
    }
    let value: serde_json::Value = response.json().map_err(|e| e.to_string())?;
    let imports = catalog::parse_catalog(&value);
    let import = imports
        .into_iter()
        .find(|i| i.provider_id == provider_id)
        .ok_or_else(|| format!("provider '{provider_id}' not found in catalog"))?;
    let base_url = base_url_override
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(import.base_url);
    if base_url.is_empty() {
        return Err("catalog declares no endpoint for this provider — enter its base URL".into());
    }
    apply_provider(
        state,
        AppliedProvider {
            id: &import.provider_id,
            base_url,
            wire: import.wire,
            api_key,
            models: &import.models,
            api_key_env: import.api_key_env.as_deref(),
            source_url: None,
        },
    )?;
    Ok((import.provider_id, import.models.len()))
}

/// Fetch a custom registry `api.json` and import its providers.
pub fn import_registry(
    state: &mut AppState,
    url: &str,
    token: Option<&str>,
) -> Result<usize, String> {
    let checked = urls::parse_base_url(url)
        .ok()
        .map_err(|reason| format!("Registry URL {reason}"))?;
    // Local registries (dev/LAN) are allowed through the local policy; remote
    // registries stay on the strict https-only policy.
    let host = omnicode_egress::Url::parse(&checked)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_string()))
        .unwrap_or_default();
    let policy = if urls::is_local_host(&host) {
        EgressPolicy::local()
    } else {
        EgressPolicy::strict()
    };
    let client = omnicode_egress::EgressClient::new(policy).map_err(|e| e.to_string())?;
    let mut headers =
        omnicode_egress::headers(&[("accept", "application/json")]).map_err(|e| e.to_string())?;
    if let Some(tok) = token.filter(|t| !t.trim().is_empty()) {
        headers = omnicode_egress::with_bearer(headers, tok.trim()).map_err(|e| e.to_string())?;
    }
    let response = block_on(async {
        tokio::time::timeout(
            std::time::Duration::from_secs(30),
            client.get_json(url, &headers),
        )
        .await
        .map_err(|_| "catalog fetch timed out".to_string())?
        .map_err(|e| e.to_string())
    })?;
    if !response.ok() {
        return Err(format!(
            "registry returned HTTP {}: {}",
            response.status,
            response.body.chars().take(200).collect::<String>()
        ));
    }
    let value: serde_json::Value = response.json().map_err(|e| e.to_string())?;
    let providers = catalog::parse_registry(&value).map_err(|e| e.to_string())?;
    if providers.is_empty() {
        return Err("Registry contained no providers.".into());
    }
    let count = providers.len();
    for p in providers {
        apply_provider(
            state,
            AppliedProvider {
                id: &p.id,
                base_url: p.base_url,
                wire: p.wire,
                api_key: token.unwrap_or(""),
                models: &p.models,
                api_key_env: p.api_key_env.as_deref(),
                source_url: Some(url.to_string()),
            },
        )?;
    }
    Ok(count)
}

/// Fetch models.dev catalog options for the "Known third-party provider" picker.
pub fn fetch_catalog_options() -> Result<Vec<omnicode_providers::catalog::CatalogImport>, String> {
    let policy = EgressPolicy::strict();
    let client = omnicode_egress::EgressClient::new(policy).map_err(|e| e.to_string())?;
    let headers =
        omnicode_egress::headers(&[("accept", "application/json")]).map_err(|e| e.to_string())?;
    let response = block_on(async {
        tokio::time::timeout(
            std::time::Duration::from_secs(30),
            client.get_json(omnicode_providers::catalog::DEFAULT_CATALOG_URL, &headers),
        )
        .await
        .map_err(|_| "catalog fetch timed out".to_string())?
        .map_err(|e| e.to_string())
    })?;
    if !response.ok() {
        return Err(format!("catalog fetch failed: HTTP {}", response.status));
    }
    let value: serde_json::Value = response.json().map_err(|e| e.to_string())?;
    Ok(catalog::parse_catalog(&value))
}
