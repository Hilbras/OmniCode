//! Provider edits (spec 0025d R36): add, update and remove `[providers.<id>]`
//! entries with body validation; API keys go to the credential store only.

use std::collections::BTreeMap;
use std::path::Path;

use omnicode_config::ProviderEntry;
use omnicode_egress::CredentialStore;
use omnicode_providers::urls::{derive_provider_id, parse_base_url};
use omnicode_providers::{infer_wire, preset};
use serde_json::Value;
use toml::Value as TomlValue;

use super::providers::{
    AUTHS, WIRES, auth_name, internal, invalid, not_found, preset_entry, view, wire_name,
};
use super::settings::{edit_user_config, load_config, managed};
use crate::error::{ApiError, ApiErrorCode};
use crate::models::{ProviderBody, ProviderPatch, ProviderView};

fn validate_id(id: &str) -> Result<(), ApiError> {
    let ok = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    ok.then_some(())
        .ok_or_else(|| invalid("provider id must be [a-z0-9_-], at most 64 characters"))
}

fn validate_wire(wire: &str) -> Result<String, ApiError> {
    let wire = wire.trim().to_ascii_lowercase();
    WIRES
        .contains(&wire.as_str())
        .then_some(wire)
        .ok_or_else(|| invalid(format!("wire must be one of {}", WIRES.join(", "))))
}

fn validate_auth(auth: &str) -> Result<String, ApiError> {
    let auth = auth.trim().to_ascii_lowercase();
    AUTHS
        .contains(&auth.as_str())
        .then_some(auth)
        .ok_or_else(|| invalid(format!("auth must be one of {}", AUTHS.join(", "))))
}

fn validate_base_url(raw: &str) -> Result<String, ApiError> {
    parse_base_url(raw)
        .ok()
        .map_err(|reason| invalid(format!("base URL {reason}")))
}

/// Add a custom provider (or configure a preset under an explicit id).
pub fn add(home: &Path, body: &ProviderBody) -> Result<ProviderView, ApiError> {
    let layered = load_config(home)?;
    if layered.is_managed("providers") {
        return Err(managed("providers"));
    }
    let base_url = validate_base_url(&body.base_url)?;
    let taken: Vec<String> = layered.effective.providers.keys().cloned().collect();
    let id = match body
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        Some(id) => {
            validate_id(id)?;
            id.to_string()
        }
        None => derive_provider_id(&base_url, &taken),
    };
    if layered.effective.providers.contains_key(&id) {
        return Err(ApiError::new(
            ApiErrorCode::Conflict,
            format!("provider '{id}' already exists"),
        ));
    }
    let preset = preset(&id);
    let wire = match body.wire.as_deref() {
        Some(wire) => validate_wire(wire)?,
        None => wire_name(&infer_wire(&id, &base_url, "")).to_string(),
    };
    let auth = match body.auth.as_deref() {
        Some(auth) => validate_auth(auth)?,
        None => preset
            .map(|p| auth_name(&p.auth))
            .unwrap_or("bearer")
            .to_string(),
    };
    let header = body
        .header
        .clone()
        .or_else(|| preset.and_then(|p| p.auth_header.map(str::to_string)));
    if auth == "custom_header" && header.as_deref().unwrap_or("").trim().is_empty() {
        return Err(invalid("auth 'custom_header' requires a header name"));
    }
    let entry = ProviderEntry {
        base_url,
        auth,
        header,
        api_key_env: body
            .api_key_env
            .clone()
            .filter(|env| !env.trim().is_empty()),
        api_key_envs: Vec::new(),
        models: body.models.clone(),
        wire: Some(wire),
        allow_private_network: body.allow_private_network.unwrap_or(false),
        source_url: None,
        custom_headers: BTreeMap::new(),
    };
    upsert_entry(home, &id, &entry)?;
    if let Some(key) = body.api_key.as_deref() {
        CredentialStore::new(home)
            .set(&id, key)
            .map_err(|error| internal(error.to_string()))?;
    }
    Ok(view(&id, Some(&entry), &layered.effective, home))
}

/// Change the given fields of a provider; a preset without an entry starts
/// from the preset defaults. An empty `api_key` removes the stored credential.
pub fn update(home: &Path, id: &str, patch: &ProviderPatch) -> Result<ProviderView, ApiError> {
    let layered = load_config(home)?;
    if layered.is_managed("providers") {
        return Err(managed("providers"));
    }
    let preset = preset(id);
    let mut entry = layered
        .effective
        .providers
        .get(id)
        .cloned()
        .or_else(|| preset.map(preset_entry))
        .ok_or_else(|| not_found(id))?;
    if let Some(base_url) = &patch.base_url {
        entry.base_url = validate_base_url(base_url)?;
    }
    if let Some(wire) = &patch.wire {
        entry.wire = Some(validate_wire(wire)?);
    }
    if let Some(auth) = &patch.auth {
        entry.auth = validate_auth(auth)?;
    }
    if let Some(header) = &patch.header {
        entry.header = Some(header.clone());
    }
    if entry.auth == "custom_header" && entry.header.as_deref().unwrap_or("").trim().is_empty() {
        return Err(invalid("auth 'custom_header' requires a header name"));
    }
    if let Some(env) = &patch.api_key_env {
        entry.api_key_env = Some(env.clone()).filter(|env| !env.trim().is_empty());
    }
    if let Some(models) = &patch.models {
        entry.models = models.clone();
    }
    if let Some(allow) = patch.allow_private_network {
        entry.allow_private_network = allow;
    }
    upsert_entry(home, id, &entry)?;
    if let Some(key) = patch.api_key.as_deref() {
        CredentialStore::new(home)
            .set(id, key)
            .map_err(|error| internal(error.to_string()))?;
    }
    let config = load_config(home)?.effective;
    Ok(view(id, Some(&entry), &config, home))
}

/// Remove a configured entry and its credential; presets without an entry
/// are not removable.
pub fn remove(home: &Path, id: &str) -> Result<(), ApiError> {
    let layered = load_config(home)?;
    if layered.is_managed("providers") {
        return Err(managed("providers"));
    }
    if !layered.user.providers.contains_key(id) {
        return Err(not_found(id));
    }
    edit_user_config(home, |document| {
        if let Some(TomlValue::Table(providers)) = document.get_mut("providers") {
            providers.remove(id);
            if providers.is_empty() {
                document.remove("providers");
            }
        }
        Ok(())
    })?;
    CredentialStore::new(home)
        .remove(id)
        .map_err(|error| internal(error.to_string()))
}

fn strip_nulls(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.retain(|_, value| !value.is_null());
            for value in map.values_mut() {
                strip_nulls(value);
            }
        }
        Value::Array(items) => {
            for item in items {
                strip_nulls(item);
            }
        }
        _ => {}
    }
}

/// Write one `[providers.<id>]` entry into the user document.
pub(super) fn upsert_entry(home: &Path, id: &str, entry: &ProviderEntry) -> Result<(), ApiError> {
    let mut value = serde_json::to_value(entry).map_err(|error| internal(error.to_string()))?;
    // TOML has no null: unset options are omitted, empty header maps dropped.
    strip_nulls(&mut value);
    if let Some(object) = value.as_object_mut()
        && object
            .get("custom_headers")
            .is_some_and(|headers| headers.as_object().is_some_and(|h| h.is_empty()))
    {
        object.remove("custom_headers");
    }
    let value = TomlValue::try_from(&value).map_err(|error| {
        invalid(format!(
            "provider entry is not representable in TOML: {error}"
        ))
    })?;
    edit_user_config(home, |document| {
        let providers = document
            .entry("providers")
            .or_insert_with(|| TomlValue::Table(toml::map::Map::new()));
        let table = providers
            .as_table_mut()
            .ok_or_else(|| invalid("'providers' must be a table"))?;
        table.insert(id.to_string(), value.clone());
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(
        base_url: &str,
        wire: Option<&str>,
        auth: Option<&str>,
        header: Option<&str>,
    ) -> ProviderBody {
        ProviderBody {
            id: Some("acme".into()),
            base_url: base_url.into(),
            wire: wire.map(str::to_string),
            auth: auth.map(str::to_string),
            header: header.map(str::to_string),
            api_key_env: None,
            api_key: None,
            models: Vec::new(),
            allow_private_network: None,
        }
    }

    #[test]
    fn wire_and_auth_names_round_trip_through_validation() {
        for wire in WIRES {
            assert_eq!(validate_wire(wire).unwrap(), *wire);
        }
        for auth in AUTHS {
            assert_eq!(validate_auth(auth).unwrap(), *auth);
        }
        assert!(validate_wire("grpc").is_err());
        assert!(validate_auth("basic").is_err());
        assert!(validate_id("Bad Id").is_err());
        assert!(validate_id("good-id_1").is_ok());
    }

    #[test]
    fn add_update_and_remove_a_custom_provider_without_leaking_the_key() {
        let home = tempfile::tempdir().expect("tempdir");
        let mut first = body("https://api.acme.test/v1", Some("openai-chat"), None, None);
        first.api_key = Some("sk-acme-123".into());
        first.models = vec!["a-1".into()];
        let added = add(home.path(), &first).expect("add");
        assert!(added.configured && added.has_key && !added.preset);
        assert_eq!(added.wire, "openai-chat");
        let config_toml = std::fs::read_to_string(home.path().join("config.toml")).unwrap();
        assert!(config_toml.contains("[providers.acme]"), "{config_toml}");
        assert!(
            !config_toml.contains("sk-acme"),
            "key leaked into config.toml"
        );
        assert!(CredentialStore::new(home.path()).get("acme").is_some());

        let conflict = add(
            home.path(),
            &body("https://api.acme.test/v1", None, None, None),
        )
        .expect_err("duplicate");
        assert_eq!(conflict.code, ApiErrorCode::Conflict);

        let patched = update(
            home.path(),
            "acme",
            &ProviderPatch {
                base_url: None,
                wire: None,
                auth: Some("bearer".into()),
                header: None,
                api_key_env: Some("ACME_KEY".into()),
                api_key: Some(String::new()),
                models: Some(vec!["a-1".into(), "a-2".into()]),
                allow_private_network: Some(true),
            },
        )
        .expect("update");
        assert_eq!(patched.models.len(), 2);
        assert_eq!(patched.auth, "bearer");
        assert!(CredentialStore::new(home.path()).get("acme").is_none());

        remove(home.path(), "acme").expect("remove");
        assert!(remove(home.path(), "acme").is_err());
        assert!(load_config(home.path()).unwrap().user.providers.is_empty());
    }

    #[test]
    fn bad_bodies_are_rejected_before_anything_is_written() {
        let home = tempfile::tempdir().expect("tempdir");
        assert!(add(home.path(), &body("not a url", None, None, None)).is_err());
        assert!(
            add(
                home.path(),
                &body("https://x.test", Some("grpc"), None, None)
            )
            .is_err()
        );
        let error = add(
            home.path(),
            &body("https://x.test", None, Some("custom_header"), None),
        )
        .expect_err("custom header without name");
        assert_eq!(error.code, ApiErrorCode::InvalidRequest);
        assert!(!home.path().join("config.toml").exists());
        let none = ProviderPatch {
            base_url: None,
            wire: None,
            auth: None,
            header: None,
            api_key_env: None,
            api_key: None,
            models: None,
            allow_private_network: None,
        };
        assert!(update(home.path(), "missing", &none).is_err());
    }
}
