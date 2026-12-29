//! Debug ZIP export (spec 0023d): session archive plus redacted config, logs
//! and environment summary; never importable as a session.

use std::collections::BTreeMap;
use std::fs;

use serde_json::json;

use crate::SessionStore;
use crate::archive::{ExportOptions, ExportResult, collect_session_entries, write_entries};
use crate::archive_format::{ARCHIVE_KIND_DEBUG, ArchiveFile};
use crate::transfer::redact_text;
use crate::transfer_error::TransferResult;

/// Export a debug ZIP: the session archive plus `debug/config.toml` (secrets
/// redacted), `debug/environment.json` (summary only) and redacted logs.
pub fn export_debug_zip(
    store: &SessionStore,
    session_id: &str,
    options: &ExportOptions,
) -> TransferResult<ExportResult> {
    let base_options = ExportOptions {
        include_global_log: false,
        ..options.clone()
    };
    let (meta, mut files) = collect_session_entries(store, session_id, &base_options)?;
    // Replace the raw session log with a redacted debug copy under debug/.
    let session_log_raw = files
        .iter()
        .find(|file| file.path == "logs/session/omnicode.log")
        .map(|file| file.bytes.clone());
    files.retain(|file| !file.path.starts_with("logs/"));
    if let Some(raw) = session_log_raw {
        let text = String::from_utf8_lossy(&raw);
        files.push(ArchiveFile::new(
            "debug/logs/session.log",
            redact_text(&text).into_bytes(),
        ));
    }
    if options.include_global_log {
        let path = store.home().join("logs").join("omnicode.log");
        if path.is_file() {
            let text = fs::read_to_string(&path)?;
            files.push(ArchiveFile::new(
                "debug/logs/global.log",
                redact_text(&text).into_bytes(),
            ));
        }
    }
    let config_path = store.home().join("config.toml");
    let config_text = fs::read_to_string(&config_path).unwrap_or_default();
    files.push(ArchiveFile::new(
        "debug/config.toml",
        redact_config_toml(&config_text).into_bytes(),
    ));
    files.push(ArchiveFile::new(
        "debug/environment.json",
        serde_json::to_vec_pretty(&environment_summary())?,
    ));
    write_entries(&meta, files, options, ARCHIVE_KIND_DEBUG)
}

/// Redact secrets from a TOML config document (malformed input falls back to
/// text-level redaction).
pub fn redact_config_toml(text: &str) -> String {
    let Ok(mut value) = toml::from_str::<toml::Value>(text) else {
        return redact_text(text);
    };
    redact_toml_value(&mut value);
    toml::to_string_pretty(&value).unwrap_or_else(|_| redact_text(text))
}

fn redact_toml_value(value: &mut toml::Value) {
    match value {
        toml::Value::Table(map) => {
            for (key, item) in map.iter_mut() {
                let lower = key.to_ascii_lowercase();
                if lower == "env" {
                    if let Some(env_table) = item.as_table_mut() {
                        for (_, env_value) in env_table.iter_mut() {
                            if !env_value.is_table() && !env_value.is_array() {
                                *env_value = toml::Value::String("<redacted>".into());
                            }
                        }
                    }
                    continue;
                }
                if crate::transfer::sensitive_key(&lower) && !item.is_table() && !item.is_array() {
                    *item = toml::Value::String("<redacted>".into());
                } else {
                    redact_toml_value(item);
                }
            }
        }
        toml::Value::Array(items) => {
            for item in items {
                redact_toml_value(item);
            }
        }
        toml::Value::String(text) => {
            let redacted = redact_text(text);
            if redacted != *text {
                *text = redacted;
            }
        }
        _ => {}
    }
}

/// Safe environment summary: OS/arch/version plus `OMNICODE_*` and a few shell
/// variables, with secret-like values redacted.
pub fn environment_summary() -> serde_json::Value {
    let mut env: BTreeMap<String, String> = BTreeMap::new();
    for (key, value) in std::env::vars() {
        let selected = key.starts_with("OMNICODE_")
            || matches!(key.as_str(), "SHELL" | "TERM" | "LANG" | "LC_ALL");
        if !selected {
            continue;
        }
        let lower = key.to_ascii_lowercase();
        let rendered = if crate::transfer::sensitive_key(&lower) {
            "<redacted>".to_string()
        } else {
            redact_text(&value)
        };
        env.insert(key, rendered);
    }
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "env": env,
    })
}
