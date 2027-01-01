//! Compaction environment helpers: model window lookup, journal path, and the
//! recovery footer sections (restored files + subagents).

use std::path::Path;

use omnicode_providers::Message;

use crate::compaction_core::{estimate_tokens, estimate_tokens_for_tools};
use crate::compaction_footer::{
    SubagentSnapshotConfig, SubagentSnapshotEntry, render_subagent_snapshot,
};
use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// Request overhead in tokens (system prompt + tool specs), the old
/// `requestTokens` basis for `tokens_before`/`tokens_after`.
pub fn request_overhead(handle: &SessionHandle, cwd: &Path, plan_mode: bool) -> u64 {
    let roots = crate::plugins_runtime::skill_roots_with_dirs(
        handle.home(),
        cwd,
        &[],
        handle.trusted(),
        &omnicode_config::Config::default(),
        &handle.options.skills_dirs,
    );
    let (registry, skills_listing) = match omnicode_skills::discover(&roots) {
        Ok(found) if !found.skills.is_empty() => {
            let catalog = std::sync::Arc::new(omnicode_skills::Catalog::new(found.skills));
            let listing = catalog.model_listing(omnicode_skills::catalog::DEFAULT_PROMPT_BUDGET);
            (
                omnicode_tools::builtins::registry_with_skills(catalog),
                Some(listing).filter(|l| !l.trim().is_empty()),
            )
        }
        _ => (omnicode_tools::builtins::registry(), None),
    };
    let plan_file = plan_mode
        .then(|| crate::plan::ensure_plan_dir(handle.home(), &handle.id()).ok())
        .flatten();
    let system = crate::plan::system_prompt_with_skills(
        cwd,
        plan_mode,
        plan_file.as_deref(),
        skills_listing.as_deref(),
    );
    let tools: Vec<omnicode_providers::ToolSpec> = registry
        .list()
        .iter()
        .filter(|e| e.meta.disclosure == omnicode_tools::Disclosure::Inline)
        .map(|e| omnicode_providers::ToolSpec {
            name: e.meta.name.clone(),
            description: e.meta.description.clone(),
            parameters: e.meta.parameters.clone(),
        })
        .collect();
    estimate_tokens(&system) + estimate_tokens_for_tools(&tools)
}

/// Look up the model context window for a `provider/model` alias from the
/// compact models.dev cache the TUI maintains (`<home>/cache/models-dev-limits.json`).
pub fn model_window_for_alias(home: &Path, alias: &str) -> Option<u64> {
    let (provider, model) = alias.split_once('/')?;
    let path = home.join("cache").join("models-dev-limits.json");
    let text = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let map = value.as_object()?;
    let provider_map = map.get(provider).and_then(|v| v.as_object());
    if let Some(provider_map) = provider_map {
        if let Some(v) = provider_map
            .get(model)
            .and_then(|v| v.as_u64())
            .filter(|v| *v > 0)
        {
            return Some(v);
        }
        let base = model.split(':').next().unwrap_or(model);
        if let Some(v) = provider_map
            .get(base)
            .and_then(|v| v.as_u64())
            .filter(|v| *v > 0)
        {
            return Some(v);
        }
        if let Some((_, v)) = provider_map
            .iter()
            .find(|(k, _)| k.ends_with(&format!("/{model}")) || model.ends_with(&format!("/{k}")))
            .and_then(|(_, v)| v.as_u64().map(|v| (0, v)))
        {
            return Some(v);
        }
    }
    // Any provider: exact model key (gateways re-list upstream models).
    let base = model.split(':').next().unwrap_or(model);
    for provider_map in map.values() {
        let Some(provider_map) = provider_map.as_object() else {
            continue;
        };
        if let Some(v) = provider_map
            .get(model)
            .or_else(|| provider_map.get(base))
            .and_then(|v| v.as_u64())
            .filter(|v| *v > 0)
        {
            return Some(v);
        }
    }
    None
}

/// Path of the session's wire log (for the recovery pointer).
pub fn journal_path(handle: &SessionHandle) -> String {
    handle
        .home()
        .join("sessions")
        .join(handle.id())
        .join("agents")
        .join("main")
        .join("wire.jsonl")
        .display()
        .to_string()
}

/// Build durable subagent snapshot entries from parent wire events
/// (`agent_spawned` / `agent_completed` / `agent_failed`).
pub fn subagent_snapshot_from_events(events: &[SdkEvent]) -> Vec<SubagentSnapshotEntry> {
    let mut entries: Vec<SubagentSnapshotEntry> = Vec::new();
    for event in events {
        let Some(agent_id) = event.payload.get("agent_id").and_then(|v| v.as_str()) else {
            continue;
        };
        match event.kind.as_str() {
            "agent_spawned" => {
                let description = event
                    .payload
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let subagent_type = event
                    .payload
                    .get("subagent_type")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                if let Some(existing) = entries
                    .iter_mut()
                    .find(|entry| entry.agent_id.as_deref() == Some(agent_id))
                {
                    existing.description = description;
                    existing.subagent_type = subagent_type;
                    existing.status = "running".into();
                    existing.summary = None;
                } else {
                    entries.push(SubagentSnapshotEntry {
                        task_id: agent_id.to_string(),
                        agent_id: Some(agent_id.to_string()),
                        description,
                        subagent_type,
                        status: "running".into(),
                        summary: None,
                    });
                }
            }
            "agent_completed" => {
                let stopped = event
                    .payload
                    .get("stopped")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let summary = event
                    .payload
                    .get("result_preview")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                if let Some(existing) = entries
                    .iter_mut()
                    .find(|entry| entry.agent_id.as_deref() == Some(agent_id))
                {
                    existing.status = if stopped {
                        "stopped".into()
                    } else {
                        "completed".into()
                    };
                    existing.summary = summary;
                }
            }
            "agent_failed" => {
                let summary = event
                    .payload
                    .get("error")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                if let Some(existing) = entries
                    .iter_mut()
                    .find(|entry| entry.agent_id.as_deref() == Some(agent_id))
                {
                    existing.status = "failed".into();
                    existing.summary = summary;
                }
            }
            _ => {}
        }
    }
    entries
}

/// Build the recovery footer extra sections for a session: restored touched
/// files (bounded) + real subagent snapshot entries.
pub fn build_recovery_sections(
    cwd: &Path,
    files: &[crate::compaction_files::RecentlyTouchedFile],
    subagents: &[SubagentSnapshotEntry],
) -> Vec<String> {
    let mut sections = Vec::new();
    let restored = crate::compaction_files::restore_recently_touched_files(
        files,
        &crate::compaction_files::RestorationConfig::default(),
        |path| {
            let full = if Path::new(path).is_absolute() {
                std::path::PathBuf::from(path)
            } else {
                cwd.join(path)
            };
            std::fs::read_to_string(full).map_err(|e| e.to_string())
        },
    );
    if let Some(text) = restored.text {
        sections.push(text);
    }
    if let Some(snapshot) = render_subagent_snapshot(subagents, &SubagentSnapshotConfig::default())
    {
        sections.push(snapshot);
    }
    sections
}

/// Test/auto helper: should an auto compaction run for this history using the
/// default agent threshold math (50% default, small-window floor/cap/floor).
pub fn should_auto_compact(history: &[Message], window_tokens: u64) -> bool {
    if window_tokens == 0 || history.is_empty() {
        return false;
    }
    let config = omnicode_config::ResolvedCompactionConfig::default();
    let threshold =
        crate::compaction_thresholds::derive_agent_threshold(&config, "", "", window_tokens);
    crate::compaction::request_tokens(history) >= threshold.threshold_tokens
}
