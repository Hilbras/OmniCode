//! Auxiliary route presets, fallback-plan resolution and ordered ladders
//! (spec 0046a/0046b). Re-exported from `runtime_config`.

use std::path::Path;

use omnicode_config::{AuxiliaryTaskConfig, Config};
use omnicode_providers::fallback::{FallbackEntry, FallbackPlan};
use omnicode_providers::{AuxRouteOverride, AuxTask, ResolvedAuxRoute, resolve_aux_route};

use crate::errors::{SdkError, SdkResult};
use crate::runtime_config::{
    ResolvedAuxRuntime, ResolvedRuntime, resolve_provider_runtime, split_model_alias,
};

fn auxiliary_block(config: &Config, task: AuxTask) -> &AuxiliaryTaskConfig {
    match task {
        AuxTask::Compression => &config.auxiliary.compression,
        AuxTask::Title => &config.auxiliary.title,
        AuxTask::SearchSummary => &config.auxiliary.search_summary,
        AuxTask::Vision => &config.auxiliary.vision,
        AuxTask::Curator => &config.auxiliary.curator,
        AuxTask::MemoryConsolidation => &config.auxiliary.memory_consolidation,
    }
}

/// The `[auxiliary.<task>]` override block for one task.
pub fn auxiliary_overrides(config: &Config, task: AuxTask) -> AuxRouteOverride {
    let block = auxiliary_block(config, task);
    AuxRouteOverride {
        provider: block.provider.clone(),
        model: block.model.clone(),
        base_url: block.base_url.clone(),
        effort: block.effort.clone(),
    }
}

/// Whether an `[auxiliary.<task>]` block sets any field (route, fallback,
/// effort, or `fallback_to_main`).
pub fn auxiliary_task_configured(config: &Config, task: AuxTask) -> bool {
    !auxiliary_block(config, task).is_empty()
}

/// Configured fallback chain entries for one auxiliary task.
pub fn auxiliary_fallback_entries(config: &Config, task: AuxTask) -> Vec<FallbackEntry> {
    auxiliary_block(config, task)
        .fallback_chain
        .iter()
        .map(|entry| FallbackEntry {
            provider: entry.provider.clone(),
            model: entry.model.clone(),
            base_url: entry.base_url.clone(),
            effort: entry.effort.clone(),
        })
        .collect()
}

/// Whether the task falls back to the main model after its fallback chain
/// (default true).
pub fn auxiliary_fallback_to_main(config: &Config, task: AuxTask) -> bool {
    auxiliary_block(config, task)
        .fallback_to_main
        .unwrap_or(true)
}

/// Ordered fallback plan for one auxiliary task.
pub fn auxiliary_fallback_plan(config: &Config, task: AuxTask) -> FallbackPlan {
    FallbackPlan::new(
        auxiliary_fallback_entries(config, task),
        auxiliary_fallback_to_main(config, task),
    )
}

fn main_facts(config: &Config) -> (String, String, Option<String>) {
    let (provider, model) = split_model_alias(&config.model.model, config);
    let effort = config.model.effort.trim();
    let effort = (!effort.is_empty()).then(|| effort.to_string());
    (provider, model, effort)
}

fn resolve_route_runtime(
    config: &Config,
    home: &Path,
    route: ResolvedAuxRoute,
) -> SdkResult<ResolvedRuntime> {
    if route.provider.trim().is_empty() {
        return Err(SdkError::config(format!(
            "auxiliary task '{}' has no provider configured",
            route.task
        )));
    }
    let permission_mode = config.permissions.mode.to_string();
    resolve_provider_runtime(
        config,
        home,
        &route.provider,
        &route.model,
        route.base_url.as_deref(),
        route.effort.as_deref().unwrap_or(""),
        &permission_mode,
    )
}

/// Resolve the primary auxiliary task route: pinned `[auxiliary.<task>]`
/// fields or the main provider/model auto route.
pub fn resolve_aux_runtime(
    config: &Config,
    home: &Path,
    task: AuxTask,
) -> SdkResult<ResolvedAuxRuntime> {
    let (main_provider, main_model, main_effort) = main_facts(config);
    let overrides = auxiliary_overrides(config, task);
    let route = resolve_aux_route(
        task,
        &overrides,
        &main_provider,
        &main_model,
        main_effort.as_deref(),
    );
    let kind = route.kind;
    let runtime = resolve_route_runtime(config, home, route)?;
    Ok(ResolvedAuxRuntime {
        task,
        kind,
        runtime,
    })
}

/// Resolve an ordered auxiliary ladder: primary route, configured fallback
/// entries in order, then the optional main-model fallback. Unresolvable
/// candidates are skipped; an error is returned only when none resolve.
pub fn resolve_aux_ladder(
    config: &Config,
    home: &Path,
    task: AuxTask,
) -> SdkResult<Vec<ResolvedAuxRuntime>> {
    let (main_provider, main_model, main_effort) = main_facts(config);
    let overrides = auxiliary_overrides(config, task);
    let primary = resolve_aux_route(
        task,
        &overrides,
        &main_provider,
        &main_model,
        main_effort.as_deref(),
    );
    let plan = auxiliary_fallback_plan(config, task);
    let routes = plan.candidate_routes(
        &primary,
        &main_provider,
        &main_model,
        main_effort.as_deref(),
    );
    let mut out = Vec::new();
    let mut last_error: Option<SdkError> = None;
    for route in routes {
        let kind = route.kind;
        match resolve_route_runtime(config, home, route) {
            Ok(runtime) => out.push(ResolvedAuxRuntime {
                task,
                kind,
                runtime,
            }),
            Err(err) => last_error = Some(err),
        }
    }
    if out.is_empty() {
        return Err(last_error.unwrap_or_else(|| {
            SdkError::config(format!("auxiliary task '{task}' has no resolvable route"))
        }));
    }
    Ok(out)
}

/// Resolve one explicit fallback entry into a provider runtime.
pub fn resolve_aux_explicit_route(
    config: &Config,
    home: &Path,
    task: AuxTask,
    entry: &FallbackEntry,
) -> SdkResult<ResolvedAuxRuntime> {
    let (main_provider, main_model, main_effort) = main_facts(config);
    let overrides = AuxRouteOverride {
        provider: Some(entry.provider.clone()),
        model: Some(entry.model.clone()),
        base_url: entry.base_url.clone(),
        effort: entry.effort.clone(),
    };
    let route = resolve_aux_route(
        task,
        &overrides,
        &main_provider,
        &main_model,
        main_effort.as_deref(),
    );
    let kind = route.kind;
    let runtime = resolve_route_runtime(config, home, route)?;
    Ok(ResolvedAuxRuntime {
        task,
        kind,
        runtime,
    })
}
