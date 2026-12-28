//! Minimal JSON-Schema description + validation for tool arguments.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Minimal JSON-Schema description of a tool's arguments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArgSchema {
    pub json: Value,
}

impl ArgSchema {
    /// Build an object schema from `(name, type, required, description)` rows.
    pub fn object(fields: &[(&str, &str, bool, &str)]) -> Self {
        let mut props = serde_json::Map::new();
        let mut required = Vec::new();
        for (name, ty, req, desc) in fields {
            props.insert(
                (*name).to_string(),
                serde_json::json!({ "type": ty, "description": desc }),
            );
            if *req {
                required.push((*name).to_string());
            }
        }
        Self {
            json: serde_json::json!({ "type": "object", "properties": props, "required": required }),
        }
    }

    pub fn empty() -> Self {
        Self {
            json: serde_json::json!({ "type": "object", "properties": {} }),
        }
    }
}

/// Minimal JSON-Schema validation for object schemas (type/required/enum).
pub fn validate_against(schema: &Value, args: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    let Some(obj) = args.as_object() else {
        issues.push("arguments must be a JSON object".to_string());
        return issues;
    };
    if let Some(required) = schema.get("required").and_then(|v| v.as_array()) {
        for r in required.iter().filter_map(|v| v.as_str()) {
            if !obj.contains_key(r) {
                issues.push(format!("missing required field '{r}'"));
            }
        }
    }
    if let Some(props) = schema.get("properties").and_then(|v| v.as_object()) {
        for (key, val) in obj {
            let Some(spec) = props.get(key) else {
                if schema.get("additionalProperties") == Some(&Value::Bool(false)) {
                    issues.push(format!("unknown field '{key}'"));
                }
                continue;
            };
            if let Some(ty) = spec.get("type").and_then(|v| v.as_str()) {
                let ok = match ty {
                    "string" => val.is_string(),
                    "number" | "integer" => val.is_number(),
                    "boolean" => val.is_boolean(),
                    "array" => val.is_array(),
                    "object" => val.is_object(),
                    _ => true,
                };
                if !ok {
                    issues.push(format!("field '{key}' must be {ty}"));
                }
            }
            if let Some(allowed) = spec.get("enum").and_then(|v| v.as_array())
                && !allowed.contains(val)
            {
                let list: Vec<String> = allowed.iter().map(|v| v.to_string()).collect();
                issues.push(format!("field '{key}' must be one of {}", list.join(", ")));
            }
        }
    }
    issues
}
