//! OpenAI-compatible reasoning-field extraction (spec 0029b).
//!
//! The Chat Completions ecosystem uses three de-facto keys:
//! `reasoning_content` (DeepSeek/vLLM/gateways), `reasoning_details`
//! (OpenRouter) and `reasoning` (GPT-OSS/newer vLLM). Inbound scan order is
//! fixed; an explicit `reasoning_key` from model metadata restricts both
//! inbound extraction and outbound serialization.

use serde_json::Value;

use crate::types::{Block, Message};

/// Known reasoning field names in inbound scan order.
pub const KNOWN_REASONING_KEYS: [&str; 3] = ["reasoning_content", "reasoning_details", "reasoning"];

/// Default outbound reasoning key before any dialect is observed.
pub const DEFAULT_REASONING_KEY: &str = "reasoning_content";

fn text_from_value(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        Value::Array(items) => {
            let joined = items
                .iter()
                .filter_map(|item| {
                    item.get("text")
                        .or_else(|| item.get("summary"))
                        .or_else(|| item.get("content"))
                        .and_then(Value::as_str)
                })
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            (!joined.is_empty()).then_some(joined)
        }
        _ => None,
    }
}

/// Extract reasoning text from an inbound message/delta object, returning the
/// wire key it was found under. With `explicit_key`, only that key is
/// consulted.
pub fn extract_reasoning(source: &Value, explicit_key: Option<&str>) -> Option<(String, String)> {
    let object = source.as_object()?;
    let explicit = explicit_key.map(str::trim).filter(|key| !key.is_empty());
    let keys: Vec<&str> = match explicit {
        Some(key) => vec![key],
        None => KNOWN_REASONING_KEYS.to_vec(),
    };
    for key in keys {
        if let Some(text) = object.get(key).and_then(text_from_value) {
            return Some((key.to_string(), text));
        }
    }
    None
}

/// Whether history contains any assistant thinking blocks.
pub fn history_has_thinking(messages: &[Message]) -> bool {
    messages.iter().any(|message| {
        message
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Thinking { .. }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scans_known_keys_in_order_and_honors_explicit_key() {
        let delta = json!({
            "reasoning": "third",
            "reasoning_content": "first",
        });
        assert_eq!(
            extract_reasoning(&delta, None),
            Some(("reasoning_content".into(), "first".into()))
        );
        assert_eq!(
            extract_reasoning(&delta, Some("reasoning")),
            Some(("reasoning".into(), "third".into()))
        );
        assert_eq!(extract_reasoning(&delta, Some("other")), None);
    }

    #[test]
    fn supports_openrouter_array_details() {
        let delta = json!({
            "reasoning_details": [
                {"type": "reasoning.text", "text": "part one"},
                {"type": "reasoning.text", "text": "part two"},
            ]
        });
        assert_eq!(
            extract_reasoning(&delta, None),
            Some(("reasoning_details".into(), "part one\npart two".into()))
        );
    }
}
