//! Persisted client UI state (spec 0025e R51): a small JSON object per home
//! under `<home>/gui/state.json`, written atomically with 0600. Clients keep
//! layout and selection state here so it survives reloads without touching
//! config.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::error::{ApiError, ApiErrorCode};

/// Whole-state size cap.
pub const MAX_STATE_BYTES: usize = 256 * 1024;
/// Number of top-level keys kept.
pub const MAX_KEYS: usize = 128;

fn state_path(home: &Path) -> PathBuf {
    home.join("gui").join("state.json")
}

fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::new(ApiErrorCode::InvalidRequest, message)
}

fn internal(message: impl Into<String>) -> ApiError {
    ApiError::new(ApiErrorCode::Internal, message)
}

/// The stored state; a missing or malformed file reads as `{}`.
pub fn read(home: &Path) -> Map<String, Value> {
    std::fs::read_to_string(state_path(home))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

fn write(home: &Path, state: &Map<String, Value>) -> Result<(), ApiError> {
    if state.len() > MAX_KEYS {
        return Err(invalid(format!("GUI state holds at most {MAX_KEYS} keys")));
    }
    let text = serde_json::to_string_pretty(&Value::Object(state.clone()))
        .map_err(|error| internal(error.to_string()))?;
    if text.len() > MAX_STATE_BYTES {
        return Err(invalid(format!(
            "GUI state is larger than {MAX_STATE_BYTES} bytes"
        )));
    }
    let path = state_path(home);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| internal(error.to_string()))?;
    }
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let write = || -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.create(true).truncate(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        std::io::Write::write_all(&mut file, text.as_bytes())?;
        file.sync_all()
    };
    write().map_err(|error| internal(error.to_string()))?;
    std::fs::rename(&tmp, &path).map_err(|error| internal(error.to_string()))
}

/// One key's value, `None` when unset.
pub fn get(home: &Path, key: &str) -> Option<Value> {
    read(home).remove(key)
}

/// Set one key (a JSON `null` removes it); returns the value stored.
pub fn put(home: &Path, key: &str, value: Value) -> Result<Option<Value>, ApiError> {
    validate_key(key)?;
    let mut state = read(home);
    let stored = if value.is_null() {
        state.remove(key);
        None
    } else {
        state.insert(key.to_string(), value.clone());
        Some(value)
    };
    write(home, &state)?;
    Ok(stored)
}

/// Replace the whole state.
pub fn replace(home: &Path, value: &Value) -> Result<Map<String, Value>, ApiError> {
    let Some(object) = value.as_object() else {
        return Err(invalid("GUI state must be a JSON object"));
    };
    for key in object.keys() {
        validate_key(key)?;
    }
    write(home, object)?;
    Ok(object.clone())
}

/// Remove one key, reporting whether it existed.
pub fn delete(home: &Path, key: &str) -> Result<bool, ApiError> {
    validate_key(key)?;
    let mut state = read(home);
    let existed = state.remove(key).is_some();
    if existed {
        write(home, &state)?;
    }
    Ok(existed)
}

fn validate_key(key: &str) -> Result<(), ApiError> {
    let ok = !key.is_empty()
        && key.len() <= 64
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'));
    ok.then_some(())
        .ok_or_else(|| invalid("GUI state key must be [A-Za-z0-9._:-], 1–64 characters"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_round_trip_are_bounded_and_null_removes() {
        let home = tempfile::tempdir().expect("tempdir");
        assert!(read(home.path()).is_empty());
        let stored = put(home.path(), "layout.sidebar", json!({ "width": 280 })).expect("put");
        assert_eq!(stored, Some(json!({ "width": 280 })));
        assert_eq!(
            get(home.path(), "layout.sidebar"),
            Some(json!({ "width": 280 }))
        );
        assert_eq!(get(home.path(), "missing"), None);
        assert!(put(home.path(), "bad key", json!(1)).is_err());
        assert!(put(home.path(), "", json!(1)).is_err());
        let removed = put(home.path(), "layout.sidebar", Value::Null).expect("null");
        assert_eq!(removed, None);
        assert!(get(home.path(), "layout.sidebar").is_none());
        assert!(replace(home.path(), &json!([1, 2])).is_err());
        let replaced = replace(home.path(), &json!({ "a": 1, "b": 2 })).expect("replace");
        assert_eq!(replaced.len(), 2);
        assert!(delete(home.path(), "a").expect("delete"));
        assert!(!delete(home.path(), "a").expect("delete again"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(state_path(home.path()))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }
}
