//! Config views and edits over the layered config, plus the TOML document
//! editor every settings route shares (spec 0025d R34–R35). Reads show the
//! effective (user + managed) document with secrets redacted; writes only ever
//! touch the user document and never a managed section.

use std::path::Path;

use omnicode_config::layered::{Layered, load, load_with, managed_config_path, write_toml_atomic};
use omnicode_config::{Config, parse_toml};
use serde_json::{Value, json};
use toml::Value as TomlValue;

use crate::error::{ApiError, ApiErrorCode};

/// Keys whose string values never leave the daemon.
const SECRET_KEYS: &[&str] = &[
    "api_key",
    "token",
    "secret",
    "password",
    "authorization",
    "access_token",
    "refresh_token",
];
/// Maps in which every string value is a secret (custom headers, env).
const SECRET_MAPS: &[&str] = &["custom_headers", "headers", "env"];

/// The layered config for `home`, or `500 internal` naming the parse error.
pub fn load_config(home: &Path) -> Result<Layered, ApiError> {
    load(home).map_err(|error| ApiError::new(ApiErrorCode::Internal, error.to_string()))
}

/// The layered config for `home` with an explicit managed document path.
pub(crate) fn load_config_with(
    home: &Path,
    managed_path: Option<std::path::PathBuf>,
) -> Result<Layered, ApiError> {
    load_with(home, managed_path)
        .map_err(|error| ApiError::new(ApiErrorCode::Internal, error.to_string()))
}

/// `403 managed_policy`: the section is locked by the managed document.
pub fn managed(section: &str) -> ApiError {
    ApiError::new(
        ApiErrorCode::ManagedPolicy,
        format!("config section '{section}' is managed by policy"),
    )
}

/// Replace secret values with `[redacted]`; key *names* such as
/// `api_key_env` stay visible because they are not secrets.
pub fn redact(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| {
                    let redacted = if SECRET_MAPS.contains(&key.as_str()) {
                        redact_map(value)
                    } else if SECRET_KEYS.contains(&key.as_str()) && value.is_string() {
                        json!("[redacted]")
                    } else {
                        redact(value)
                    };
                    (key.clone(), redacted)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(redact).collect()),
        other => other.clone(),
    }
}

fn redact_map(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, _)| (key.clone(), json!("[redacted]")))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Effective config as a redacted JSON object.
pub fn sections(layered: &Layered) -> Value {
    let value = serde_json::to_value(&layered.effective).unwrap_or_else(|_| json!({}));
    redact(&value)
}

/// Apply a settings patch to the user document: `set` entries merge into
/// their top-level section (tables recursively, anything else replaces) and
/// `unset` dotted paths remove a key. Managed sections are refused, the result
/// must parse as a whole `Config`, and the file is rewritten atomically.
pub fn patch_config(
    home: &Path,
    set: Option<&Value>,
    unset: &[String],
) -> Result<Layered, ApiError> {
    patch_config_with(home, set, unset, managed_config_path())
}

/// [`patch_config`] with an explicit managed document path (tests).
pub(crate) fn patch_config_with(
    home: &Path,
    set: Option<&Value>,
    unset: &[String],
    managed_path: Option<std::path::PathBuf>,
) -> Result<Layered, ApiError> {
    let layered = load_config_with(home, managed_path.clone())?;
    let known = known_sections();
    if let Some(Value::Object(set)) = set {
        for section in set.keys() {
            if layered.is_managed(section) {
                return Err(managed(section));
            }
            if !known.contains(section) {
                return Err(invalid(format!("unknown config section '{section}'")));
            }
        }
    }
    for path in unset {
        if let Some(section) = path.split('.').next()
            && layered.is_managed(section)
        {
            return Err(managed(section));
        }
    }
    edit_user_config(home, |document| {
        if let Some(set) = set {
            let incoming = json_to_toml(set)?;
            merge_into_table(document, incoming);
        }
        for path in unset {
            unset_path(document, path)?;
        }
        Ok(())
    })?;
    load_config_with(home, managed_path)
}

/// Read the user document as a TOML table, apply `edit`, validate the result
/// as a whole `Config` and write it back atomically (0600).
pub(crate) fn edit_user_config(
    home: &Path,
    edit: impl FnOnce(&mut toml::map::Map<String, TomlValue>) -> Result<(), ApiError>,
) -> Result<Config, ApiError> {
    let path = home.join("config.toml");
    let mut document = match std::fs::read_to_string(&path) {
        Ok(text) => toml::from_str::<TomlValue>(&text).map_err(|error| {
            ApiError::new(
                ApiErrorCode::Internal,
                format!("{}: {error}", path.display()),
            )
        })?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            TomlValue::Table(toml::map::Map::new())
        }
        Err(error) => {
            return Err(ApiError::new(
                ApiErrorCode::Internal,
                format!("{}: {error}", path.display()),
            ));
        }
    };
    let table = document
        .as_table_mut()
        .ok_or_else(|| ApiError::new(ApiErrorCode::Internal, "config.toml must be a TOML table"))?;
    edit(table)?;
    let text = toml::to_string_pretty(&document)
        .map_err(|error| invalid(format!("config cannot be serialized: {error}")))?;
    parse_toml(&text).map_err(|error| invalid(format!("invalid config: {error}")))?;
    write_toml_atomic(&path, &text)
        .map_err(|error| ApiError::new(ApiErrorCode::Internal, error.to_string()))?;
    parse_toml(&text).map_err(|error| ApiError::new(ApiErrorCode::Internal, error.to_string()))
}

/// Every top-level section name of `Config`. Taken from the derived JSON
/// schema, not from serialized defaults: sections that are skipped when
/// default (`daemon`, `models`, …) still accept a patch.
pub(crate) fn known_sections() -> Vec<String> {
    serde_json::to_value(schemars::schema_for!(Config))
        .ok()
        .and_then(|schema| {
            schema
                .get("properties")
                .and_then(|properties| properties.as_object())
                .map(|map| map.keys().cloned().collect())
        })
        .unwrap_or_default()
}

fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::new(ApiErrorCode::InvalidRequest, message)
}

fn json_to_toml(value: &Value) -> Result<TomlValue, ApiError> {
    TomlValue::try_from(value)
        .map_err(|error| invalid(format!("value is not representable in TOML: {error}")))
}

/// Merge a JSON-shaped settings object into the document table: a table
/// value merges key by key (`deep_merge`), anything else replaces the key.
fn merge_into_table(document: &mut toml::map::Map<String, TomlValue>, incoming: TomlValue) {
    let TomlValue::Table(incoming) = incoming else {
        return;
    };
    for (key, value) in incoming {
        match document.get_mut(&key) {
            Some(slot) => deep_merge(slot, value),
            None => {
                document.insert(key, value);
            }
        }
    }
}

/// Merge `incoming` into `target`: two tables merge key by key, anything
/// else replaces the target value.
fn deep_merge(target: &mut TomlValue, incoming: TomlValue) {
    match (target, incoming) {
        (TomlValue::Table(target), TomlValue::Table(incoming)) => {
            for (key, value) in incoming {
                match target.get_mut(&key) {
                    Some(slot) => deep_merge(slot, value),
                    None => {
                        target.insert(key, value);
                    }
                }
            }
        }
        (target, incoming) => *target = incoming,
    }
}

/// Remove the value at a dotted path; a missing path is not an error.
fn unset_path(
    document: &mut toml::map::Map<String, TomlValue>,
    path: &str,
) -> Result<(), ApiError> {
    let mut parts = path.split('.').peekable();
    let mut table = document;
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            table.remove(part);
            return Ok(());
        }
        match table.get_mut(part) {
            Some(TomlValue::Table(inner)) => table = inner,
            _ => return Ok(()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redaction_hides_secret_values_but_not_key_names() {
        let redacted = redact(&json!({
            "api_key": "sk-1",
            "api_key_env": "MY_KEY",
            "custom_headers": { "x-api-key": "abc", "x-trace": "t" },
            "nested": [{ "token": "t", "keep": 1 }],
            "password": null,
        }));
        assert_eq!(redacted["api_key"], "[redacted]");
        assert_eq!(redacted["api_key_env"], "MY_KEY");
        assert_eq!(redacted["custom_headers"]["x-api-key"], "[redacted]");
        assert_eq!(redacted["custom_headers"]["x-trace"], "[redacted]");
        assert_eq!(redacted["nested"][0]["token"], "[redacted]");
        assert_eq!(redacted["nested"][0]["keep"], 1);
        assert!(redacted["password"].is_null());
    }

    #[test]
    fn patches_merge_tables_refuse_managed_and_unknown_sections() {
        let home = tempfile::tempdir().expect("tempdir");
        let user = home.path().join("config.toml");
        std::fs::write(&user, "[model]\nprovider = \"a\"\nmodel = \"m\"\n").expect("user");
        let set = json!({ "model": { "model": "m2" }, "compaction": { "keep_tokens": 5 } });
        let layered = patch_config_with(home.path(), Some(&set), &[], None).expect("patch");
        assert_eq!(layered.user.model.model, "m2");
        assert_eq!(layered.user.model.provider, "a");
        assert_eq!(layered.user.compaction.keep_tokens, Some(5));
        let managed = home.path().join("managed.toml");
        std::fs::write(&managed, "[model]\nmodel = \"locked\"\n").expect("managed");
        let error = patch_config_with(
            home.path(),
            Some(&json!({ "model": { "model": "x" } })),
            &[],
            Some(managed.clone()),
        )
        .expect_err("managed");
        assert_eq!(error.code, ApiErrorCode::ManagedPolicy);
        // The user file is untouched by a refused patch.
        let kept = parse_toml(&std::fs::read_to_string(&user).unwrap()).expect("user file");
        assert_eq!(kept.model.model, "m2");
        let layered = patch_config_with(home.path(), None, &[], Some(managed)).expect("reload");
        assert_eq!(layered.effective.model.model, "locked");
        let error = patch_config_with(home.path(), Some(&json!({ "bogus": {} })), &[], None)
            .expect_err("unknown");
        assert_eq!(error.code, ApiErrorCode::InvalidRequest);
    }

    #[test]
    fn unset_removes_dotted_paths_and_invalid_values_are_refused() {
        let home = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            home.path().join("config.toml"),
            "[model]\nmodel = \"m\"\n\n[providers.p]\nbase_url = \"https://p.test\"\nauth = \"bearer\"\n",
        )
        .expect("user");
        let layered =
            patch_config_with(home.path(), None, &["providers.p".into()], None).expect("unset");
        assert!(layered.user.providers.is_empty());
        let error = patch_config_with(
            home.path(),
            Some(&json!({ "model": { "bogus": 1 } })),
            &[],
            None,
        )
        .expect_err("invalid");
        assert_eq!(error.code, ApiErrorCode::InvalidRequest);
        let error = patch_config_with(
            home.path(),
            Some(&json!({ "model": { "context_window": null } })),
            &[],
            None,
        )
        .expect_err("null");
        assert_eq!(error.code, ApiErrorCode::InvalidRequest);
    }
}
