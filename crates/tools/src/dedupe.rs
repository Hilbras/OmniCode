//! Turn-scoped read-only tool-call dedupe cache (spec 0018c).

use std::collections::BTreeMap;

use serde_json::Value;

use crate::contract::ToolResult;

/// Canonical cache key for `(name, args)`.
pub fn call_key(name: &str, args: &Value) -> String {
    format!("{name}:{}", canonical_json(args))
}

fn canonical_json(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let fields: Vec<String> = keys
                .into_iter()
                .map(|key| format!("{key}:{}", canonical_json(&map[key])))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        Value::Array(items) => {
            let fields: Vec<String> = items.iter().map(canonical_json).collect();
            format!("[{}]", fields.join(","))
        }
        other => other.to_string(),
    }
}

/// Read-only results seen during one turn.
#[derive(Debug, Default)]
pub struct TurnDedupe {
    cache: BTreeMap<String, ToolResult>,
}

impl TurnDedupe {
    pub fn new() -> Self {
        Self::default()
    }

    /// Return a cached read-only result marked `cached: true`.
    pub fn get(&self, name: &str, args: &Value) -> Option<ToolResult> {
        let mut result = self.cache.get(&call_key(name, args))?.clone();
        result.cached = true;
        Some(result)
    }

    /// Cache a non-cached result for later identical read-only calls.
    pub fn insert(&mut self, name: &str, args: &Value, result: &ToolResult) {
        let mut stored = result.clone();
        stored.cached = false;
        self.cache.insert(call_key(name, args), stored);
    }

    pub fn len(&self) -> usize {
        self.cache.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cache.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn caches_by_canonical_name_and_args() {
        let mut cache = TurnDedupe::new();
        let args_a = json!({"b": 2, "a": 1});
        let args_b = json!({"a": 1, "b": 2});
        assert!(cache.get("Read", &args_a).is_none());
        cache.insert("Read", &args_a, &ToolResult::ok("content"));
        let hit = cache.get("Read", &args_b).unwrap();
        assert!(hit.cached);
        assert_eq!(hit.content, "content");
        assert!(cache.get("Read", &json!({"a": 2})).is_none());
        assert_eq!(cache.len(), 1);
    }
}
