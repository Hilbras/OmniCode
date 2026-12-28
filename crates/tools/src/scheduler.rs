//! Batch scheduler: dedupe identical calls, conflict-aware concurrency, aborts.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::Value;

use crate::contract::{CallRequest, ToolContext, ToolResult, accesses_conflict};
use crate::registry::Registry;

/// Per-call outcome of a batch run.
#[derive(Debug, Clone)]
pub struct BatchOutcome {
    pub call_id: String,
    pub name: String,
    pub result: ToolResult,
}

/// Runs calls against a registry.
#[derive(Default)]
pub struct Scheduler {
    pub max_concurrency: usize,
}

impl Scheduler {
    pub fn new() -> Self {
        Self {
            max_concurrency: 10,
        }
    }

    /// Run a batch: identical read-only `(name, args)` calls run once and all
    /// get the same result (marked `cached: true`); mutating calls are never
    /// deduped. Non-conflicting calls run concurrently (bounded).
    pub async fn run_batch(
        &self,
        registry: Arc<Registry>,
        calls: Vec<CallRequest>,
        ctx: &ToolContext,
    ) -> Vec<BatchOutcome> {
        let max = self.max_concurrency.max(1);
        let sem = Arc::new(tokio::sync::Semaphore::new(max));
        let mut seen: Vec<(String, Value, usize)> = Vec::new();
        let mut tasks = Vec::new();
        let mut dedupe: Vec<Option<usize>> = vec![None; calls.len()];

        // Pre-compute accesses per call so conflicting calls serialize on a mutex.
        let locks: Vec<Arc<tokio::sync::Mutex<()>>> = calls
            .iter()
            .map(|_| Arc::new(tokio::sync::Mutex::new(())))
            .collect();
        let mut accesses = Vec::with_capacity(calls.len());
        for c in &calls {
            let a = registry
                .resolve(&c.name)
                .map(|e| e.tool.accesses(&c.args))
                .unwrap_or_default();
            accesses.push(a);
        }

        for (idx, call) in calls.iter().enumerate() {
            let read_only = registry
                .resolve(&call.name)
                .is_some_and(|entry| entry.meta.read_only);
            if read_only
                && let Some(pos) = seen
                    .iter()
                    .position(|(n, a, _)| n == &call.name && a == &call.args)
            {
                dedupe[idx] = Some(pos);
                continue;
            }
            if read_only {
                seen.push((call.name.clone(), call.args.clone(), idx));
            }
            let registry = registry.clone();
            let call = call.clone();
            let ctx = ctx.clone();
            let sem = sem.clone();
            // Lock every conflicting call (including self) in a consistent
            // index order so conflicting calls serialize without deadlocking.
            let my_locks: Vec<Arc<tokio::sync::Mutex<()>>> = (0..calls.len())
                .filter(|&j| j == idx || accesses_conflict(&accesses[idx], &accesses[j]))
                .map(|j| locks[j].clone())
                .collect();
            tasks.push(tokio::spawn(async move {
                let _permit = sem.acquire().await.ok();
                let mut guards = Vec::new();
                for l in &my_locks {
                    guards.push(l.lock().await);
                }
                let result = run_one(&registry, &call, &ctx).await;
                BatchOutcome {
                    call_id: call.call_id,
                    name: call.name,
                    result,
                }
            }));
        }

        let mut outcomes: Vec<Option<BatchOutcome>> = vec![None; calls.len()];
        let mut done = Vec::new();
        for t in tasks {
            if let Ok(o) = t.await {
                done.push(o);
            }
        }
        // Map spawned outcomes back to their call positions by call_id.
        for o in done {
            if let Some(pos) = calls.iter().position(|c| c.call_id == o.call_id) {
                outcomes[pos] = Some(o.clone());
            }
        }
        // Duplicates copy their first occurrence's result.
        let first_results: Vec<Option<BatchOutcome>> = outcomes.clone();
        for (idx, call) in calls.iter().enumerate() {
            if let Some(orig) = dedupe[idx]
                && let Some(src) = &first_results[orig]
            {
                outcomes[idx] = Some(BatchOutcome {
                    call_id: call.call_id.clone(),
                    name: src.name.clone(),
                    result: {
                        let mut cached = src.result.clone();
                        cached.cached = true;
                        cached
                    },
                });
            }
        }
        outcomes
            .into_iter()
            .map(|o| {
                o.unwrap_or_else(|| BatchOutcome {
                    call_id: String::new(),
                    name: String::new(),
                    result: ToolResult::err("call did not complete"),
                })
            })
            .collect()
    }

    /// Run a single call (validate first, errors become results).
    pub async fn run_one(
        &self,
        registry: &Registry,
        call: &CallRequest,
        ctx: &ToolContext,
    ) -> ToolResult {
        run_one(registry, call, ctx).await
    }
}

async fn run_one(registry: &Registry, call: &CallRequest, ctx: &ToolContext) -> ToolResult {
    let Some(entry) = registry.resolve(&call.name) else {
        return ToolResult::err(format!("unknown tool '{}'", call.name));
    };
    let issues = entry.tool.validate(&call.args);
    if !issues.is_empty() {
        return ToolResult::err(format!(
            "invalid arguments for '{}': {}",
            entry.meta.name,
            issues.join("; ")
        ));
    }
    let mut call_ctx = ctx.clone();
    call_ctx.tool_call_id = call.call_id.clone();
    let mut result = entry.tool.execute(call.args.clone(), &call_ctx).await;
    let spill_dir = ctx.spill_dir.as_deref();
    result = crate::execution::normalize_result(&entry.meta, result, spill_dir);
    let info = crate::execution::ToolCallInfo {
        call_id: call.call_id.clone(),
        name: entry.meta.name.clone(),
        args: call.args.clone(),
    };
    for hook in registry.after_hooks() {
        result = hook(&info, result);
        result = crate::execution::normalize_result(&entry.meta, result, spill_dir);
    }
    result
}

/// Convenience for the shell/CLI: collect distinct tool names for display.
pub fn distinct_names(calls: &[CallRequest]) -> Vec<String> {
    let mut set = HashSet::new();
    let mut out = Vec::new();
    for c in calls {
        if set.insert(c.name.clone()) {
            out.push(c.name.clone());
        }
    }
    out
}
