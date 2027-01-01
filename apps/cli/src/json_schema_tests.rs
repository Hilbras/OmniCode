use super::*;
use serde_json::json;

#[test]
fn validates_types_required_properties_enums_and_refs() {
    let schema = json!({
        "type": "object",
        "required": ["answer", "count"],
        "additionalProperties": false,
        "properties": {
            "answer": {"type": "string", "minLength": 1},
            "count": {"type": "integer", "minimum": 1},
            "kind": {"enum": ["a", "b"]},
            "items": {"type": "array", "items": {"$ref": "#/$defs/item"}}
        },
        "$defs": {"item": {"type": "object", "required": ["id"], "properties": {"id": {"type": "string"}}}}
    });
    assert!(validate(&schema, &json!({"answer": "ok", "count": 2})).is_ok());
    assert!(
        validate(&schema, &json!({"answer": "ok"}))
            .unwrap_err()
            .contains("count")
    );
    assert!(
        validate(&schema, &json!({"answer": "ok", "count": 0}))
            .unwrap_err()
            .contains(">= 1")
    );
    assert!(
        validate(&schema, &json!({"answer": "ok", "count": 1, "extra": true}))
            .unwrap_err()
            .contains("additional property")
    );
    assert!(
        validate(&schema, &json!({"answer": "ok", "count": 1, "kind": "c"}))
            .unwrap_err()
            .contains("enum")
    );
    assert!(
        validate(
            &schema,
            &json!({"answer": "ok", "count": 1, "items": [{"id": "x"}]})
        )
        .is_ok()
    );
    let error = validate(&schema, &json!({"answer": "ok", "count": 1, "items": [{}]})).unwrap_err();
    assert!(error.contains("items[0]"), "{error}");
    assert!(error.contains("required property \"id\""), "{error}");
}

#[test]
fn accepts_fenced_json_and_rejects_prose() {
    let schema = json!({"type": "object", "required": ["ok"]});
    assert!(parse_final_json("```json\n{\"ok\": true}\n```").is_ok());
    assert!(parse_final_json("sure: {\"ok\": true}").is_err());
    assert!(validate_output(&schema, "```json\n{\"ok\": true}\n```").is_ok());
}
