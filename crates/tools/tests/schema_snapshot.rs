//! Tool schema ordering is canonical and byte-stable across builds.

use std::sync::Arc;

use async_trait::async_trait;
use omnicode_tools::contract::{Tool, ToolContext, ToolMeta, ToolResult};
use omnicode_tools::registry::Registry;
use serde_json::{Value, json};

struct Dummy {
    meta: ToolMeta,
}

#[async_trait]
impl Tool for Dummy {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }
    async fn execute(&self, _args: Value, _ctx: &ToolContext) -> ToolResult {
        ToolResult::ok("ok")
    }
}

fn dummy(name: &str) -> Arc<Dummy> {
    let description = format!("{name} description");
    Arc::new(Dummy {
        meta: ToolMeta::new(
            name,
            &description,
            json!({"type": "object", "properties": {
                "b": {"type": "string"},
                "a": {"type": "integer"},
            }}),
        ),
    })
}

fn build(order: &[&str]) -> Registry {
    let mut registry = Registry::new();
    for name in order {
        registry.register(dummy(name));
    }
    registry
}

#[test]
fn schema_order_is_sorted_regardless_of_registration_order() {
    let forward = build(&["Zeta", "Alpha", "Mid"]);
    let backward = build(&["Mid", "Alpha", "Zeta"]);
    let schema_a = forward.provider_schema();
    let schema_b = backward.provider_schema();
    assert_eq!(
        serde_json::to_string(&schema_a).unwrap(),
        serde_json::to_string(&schema_b).unwrap()
    );
    let names: Vec<&str> = schema_a
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["Alpha", "Mid", "Zeta"]);
}

#[test]
fn builtin_registry_schema_is_byte_identical_across_builds() {
    let first = omnicode_tools::builtins::registry();
    let second = omnicode_tools::builtins::registry();
    let json_a = serde_json::to_string(&first.provider_schema()).unwrap();
    let json_b = serde_json::to_string(&second.provider_schema()).unwrap();
    assert_eq!(json_a, json_b);
    let schema = first.provider_schema();
    let names: Vec<&str> = schema
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted);
    assert!(names.contains(&"Read"));
    assert!(names.contains(&"Bash"));
    // Repeated serialization stays byte-identical within one build too.
    assert_eq!(
        json_a,
        serde_json::to_string(&first.provider_schema()).unwrap()
    );
}
