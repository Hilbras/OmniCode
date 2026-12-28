//! Tool contract law tests (spec 0021d): three-value results, validation,
//! registry overlays/snapshots/name normalization.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use omnicode_tools::contract::{Tool, ToolContext, ToolMeta, ToolResult};
use omnicode_tools::{Registry, Scheduler};
use serde_json::{Value, json};

struct FnTool {
    meta: ToolMeta,
    run: Box<dyn Fn(Value) -> ToolResult + Send + Sync>,
}

#[async_trait]
impl Tool for FnTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }
    async fn execute(&self, args: Value, _ctx: &ToolContext) -> ToolResult {
        (self.run)(args)
    }
}

fn tool(meta: ToolMeta, run: impl Fn(Value) -> ToolResult + Send + Sync + 'static) -> Arc<FnTool> {
    Arc::new(FnTool {
        meta,
        run: Box::new(run),
    })
}

fn object_schema() -> Value {
    json!({
        "type": "object",
        "properties": {"x": {"type": "integer"}},
        "required": ["x"]
    })
}

fn base_meta(name: &str) -> ToolMeta {
    ToolMeta::new(name, "test tool", object_schema())
}

async fn run(registry: &Registry, ctx: &ToolContext, name: &str, args: Value) -> ToolResult {
    Scheduler::new()
        .run_one(
            registry,
            &omnicode_tools::CallRequest {
                call_id: "c1".into(),
                name: name.into(),
                args,
            },
            ctx,
        )
        .await
}

#[tokio::test]
async fn three_value_results_validation_and_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = ToolContext::new(dir.path());
    let output_schema = json!({
        "type": "object",
        "properties": {"count": {"type": "integer"}},
        "required": ["count"]
    });
    let mut registry = Registry::new();
    let mut good_meta = base_meta("Structured");
    good_meta.output_schema = Some(output_schema.clone());
    registry.register(tool(good_meta, |_| {
        ToolResult::ok("done")
            .with_output(json!({"count": 7}))
            .with_metadata(json!({"ui": "ok"}))
    }));
    let mut bad_meta = base_meta("BadOut");
    bad_meta.output_schema = Some(output_schema);
    registry.register(tool(bad_meta, |_| {
        ToolResult::ok("done").with_output(json!({"count": "bad"}))
    }));
    registry.register(tool(base_meta("ErrOut"), |_| {
        ToolResult::err("boom").with_output(json!({"x": 1}))
    }));
    registry.register(tool(base_meta("BigMeta"), |_| {
        ToolResult::ok("ok").with_metadata(json!({"big": "z".repeat(5000)}))
    }));
    let mut long_meta = base_meta("Long");
    long_meta.max_output_bytes = Some(80);
    registry.register(tool(long_meta, |_| ToolResult::ok("A".repeat(400))));

    let good = run(&registry, &ctx, "Structured", json!({"x": 1})).await;
    assert!(!good.is_error, "{}", good.content);
    assert_eq!(good.content, "done");
    assert_eq!(good.output, Some(json!({"count": 7})));
    assert_eq!(good.metadata, Some(json!({"ui": "ok"})));

    let bad = run(&registry, &ctx, "BadOut", json!({"x": 1})).await;
    assert!(bad.is_error, "{}", bad.content);
    assert!(bad.output.is_none(), "invalid output must not succeed");
    assert!(
        bad.content.contains("invalid tool output"),
        "{}",
        bad.content
    );

    let err = run(&registry, &ctx, "ErrOut", json!({"x": 1})).await;
    assert!(err.is_error && err.output.is_none(), "{:?}", err);

    let big_meta = run(&registry, &ctx, "BigMeta", json!({"x": 1})).await;
    assert_eq!(big_meta.metadata.unwrap()["truncated"], true);

    let spill_dir = tempfile::tempdir().unwrap();
    let ctx = ToolContext::new(dir.path()).with_spill_dir(spill_dir.path());
    let long = run(&registry, &ctx, "Long", json!({"x": 1})).await;
    assert!(!long.is_error, "{}", long.content);
    assert!(long.content.chars().count() <= 80);
    assert!(long.truncated);
    let spill = long.spill.expect("managed spill path");
    assert_eq!(
        std::fs::read_to_string(&spill.path)
            .unwrap()
            .chars()
            .count(),
        400
    );

    // Round-trip serialization carries all three values.
    let value = serde_json::to_value(&good).unwrap();
    assert_eq!(value["content"], "done");
    assert_eq!(value["output"]["count"], 7);
    assert_eq!(value["metadata"]["ui"], "ok");
    let back: ToolResult = serde_json::from_value(value).unwrap();
    assert_eq!(back, good);
    let plain = serde_json::to_value(ToolResult::ok("x")).unwrap();
    assert!(plain.get("output").is_none() && plain.get("metadata").is_none());
}

#[tokio::test]
async fn input_codec_validates_before_execute() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = ToolContext::new(dir.path());
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let mut meta = base_meta("Counter");
    meta.parameters = json!({
        "type": "object",
        "properties": {"count": {"type": "integer"}},
        "required": ["count"]
    });
    let mut registry = Registry::new();
    registry.register(tool(meta, move |args| {
        seen.fetch_add(1, Ordering::SeqCst);
        ToolResult::ok(format!("ran {}", args["count"]))
    }));
    let bad = run(&registry, &ctx, "Counter", json!({"count": "nope"})).await;
    assert!(
        bad.is_error && bad.content.contains("invalid arguments"),
        "{}",
        bad.content
    );
    let missing = run(&registry, &ctx, "Counter", json!({})).await;
    assert!(missing.is_error && missing.content.contains("missing required field"));
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "invalid input must not execute"
    );
    let ok = run(&registry, &ctx, "Counter", json!({"count": 3})).await;
    assert_eq!(ok.content, "ran 3");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[derive(Clone)]
struct LabelTool {
    meta: ToolMeta,
    label: &'static str,
}

#[async_trait]
impl Tool for LabelTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }
    async fn execute(&self, _args: Value, _ctx: &ToolContext) -> ToolResult {
        ToolResult::ok(self.label)
    }
}

fn label_tool(name: &str, label: &'static str) -> Arc<LabelTool> {
    Arc::new(LabelTool {
        meta: base_meta(name),
        label,
    })
}

#[tokio::test]
async fn overlay_stack_snapshot_and_name_normalization() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = ToolContext::new(dir.path());
    let mut registry = Registry::new();
    registry.register(label_tool("Echo", "base"));
    let base_snapshot = registry.snapshot();
    assert!(registry.push_overlay() == 1);
    registry.register(label_tool("Echo", "overlay"));
    registry.register(label_tool("my-tool.v2", "normalized"));
    assert!(
        registry
            .register(label_tool("execute", "reserved"))
            .is_none()
    );
    assert!(registry.resolve("execute").is_none());
    assert_eq!(
        registry.resolve("my_tool_v2").unwrap().meta.name,
        "my_tool_v2"
    );
    let names: Vec<&str> = registry.names();
    assert!(names.contains(&"my_tool_v2"), "{names:?}");
    assert_eq!(
        run(&registry, &ctx, "Echo", json!({"x": 1})).await.content,
        "overlay"
    );
    assert_eq!(
        run(&registry, &ctx, "my-tool.v2", json!({"x": 1}))
            .await
            .content,
        "normalized"
    );
    // Captured snapshot executes the tool effective when it was captured.
    assert_eq!(
        run(&base_snapshot, &ctx, "Echo", json!({"x": 1}))
            .await
            .content,
        "base"
    );
    assert!(base_snapshot.resolve("my_tool_v2").is_none());
    // Closing the overlay reveals the prior registration.
    assert!(registry.pop_overlay());
    assert_eq!(
        run(&registry, &ctx, "Echo", json!({"x": 1})).await.content,
        "base"
    );
    assert!(registry.resolve("my_tool_v2").is_none());
    assert!(!registry.pop_overlay(), "base layer cannot be closed");
    let scoped = registry.with_overlay(|r| {
        r.register(label_tool("Echo", "scoped"));
        r.resolve("Echo").unwrap().meta.name.clone()
    });
    assert_eq!(scoped, "Echo");
    assert_eq!(
        run(&registry, &ctx, "Echo", json!({"x": 1})).await.content,
        "base"
    );
}
