//! Transfer sanitize/metadata helpers (spec 0023d), kept out of
//! `transfer.rs` for file size.

use std::collections::BTreeMap;

use omnicode_protocol::EventRecord;
use serde_json::Value;

use crate::transfer::{TransferSkillMeta, TransferToolMeta};

pub(crate) fn sensitive_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    [
        "token",
        "secret",
        "password",
        "passwd",
        "api_key",
        "apikey",
        "authorization",
        "cookie",
        "credential",
        "private_key",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Redact token-shaped secrets from text (used by transfer sanitize/debug zip).
pub(crate) fn redact_text(text: &str) -> String {
    let mut out = crate::meta_sanitize::redact_tokens(text);
    for prefix in ["x-api-key:", "x-api-key="] {
        out = redact_after(&out, prefix);
    }
    out
}

fn redact_after(text: &str, marker: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    while let Some(rel) = lower[cursor..].find(marker) {
        let start = cursor + rel;
        let value_start = start + marker.len();
        let value_end = text[value_start..]
            .find(|ch: char| ch.is_whitespace() || ch == ';' || ch == ',')
            .map(|offset| value_start + offset)
            .unwrap_or(text.len());
        out.push_str(&text[cursor..value_start]);
        out.push_str("[redacted]");
        cursor = value_end;
    }
    out.push_str(&text[cursor..]);
    out
}

pub(crate) fn sanitize_value(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                if sensitive_key(key) && !item.is_null() {
                    *item = Value::String("[redacted]".into());
                } else {
                    sanitize_value(item);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                sanitize_value(item);
            }
        }
        Value::String(text) => {
            let redacted = redact_text(text);
            if redacted != *text {
                *text = redacted;
            }
        }
        _ => {}
    }
}

pub(crate) fn collect_tool_and_skill_metadata(
    records: &[EventRecord],
) -> (Vec<TransferToolMeta>, Vec<TransferSkillMeta>) {
    let mut tools: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let mut skills: BTreeMap<String, u64> = BTreeMap::new();
    for record in records {
        match record.kind.as_str() {
            "tool_call" => {
                if let Some(calls) = record.payload.get("calls").and_then(Value::as_array) {
                    for call in calls {
                        if call.get("name").and_then(Value::as_str) == Some("Skill")
                            && let Some(name) = call
                                .get("args")
                                .and_then(|args| args.get("name"))
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|name| !name.is_empty())
                        {
                            *skills.entry(name.to_string()).or_insert(0) += 1;
                        }
                    }
                }
            }
            "tool_result" => {
                let name = record
                    .payload
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                let is_error = record
                    .payload
                    .get("is_error")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let entry = tools.entry(name.to_string()).or_insert((0, 0));
                entry.0 += 1;
                if is_error {
                    entry.1 += 1;
                }
            }
            _ => {}
        }
    }
    let tools = tools
        .into_iter()
        .map(|(name, (calls, errors))| TransferToolMeta {
            name,
            calls,
            errors,
        })
        .collect();
    let skills = skills
        .into_iter()
        .map(|(name, activations)| TransferSkillMeta { name, activations })
        .collect();
    (tools, skills)
}
