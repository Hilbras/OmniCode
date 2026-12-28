//! JSON-Schema validation for subagent `output_schema` contracts (spec 0019c).

use serde_json::Value;

/// Validate a JSON Schema argument: accepts an object or a JSON object string.
pub fn coerce_output_schema(raw: &Value) -> Result<Value, String> {
    let schema = match raw {
        Value::Object(_) => raw.clone(),
        Value::String(text) => serde_json::from_str::<Value>(text.trim()).map_err(|_| {
            "output_schema must be a JSON Schema object, got a non-JSON string.".to_string()
        })?,
        _ => return Err("output_schema must be a JSON Schema object.".into()),
    };
    if !schema.is_object() {
        return Err("output_schema must be a JSON Schema object.".into());
    }
    if let Some(ty) = schema.get("type") {
        let valid = match ty {
            Value::String(t) => is_schema_type(t),
            Value::Array(list) => list.iter().all(|v| v.as_str().is_some_and(is_schema_type)),
            _ => false,
        };
        if !valid {
            return Err("output_schema has an invalid 'type'.".into());
        }
    }
    Ok(schema)
}

fn is_schema_type(ty: &str) -> bool {
    matches!(
        ty,
        "object" | "array" | "string" | "number" | "integer" | "boolean" | "null"
    )
}

/// Strip markdown fences and prose around the outermost `{...}`/`[...]`.
pub fn extract_json_candidate(text: &str) -> String {
    let raw = text.trim();
    let mut cleaned = raw.to_string();
    if cleaned.starts_with("```") {
        cleaned = cleaned
            .split_once('\n')
            .map(|(_, rest)| rest)
            .unwrap_or("")
            .to_string();
        if cleaned.trim_end().ends_with("```") {
            let trimmed = cleaned.trim_end();
            cleaned = trimmed[..trimmed.len() - 3].to_string();
        }
        cleaned = cleaned.trim().to_string();
        if cleaned.to_ascii_lowercase().starts_with("json\n") {
            cleaned = cleaned
                .split_once('\n')
                .map(|(_, rest)| rest)
                .unwrap_or("")
                .to_string();
        }
    }
    let mut spans: Vec<(usize, String)> = Vec::new();
    for (open, close) in [('{', '}'), ('[', ']')] {
        if let (Some(start), Some(end)) = (cleaned.find(open), cleaned.rfind(close))
            && end > start
        {
            spans.push((start, cleaned[start..=end].to_string()));
        }
    }
    spans.sort_by_key(|(start, _)| *start);
    for (_, candidate) in &spans {
        if serde_json::from_str::<Value>(candidate).is_ok() {
            return candidate.clone();
        }
    }
    spans
        .first()
        .map(|(_, candidate)| candidate.clone())
        .unwrap_or(cleaned)
}

/// Validate child final text against schema; returns `(valid, errors)`.
pub fn validate_output(text: &str, schema: &Value) -> (bool, Vec<String>) {
    let candidate = extract_json_candidate(text);
    if candidate.trim().is_empty() {
        return (
            false,
            vec!["response was empty — expected JSON matching the schema".into()],
        );
    }
    let parsed: Value = match serde_json::from_str(&candidate) {
        Ok(value) => value,
        Err(err) => return (false, vec![format!("response is not valid JSON: {err}")]),
    };
    let mut errors = Vec::new();
    validate_value(schema, &parsed, "$", &mut errors);
    errors.truncate(10);
    (errors.is_empty(), errors)
}

fn validate_value(schema: &Value, value: &Value, path: &str, errors: &mut Vec<String>) {
    let Some(obj) = schema.as_object() else {
        return;
    };
    if let Some(ty) = obj.get("type") {
        let ok = match ty {
            Value::String(t) => type_matches(t, value),
            Value::Array(list) => list
                .iter()
                .filter_map(Value::as_str)
                .any(|t| type_matches(t, value)),
            _ => true,
        };
        if !ok {
            errors.push(format!(
                "{path}: expected {}, got {}",
                ty,
                value_type(value)
            ));
            return;
        }
    }
    if let Some(allowed) = obj.get("enum").and_then(Value::as_array)
        && !allowed.contains(value)
    {
        let list: Vec<String> = allowed.iter().map(Value::to_string).collect();
        errors.push(format!("{path}: must be one of {}", list.join(", ")));
    }
    if let Some(values) = value.as_object() {
        if let Some(required) = obj.get("required").and_then(Value::as_array) {
            for key in required.iter().filter_map(Value::as_str) {
                if !values.contains_key(key) {
                    errors.push(format!("{path}: missing required property '{key}'"));
                }
            }
        }
        if let Some(props) = obj.get("properties").and_then(Value::as_object) {
            for (key, val) in values {
                if let Some(spec) = props.get(key) {
                    validate_value(spec, val, &format!("{path}.{key}"), errors);
                } else if obj.get("additionalProperties") == Some(&Value::Bool(false)) {
                    errors.push(format!("{path}: unexpected property '{key}'"));
                }
            }
        }
    }
    if let Some(items) = value.as_array() {
        if let Some(spec) = obj.get("items") {
            for (index, val) in items.iter().enumerate() {
                validate_value(spec, val, &format!("{path}[{index}]"), errors);
            }
        }
        if let Some(min) = obj.get("minItems").and_then(Value::as_u64)
            && (items.len() as u64) < min
        {
            errors.push(format!("{path}: must have at least {min} items"));
        }
        if let Some(max) = obj.get("maxItems").and_then(Value::as_u64)
            && (items.len() as u64) > max
        {
            errors.push(format!("{path}: must have at most {max} items"));
        }
    }
    if let Some(text) = value.as_str() {
        if let Some(min) = obj.get("minLength").and_then(Value::as_u64)
            && (text.chars().count() as u64) < min
        {
            errors.push(format!("{path}: must be at least {min} characters"));
        }
        if let Some(max) = obj.get("maxLength").and_then(Value::as_u64)
            && (text.chars().count() as u64) > max
        {
            errors.push(format!("{path}: must be at most {max} characters"));
        }
    }
    if let Some(num) = value.as_f64() {
        if let Some(min) = obj.get("minimum").and_then(Value::as_f64)
            && num < min
        {
            errors.push(format!("{path}: must be >= {min}"));
        }
        if let Some(max) = obj.get("maximum").and_then(Value::as_f64)
            && num > max
        {
            errors.push(format!("{path}: must be <= {max}"));
        }
    }
}

fn type_matches(ty: &str, value: &Value) -> bool {
    match ty {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64(),
        _ => true,
    }
}

fn value_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

pub fn append_output_contract(context: &str, schema: &Value) -> String {
    let schema_text = serde_json::to_string_pretty(schema).unwrap_or_else(|_| schema.to_string());
    let block = format!(
        "OUTPUT CONTRACT (machine-validated):\nYour FINAL response must be ONLY the JSON value that validates against this JSON Schema — no prose before or after it, no code fence, no explanation. Anything else costs a correction turn and, if it fails again, is handed to the caller unvalidated.\n{schema_text}"
    );
    let base = context.trim_end();
    if base.is_empty() {
        block
    } else {
        format!("{base}\n\n{block}")
    }
}

pub fn build_retry_message(errors: &[String]) -> String {
    let error_block = errors
        .iter()
        .map(|e| format!("- {e}"))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "Your previous final response was rejected by the output contract validator. Validation errors:\n{error_block}\n\nReply with ONLY the corrected JSON object matching the OUTPUT CONTRACT schema from your task context. No prose, no explanations."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validates_nested_schema_and_extracts_fences() {
        let schema = json!({
            "type": "object",
            "required": ["ok", "items"],
            "additionalProperties": false,
            "properties": {
                "ok": {"type": "boolean"},
                "items": {"type": "array", "items": {"type": "string"}}
            }
        });
        assert!(validate_output("{\"ok\": true, \"items\": [\"a\"]}", &schema).0);
        let fenced = validate_output("```json\n{\"ok\": true, \"items\": []}\n```", &schema);
        assert!(fenced.0, "{:?}", fenced.1);
        let (valid, errors) = validate_output("{\"ok\": 1, \"items\": [2], \"x\": 3}", &schema);
        assert!(!valid);
        assert!(errors.iter().any(|e| e.contains("$.ok")));
        assert!(errors.iter().any(|e| e.contains("$.items[0]")));
        assert!(errors.iter().any(|e| e.contains("unexpected property 'x'")));
        assert!(coerce_output_schema(&json!({"type": "object"})).is_ok());
        assert!(coerce_output_schema(&json!("{\"type\":\"array\"}")).is_ok());
        assert!(coerce_output_schema(&json!(1)).is_err());
    }
}
