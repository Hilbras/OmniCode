//! Provider operations (spec 0025d R36–R37): the runtime check, live model
//! discovery and refresh. Views, the offline catalog and provider edits live
//! in `providers_view.rs` and `providers_edit.rs`.

use std::path::Path;
use std::time::Duration;

use omnicode_config::{Config, ProviderEntry};
use omnicode_providers::catalog::merge_models;
use omnicode_providers::presets::filter_models;
use omnicode_providers::{Provider, preset};
use omnicode_sdk::runtime_config::resolve_runtime;

use super::providers_edit::upsert_entry;
use super::settings::{load_config, managed};
use crate::error::{ApiError, ApiErrorCode};
use crate::models::{CheckBody, DiscoveredModels, ProviderCheck, ProviderFailure, RefreshSummary};

pub(crate) use super::providers_view::{
    auth_name, catalog, list, models_for, preset_entry, view, wire_name,
};

pub const WIRES: &[&str] = &[
    "openai-chat",
    "openai-responses",
    "anthropic",
    "google-genai",
    "vertex-ai",
];
/// Auth names accepted in bodies.
pub const AUTHS: &[&str] = &["api_key", "bearer", "custom_header", "none"];
const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(25);

pub(super) fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::new(ApiErrorCode::InvalidRequest, message)
}

pub(super) fn internal(message: impl Into<String>) -> ApiError {
    ApiError::new(ApiErrorCode::Internal, message)
}

pub(super) fn not_found(id: &str) -> ApiError {
    ApiError::new(
        ApiErrorCode::NotFound,
        format!("provider '{id}' is not configured"),
    )
}

pub fn check(config: &Config, home: &Path, id: &str, body: &CheckBody) -> ProviderCheck {
    let model = body
        .model
        .as_deref()
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .map(str::to_string)
        .or_else(|| {
            config
                .providers
                .get(id)
                .and_then(|e| e.models.first().cloned())
        })
        .unwrap_or_default();
    match resolve_runtime(config, home, &format!("{id}/{model}")) {
        Ok(runtime) => ProviderCheck {
            id: id.to_string(),
            ok: true,
            model: Some(runtime.model),
            effort: Some(runtime.effort),
            has_key: !runtime.provider.api_keys.is_empty(),
            error: None,
        },
        Err(error) => ProviderCheck {
            id: id.to_string(),
            ok: false,
            model: None,
            effort: None,
            has_key: false,
            error: Some(error.message),
        },
    }
}

/// Live `/models` discovery through the resolved runtime (25 s timeout),
/// filtered by the vendor preset when one exists. Nothing is saved.
pub async fn discover(config: &Config, home: &Path, id: &str) -> Result<Vec<String>, String> {
    let model = config
        .providers
        .get(id)
        .and_then(|e| e.models.first().cloned())
        .unwrap_or_default();
    let runtime =
        resolve_runtime(config, home, &format!("{id}/{model}")).map_err(|error| error.message)?;
    let provider = Provider::new(runtime.provider, runtime.policy).map_err(|e| e.to_string())?;
    let models = tokio::time::timeout(DISCOVERY_TIMEOUT, provider.list_models())
        .await
        .map_err(|_| "model discovery timed out".to_string())?
        .map_err(|e| e.to_string())?;
    Ok(match preset(id) {
        Some(preset) => filter_models(preset, models),
        None => models,
    })
}

/// Discover and persist the model list of one provider.
pub async fn refresh(home: &Path, id: &str) -> Result<DiscoveredModels, ApiError> {
    let layered = load_config(home)?;
    if layered.is_managed("providers") {
        return Err(managed("providers"));
    }
    let config = &layered.effective;
    let discovered = discover(config, home, id).await.map_err(invalid)?;
    let entry = config
        .providers
        .get(id)
        .cloned()
        .or_else(|| preset(id).map(preset_entry))
        .ok_or_else(|| not_found(id))?;
    let models = merge_models(&entry.models, &discovered);
    let added = models
        .iter()
        .filter(|model| !entry.models.contains(model))
        .cloned()
        .collect();
    upsert_entry(
        home,
        id,
        &ProviderEntry {
            models: models.clone(),
            ..entry
        },
    )?;
    Ok(DiscoveredModels {
        id: id.to_string(),
        models,
        added,
        saved: true,
    })
}

/// Discover for every configured provider with a resolvable credential.
pub async fn refresh_all(home: &Path) -> Result<RefreshSummary, ApiError> {
    let layered = load_config(home)?;
    let config = &layered.effective;
    let ids: Vec<String> = config.providers.keys().cloned().collect();
    let mut summary = RefreshSummary {
        refreshed: Vec::new(),
        failed: Vec::new(),
    };
    for id in ids {
        if layered.is_managed("providers") {
            match discover(config, home, &id).await {
                Ok(models) => summary.refreshed.push(DiscoveredModels {
                    id: id.clone(),
                    models,
                    added: Vec::new(),
                    saved: false,
                }),
                Err(error) => summary.failed.push(ProviderFailure { id, error }),
            }
        } else {
            match refresh(home, &id).await {
                Ok(found) => summary.refreshed.push(found),
                Err(error) => summary.failed.push(ProviderFailure {
                    id,
                    error: error.message,
                }),
            }
        }
    }
    Ok(summary)
}
