//! execute.after hooks and ToolContext port injection tests (spec 0021d).

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use omnicode_tools::contract::{Tool, ToolContext, ToolMeta, ToolResult};
use omnicode_tools::execution::{AfterToolHook, ToolCallInfo};
use omnicode_tools::memory_port::{
    MemoryPort, MemoryRecordView, MemorySearchHit, MemorySearchRequest, MemorySearchResult,
};
use omnicode_tools::ports::{CronPort, HistoryPort, LspPort, MediaPort, NotifyPort, SearchPort};
use omnicode_tools::{InlineTaskManager, Registry, Scheduler};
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

fn base_meta(name: &str) -> ToolMeta {
    ToolMeta::new(
        name,
        "test tool",
        json!({
            "type": "object",
            "properties": {"x": {"type": "integer"}},
            "required": ["x"]
        }),
    )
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
async fn execute_after_hooks_see_bounded_outcome_and_revalidate() {
    let dir = tempfile::tempdir().unwrap();
    let spill_dir = tempfile::tempdir().unwrap();
    let ctx = ToolContext::new(dir.path()).with_spill_dir(spill_dir.path());
    let output_schema = json!({
        "type": "object",
        "properties": {"ok": {"type": "boolean"}},
        "required": ["ok"]
    });
    let mut long_meta = base_meta("Long");
    long_meta.max_output_bytes = Some(80);
    long_meta.output_schema = Some(output_schema.clone());
    let mut registry = Registry::new();
    registry.register(tool(long_meta, |_| {
        ToolResult::ok("A".repeat(400)).with_output(json!({"ok": true}))
    }));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let observed = seen.clone();
    let hook: AfterToolHook = Arc::new(move |info: &ToolCallInfo, result: ToolResult| {
        observed.lock().unwrap().push(json!({
            "name": info.name,
            "call_id": info.call_id,
            "chars": result.content.chars().count(),
            "truncated": result.truncated,
            "spill": result.spill.as_ref().map(|s| s.path.clone()),
        }));
        result.with_metadata(json!({"hooked": true}))
    });
    registry.register_after_hook(hook.clone());
    let result = run(&registry, &ctx, "Long", json!({"x": 1})).await;
    assert!(!result.is_error, "{}", result.content);
    assert_eq!(result.metadata, Some(json!({"hooked": true})));
    assert!(result.content.chars().count() <= 80);
    assert_eq!(result.output, Some(json!({"ok": true})));
    let seen = {
        let guard = seen.lock().unwrap();
        guard.clone()
    };
    assert_eq!(seen[0]["name"], "Long");
    assert_eq!(seen[0]["call_id"], "c1");
    assert!(seen[0]["chars"].as_u64().unwrap() <= 80);
    assert_eq!(seen[0]["truncated"], true);
    let spill_path = seen[0]["spill"]
        .as_str()
        .expect("hook sees managed spill path");
    assert!(std::path::Path::new(spill_path).is_file());

    // Hook output is re-normalized: an invalid machine output never succeeds.
    let mut second = Registry::new();
    let mut out_meta = base_meta("Out");
    out_meta.output_schema = Some(output_schema);
    second.register(tool(out_meta, |_| {
        ToolResult::ok("ok").with_output(json!({"ok": true}))
    }));
    second.register_after_hook(Arc::new(|_info, mut result: ToolResult| {
        result.output = Some(json!({"ok": "not-a-bool"}));
        result
    }));
    let rejected = run(&second, &ctx, "Out", json!({"x": 1})).await;
    assert!(
        rejected.is_error && rejected.output.is_none(),
        "{:?}",
        rejected
    );
    assert!(
        rejected.content.contains("invalid tool output"),
        "{}",
        rejected.content
    );

    // Hooks are scoped to overlays and run base → top.
    let mut chain = Registry::new();
    chain.register(label_tool("Chain", "x"));
    chain.register_after_hook(Arc::new(|_info, result: ToolResult| {
        ToolResult::ok(format!("A:{}", result.content))
    }));
    assert_eq!(
        run(&chain, &ctx, "Chain", json!({"x": 1})).await.content,
        "A:x"
    );
    chain.push_overlay();
    chain.register_after_hook(Arc::new(|_info, result: ToolResult| {
        ToolResult::ok(format!("B:{}", result.content))
    }));
    assert_eq!(
        run(&chain, &ctx, "Chain", json!({"x": 1})).await.content,
        "B:A:x"
    );
    assert!(chain.pop_overlay());
    assert_eq!(
        run(&chain, &ctx, "Chain", json!({"x": 1})).await.content,
        "A:x"
    );
}

struct StubPort;
impl MemoryPort for StubPort {}
impl CronPort for StubPort {}
impl HistoryPort for StubPort {}
impl SearchPort for StubPort {}
impl LspPort for StubPort {}
impl MediaPort for StubPort {}
impl NotifyPort for StubPort {}

struct FakeMemory;
impl MemoryPort for FakeMemory {
    fn search(&self, request: MemorySearchRequest) -> Result<MemorySearchResult, String> {
        Ok(MemorySearchResult {
            hits: vec![MemorySearchHit {
                record: MemoryRecordView {
                    id: format!("{}:{}", request.query, request.limit.unwrap_or(0)),
                    content: "hit".into(),
                    scope: "global".into(),
                    scope_key: "global".into(),
                    trust: "trusted".into(),
                    sensitivity: "normal".into(),
                    status: "active".into(),
                    provenance: "user".into(),
                    stale: false,
                    legal_hold: false,
                    tags: vec![],
                    evidence: vec![],
                    created_at: 0,
                    updated_at: 0,
                    last_used_at: None,
                    expires_at: None,
                    retention: "persistent".into(),
                    superseded_by: None,
                },
                score: 1.0,
                matched_groups: 1,
                total_groups: 1,
            }],
            complete: true,
            reason: None,
        })
    }
}

#[tokio::test]
async fn tool_context_ports_are_object_safe_and_injectable() {
    let dir = tempfile::tempdir().unwrap();
    let stub: Arc<StubPort> = Arc::new(StubPort);
    assert!(
        MemoryPort::search(
            stub.as_ref(),
            MemorySearchRequest {
                query: "q".into(),
                scope: None,
                include_untrusted: true,
                limit: Some(1),
            },
        )
        .is_err(),
        "unavailable defaults fail closed"
    );
    let ctx = ToolContext::new(dir.path())
        .with_memory_port(Arc::new(FakeMemory))
        .with_cron_port(stub.clone())
        .with_history_port(stub.clone())
        .with_search_port(stub.clone())
        .with_lsp_port(stub.clone())
        .with_media_port(stub.clone())
        .with_notify_port(stub)
        .with_task_port(Arc::new(InlineTaskManager::new()));
    assert!(ctx.memory_port.is_some());
    assert!(ctx.cron_port.is_some());
    assert!(ctx.history_port.is_some());
    assert!(ctx.search_port.is_some());
    assert!(ctx.lsp_port.is_some());
    assert!(ctx.media_port.is_some());
    assert!(ctx.notify_port.is_some());
    assert!(ctx.task_port.is_some());

    struct Probe;
    #[async_trait]
    impl Tool for Probe {
        fn meta(&self) -> &ToolMeta {
            use std::sync::OnceLock;
            static META: OnceLock<ToolMeta> = OnceLock::new();
            META.get_or_init(|| base_meta("Probe"))
        }
        async fn execute(&self, _args: Value, ctx: &ToolContext) -> ToolResult {
            let hits = match &ctx.memory_port {
                Some(port) => port
                    .search(MemorySearchRequest {
                        query: "needle".into(),
                        scope: None,
                        include_untrusted: true,
                        limit: Some(2),
                    })
                    .map(|result| {
                        result
                            .hits
                            .into_iter()
                            .map(|hit| hit.record.id)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default(),
                None => vec!["none".into()],
            };
            ToolResult::ok(hits.join(","))
        }
    }
    let mut registry = Registry::new();
    registry.register(Arc::new(Probe));
    let result = run(&registry, &ctx, "Probe", json!({"x": 1})).await;
    assert_eq!(result.content, "needle:2");
    let bare = run(
        &registry,
        &ToolContext::new(dir.path()),
        "Probe",
        json!({"x": 1}),
    )
    .await;
    assert_eq!(bare.content, "none");
}
