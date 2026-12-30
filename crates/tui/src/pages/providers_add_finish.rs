//! Terminal handlers for provider add/edit flows: persist to config.toml +
//! credentials.json, refresh `/models`, report outcome.

use omnicode_providers::catalog::CatalogImport;

use crate::catalog::{auth_config, builtin_provider, builtin_providers};
use crate::pages::providers_add::AddOutcome;
use crate::pages::providers_dialogs::DialogForm;
use crate::provider_runtime;
use crate::state::AppState;

pub(crate) fn finish_builtin_add(
    id: &str,
    key: &str,
    label: &str,
    state: &mut AppState,
) -> AddOutcome {
    let Some(p) = builtin_provider(id) else {
        return AddOutcome::Notice(format!("Unknown built-in provider \"{id}\"."));
    };
    let (auth, header) = auth_config(&p);
    if let Err(err) = provider_runtime::save_api_key(&state.home, p.id, key) {
        return AddOutcome::Notice(format!("Saving key failed: {err}"));
    }
    state.config.providers.insert(
        p.id.to_string(),
        omnicode_config::ProviderEntry {
            base_url: p.base_url.to_string(),
            auth: auth.to_string(),
            header,
            api_key_env: Some(p.api_key_env.to_string()),
            api_key_envs: Vec::new(),
            models: p.models.iter().map(|m| m.to_string()).collect(),
            wire: Some(provider_runtime::wire_to_config(p.wire).to_string()),
            allow_private_network: omnicode_providers::urls::is_local_host(
                omnicode_egress::Url::parse(p.base_url)
                    .ok()
                    .and_then(|u| u.host_str().map(|h| h.to_string()))
                    .as_deref()
                    .unwrap_or(""),
            ),
            source_url: None,
            custom_headers: Default::default(),
        },
    );
    state.save_config();
    match provider_runtime::refresh_provider_models(state, p.id) {
        Ok(count) if count > 0 => AddOutcome::Done {
            status: format!("{label} added — {count} model(s) discovered."),
            select: Some(vec![p.id.to_string()]),
        },
        Ok(_) => {
            // Discovery returned nothing: fall back to preset models if any.
            let fallback: Vec<String> = p.models.iter().map(|m| m.to_string()).collect();
            if let Some(entry) = state.config.providers.get_mut(p.id) {
                entry.models = fallback.clone();
                state.save_config();
            }
            AddOutcome::Done {
                status: if fallback.is_empty() {
                    format!(
                        "{label} added, but the endpoint returned no models. \
                         Add them under [providers.{}].models in config.toml.",
                        p.id
                    )
                } else {
                    format!("{label} added — using {} preset model(s).", fallback.len())
                },
                select: Some(vec![p.id.to_string()]),
            }
        }
        Err(err) => {
            // Discovery failed: keep the preset models so the provider is
            // usable immediately (the user can press Ctrl+R later to refresh).
            let fallback: Vec<String> = p.models.iter().map(|m| m.to_string()).collect();
            if let Some(entry) = state.config.providers.get_mut(p.id) {
                entry.models = fallback.clone();
                state.save_config();
            }
            AddOutcome::Done {
                status: if fallback.is_empty() {
                    format!(
                        "{label} added, but fetching models failed: {err}. \
                         Add models under [providers.{}].models in config.toml.",
                        p.id
                    )
                } else {
                    format!(
                        "{label} added — using {} preset model(s); fetching models failed: {err}",
                        fallback.len()
                    )
                },
                select: Some(vec![p.id.to_string()]),
            }
        }
    }
}

pub(crate) fn finish_edit_key(id: &str, key: &str, state: &mut AppState) -> AddOutcome {
    if let Err(err) = provider_runtime::save_api_key(&state.home, id, key) {
        return AddOutcome::Notice(format!("Saving key failed: {err}"));
    }
    let label = builtin_provider(id)
        .map(|p| p.label.to_string())
        .unwrap_or_else(|| id.to_string());
    match provider_runtime::refresh_provider_models(state, id) {
        Ok(_) => AddOutcome::Done {
            status: format!("{label} key updated."),
            select: None,
        },
        Err(err) => AddOutcome::Done {
            status: format!("Key saved for {label}, refreshing models failed: {err}"),
            select: None,
        },
    }
}

pub(crate) fn finish_custom_endpoint(form: &DialogForm, state: &mut AppState) -> AddOutcome {
    let base_url = form.value("Base URL");
    let checked = match omnicode_providers::parse_base_url(&base_url).ok() {
        Ok(url) => url,
        Err(reason) => {
            return AddOutcome::Notice(format!("Base URL {reason}"));
        }
    };
    let key = form.value("API key (optional)");
    let auth = form.value("Authentication");
    let mut taken: Vec<String> = state.config.providers.keys().cloned().collect();
    taken.extend(builtin_providers().iter().map(|p| p.id.to_string()));
    let id = omnicode_providers::derive_provider_id(&checked, &taken);
    let wire = omnicode_providers::infer_wire(&id, &checked, "");
    let (auth_kind, header) = match auth.as_str() {
        "None" | "" => ("none".to_string(), None),
        _ => ("bearer".to_string(), None),
    };
    if let Err(err) = provider_runtime::apply_provider(
        state,
        provider_runtime::AppliedProvider {
            id: &id,
            base_url: checked.clone(),
            wire,
            api_key: &key,
            models: &[],
            api_key_env: None,
            source_url: None,
        },
    ) {
        return AddOutcome::Notice(err);
    }
    // Preserve the explicit auth scheme chosen in the dialog (apply_provider
    // picks a default for custom endpoints).
    if let Some(entry) = state.config.providers.get_mut(&id) {
        entry.auth = auth_kind;
        entry.header = header;
        state.save_config();
    }
    match provider_runtime::refresh_provider_models(state, &id) {
        Ok(count) if count > 0 => AddOutcome::Done {
            status: format!("{id} added — {count} model(s) discovered."),
            select: Some(vec![id]),
        },
        Ok(_) => AddOutcome::Done {
            status: format!(
                "{id} returned no models. Add them manually under [models.\"{id}/…\"] in config.toml."
            ),
            select: Some(vec![id]),
        },
        Err(err) => AddOutcome::Done {
            status: format!("Added custom provider {id}, but fetching models failed: {err}"),
            select: Some(vec![id]),
        },
    }
}

pub(crate) fn finish_catalog_import(
    import: &CatalogImport,
    key: &str,
    state: &mut AppState,
) -> AddOutcome {
    if let Err(err) = provider_runtime::apply_provider(
        state,
        provider_runtime::AppliedProvider {
            id: &import.provider_id,
            base_url: import.base_url.clone(),
            wire: import.wire,
            api_key: key,
            models: &import.models,
            api_key_env: import.api_key_env.as_deref(),
            source_url: None,
        },
    ) {
        return AddOutcome::Notice(err);
    }
    let guessed = if import.guessed {
        " Protocol guessed as \"openai\" — edit wire in config.toml if requests fail.".to_string()
    } else {
        String::new()
    };
    AddOutcome::Done {
        status: format!(
            "Provider added: {} ({} models).{guessed}",
            import.label,
            import.models.len()
        ),
        select: Some(vec![import.provider_id.clone()]),
    }
}

pub(crate) fn finish_registry(form: &DialogForm, state: &mut AppState) -> AddOutcome {
    let url = form.value("Registry URL");
    if url.is_empty() {
        return AddOutcome::Notice("Registry URL cannot be empty.".into());
    }
    let token = form.value("Bearer token (optional)");
    match provider_runtime::import_registry(state, &url, Some(&token)) {
        Ok(count) => {
            let status = if count == 1 {
                "Imported 1 provider from registry.".to_string()
            } else {
                format!("Imported {count} providers from registry.")
            };
            AddOutcome::Done {
                status,
                select: None,
            }
        }
        Err(err) => AddOutcome::Notice(format!("Failed to import registry: {err}")),
    }
}
