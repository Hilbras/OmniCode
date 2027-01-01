//! Minimal JSON Schema validation for `--json-schema` (spec 0027b).
//!
//! Supports the common keywords: `type` (string or array), `enum`, `const`,
//! `properties`, `required`, `additionalProperties`, `items`,
//! `minItems`/`maxItems`, `minLength`/`maxLength`, `pattern`,
//! `minimum`/`maximum`/`exclusiveMinimum`/`exclusiveMaximum`, `anyOf`,
//! `oneOf`, `allOf`, `not` and local `$ref` (`#/definitions/...` or
//! `#/$defs/...`). Unknown keywords are ignored.

use std::path::Path;

use regex::Regex;
use serde_json::Value;

const MAX_REF_DEPTH: usize = 64;

pub fn load_schema(path: &Path) -> Result<Value, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read JSON schema {}: {error}", path.display()))?;
    let parsed: Value = serde_json::from_str(&raw)
        .map_err(|error| format!("invalid JSON schema {}: {error}", path.display()))?;
    if !parsed.is_object() {
        return Err(format!(
            "JSON schema at {} must be an object.",
            path.display()
        ));
    }
    Ok(parsed)
}

/// Parse the final answer as JSON: the raw text, or a fenced ```json block.
pub fn parse_final_json(text: &str) -> Result<Value, String> {
    let trimmed = text.trim();
    if let Ok(value) = serde_json::from_str(trimmed) {
        return Ok(value);
    }
    if let Some(block) = fenced_block(trimmed)
        && let Ok(value) = serde_json::from_str(block.trim())
    {
        return Ok(value);
    }
    Err("the final answer is not valid JSON".into())
}

fn fenced_block(text: &str) -> Option<&str> {
    let start = text.find("```")?;
    let after = &text[start + 3..];
    let after = if after.len() >= 4 && after[..4].eq_ignore_ascii_case("json") {
        &after[4..]
    } else {
        after
    };
    let after = after.trim_start_matches(['\r', '\n']);
    let end = after.find("```")?;
    Some(&after[..end])
}

/// Validate the final answer text against the schema, returning the parsed JSON.
pub fn validate_output(schema: &Value, text: &str) -> Result<Value, String> {
    let value = parse_final_json(text)?;
    validate(schema, &value)?;
    Ok(value)
}

/// Validate one JSON value against a schema document.
pub fn validate(schema: &Value, value: &Value) -> Result<(), String> {
    let mut errors = Vec::new();
    collect_errors(schema, value, schema, "$", 0, &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

fn is_valid(schema: &Value, value: &Value, root: &Value, path: &str, depth: usize) -> bool {
    let mut errors = Vec::new();
    collect_errors(schema, value, root, path, depth, &mut errors);
    errors.is_empty()
}

fn collect_errors(
    schema: &Value,
    value: &Value,
    root: &Value,
    path: &str,
    depth: usize,
    errors: &mut Vec<String>,
) {
    if depth > MAX_REF_DEPTH {
        errors.push(format!("{path}: invalid schema: $ref nesting too deep"));
        return;
    }
    match schema {
        Value::Bool(true) => {}
        Value::Bool(false) => errors.push(format!("{path}: is not allowed")),
        Value::Object(map) => {
            if let Some(reference) = map.get("$ref").and_then(Value::as_str) {
                match resolve_ref(root, reference) {
                    Some(target) => {
                        collect_errors(target, value, root, path, depth + 1, errors);
                        return;
                    }
                    None => {
                        errors.push(format!(
                            "{path}: invalid schema: unresolved $ref {reference}"
                        ));
                        return;
                    }
                }
            }
            if let Some(expected) = map.get("type") {
                let types: Vec<&str> = match expected {
                    Value::String(name) => vec![name.as_str()],
                    Value::Array(items) => items.iter().filter_map(Value::as_str).collect(),
                    _ => {
                        errors.push(format!(
                            "{path}: invalid schema: type must be a string or array"
                        ));
                        return;
                    }
                };
                if let Some(unknown) = types.iter().find(|name| !known_type(name)) {
                    errors.push(format!("{path}: invalid schema: unknown type '{unknown}'"));
                    return;
                }
                if !types.iter().any(|name| type_matches(name, value)) {
                    errors.push(format!(
                        "{path}: expected {}; got {}",
                        types.join(" or "),
                        actual_type(value)
                    ));
                    return;
                }
            }
            if let Some(allowed) = map.get("enum").and_then(Value::as_array)
                && !allowed.iter().any(|candidate| candidate == value)
            {
                errors.push(format!("{path}: must be one of the allowed enum values"));
            }
            if let Some(expected) = map.get("const")
                && expected != value
            {
                errors.push(format!("{path}: must equal the const value"));
            }
            if let Some(number) = value.as_f64() {
                if let Some(min) = map.get("minimum").and_then(Value::as_f64)
                    && number < min
                {
                    errors.push(format!("{path}: must be >= {min}"));
                }
                if let Some(max) = map.get("maximum").and_then(Value::as_f64)
                    && number > max
                {
                    errors.push(format!("{path}: must be <= {max}"));
                }
                if let Some(min) = map.get("exclusiveMinimum").and_then(Value::as_f64)
                    && number <= min
                {
                    errors.push(format!("{path}: must be > {min}"));
                }
                if let Some(max) = map.get("exclusiveMaximum").and_then(Value::as_f64)
                    && number >= max
                {
                    errors.push(format!("{path}: must be < {max}"));
                }
            }
            if let Some(text) = value.as_str() {
                let chars = text.chars().count() as u64;
                if let Some(min) = map.get("minLength").and_then(Value::as_u64)
                    && chars < min
                {
                    errors.push(format!("{path}: must be at least {min} characters"));
                }
                if let Some(max) = map.get("maxLength").and_then(Value::as_u64)
                    && chars > max
                {
                    errors.push(format!("{path}: must be at most {max} characters"));
                }
                if let Some(pattern) = map.get("pattern").and_then(Value::as_str) {
                    match Regex::new(pattern) {
                        Ok(regex) => {
                            if !regex.is_match(text) {
                                errors.push(format!("{path}: must match pattern {pattern}"));
                            }
                        }
                        Err(error) => {
                            errors.push(format!("{path}: invalid schema: bad pattern: {error}"));
                        }
                    }
                }
            }
            if let Some(array) = value.as_array() {
                if let Some(min) = map.get("minItems").and_then(Value::as_u64)
                    && (array.len() as u64) < min
                {
                    errors.push(format!("{path}: must have at least {min} items"));
                }
                if let Some(max) = map.get("maxItems").and_then(Value::as_u64)
                    && (array.len() as u64) > max
                {
                    errors.push(format!("{path}: must have at most {max} items"));
                }
                if let Some(items) = map.get("items") {
                    if let Some(tuple) = items.as_array() {
                        for (index, item) in array.iter().enumerate() {
                            if let Some(item_schema) = tuple.get(index) {
                                collect_errors(
                                    item_schema,
                                    item,
                                    root,
                                    &format!("{path}[{index}]"),
                                    depth,
                                    errors,
                                );
                            }
                        }
                    } else {
                        for (index, item) in array.iter().enumerate() {
                            collect_errors(
                                items,
                                item,
                                root,
                                &format!("{path}[{index}]"),
                                depth,
                                errors,
                            );
                        }
                    }
                }
            }
            if let Some(object) = value.as_object() {
                if let Some(required) = map.get("required").and_then(Value::as_array) {
                    for key in required.iter().filter_map(Value::as_str) {
                        if !object.contains_key(key) {
                            errors.push(format!("{path}: missing required property \"{key}\""));
                        }
                    }
                }
                let properties = map.get("properties").and_then(Value::as_object);
                if let Some(properties) = properties {
                    for (key, sub_schema) in properties {
                        if let Some(sub_value) = object.get(key) {
                            collect_errors(
                                sub_schema,
                                sub_value,
                                root,
                                &format!("{path}.{key}"),
                                depth,
                                errors,
                            );
                        }
                    }
                }
                if let Some(additional) = map.get("additionalProperties") {
                    for (key, sub_value) in object {
                        let declared = properties.is_some_and(|props| props.contains_key(key));
                        if declared {
                            continue;
                        }
                        match additional {
                            Value::Bool(false) => errors.push(format!(
                                "{path}: additional property \"{key}\" is not allowed"
                            )),
                            Value::Bool(true) => {}
                            sub_schema => collect_errors(
                                sub_schema,
                                sub_value,
                                root,
                                &format!("{path}.{key}"),
                                depth,
                                errors,
                            ),
                        }
                    }
                }
            }
            for keyword in ["allOf"] {
                if let Some(branches) = map.get(keyword).and_then(Value::as_array) {
                    for branch in branches {
                        collect_errors(branch, value, root, path, depth, errors);
                    }
                }
            }
            if let Some(branches) = map.get("anyOf").and_then(Value::as_array)
                && !branches
                    .iter()
                    .any(|branch| is_valid(branch, value, root, path, depth))
            {
                errors.push(format!("{path}: must match a schema in anyOf"));
            }
            if let Some(branches) = map.get("oneOf").and_then(Value::as_array) {
                let matched = branches
                    .iter()
                    .filter(|branch| is_valid(branch, value, root, path, depth))
                    .count();
                if matched != 1 {
                    errors.push(format!(
                        "{path}: must match exactly one schema in oneOf (matched {matched})"
                    ));
                }
            }
            if let Some(branch) = map.get("not")
                && is_valid(branch, value, root, path, depth)
            {
                errors.push(format!("{path}: must not match the 'not' schema"));
            }
        }
        _ => errors.push(format!(
            "{path}: invalid schema: expected an object or boolean"
        )),
    }
}

fn resolve_ref<'a>(root: &'a Value, reference: &str) -> Option<&'a Value> {
    let pointer = reference.strip_prefix('#')?;
    if !pointer.is_empty() && !pointer.starts_with('/') {
        return None;
    }
    root.pointer(pointer)
}

fn known_type(name: &str) -> bool {
    matches!(
        name,
        "object" | "array" | "string" | "number" | "integer" | "boolean" | "null"
    )
}

fn type_matches(name: &str, value: &Value) -> bool {
    match name {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => {
            value.is_i64()
                || value.is_u64()
                || value.as_f64().is_some_and(|number| number.fract() == 0.0)
        }
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => false,
    }
}

fn actual_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

#[cfg(test)]
#[path = "json_schema_tests.rs"]
mod tests;
