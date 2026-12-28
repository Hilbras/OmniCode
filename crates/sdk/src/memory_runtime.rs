//! SDK memory runtime wiring (spec 0022b): settings/enable gate, frozen
//! curated snapshot per session, prompt injection, preference capture,
//! retrieval with usage/retention tracking and compaction task-state capture.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use omnicode_config::Config;
use omnicode_memory::{
    FrozenSnapshot, MemoryScope, MemoryStore, RetrievalQuery, RetrievalResult, ScopeView,
    capture_compaction_task_state, capture_user_preferences, extract_preferences,
    load_session_continuity, note_access, render_continuity_block,
};
use omnicode_prompt::SystemPrompt;

use crate::events::SdkEvent;
use crate::session::SessionHandle;

pub use omnicode_config::{EXPERIMENTAL_MEMORY_ENV as MEMORY_EXPERIMENTAL_ENV, MEMORY_DIR_ENV};

/// Resolved memory runtime settings for this process/home.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryRuntimeSettings {
    pub enabled: bool,
    pub dir: PathBuf,
    pub max_content_chars: usize,
}

/// Resolve runtime memory settings from layered config + env overrides.
pub fn settings_for(config: &Config, home: &Path) -> MemoryRuntimeSettings {
    let resolved = config.memory.resolve(config.experimental.resolve_memory());
    let dir = MemoryStore::resolve_dir(home, resolved.dir.as_deref());
    MemoryRuntimeSettings {
        enabled: resolved.enabled,
        dir,
        max_content_chars: resolved.max_content_chars,
    }
}

/// Resolve runtime memory settings with an empty config (compatibility helper).
pub fn settings(home: &Path) -> MemoryRuntimeSettings {
    settings_for(&Config::default(), home)
}

/// Stable repository/workspace id for a working directory.
pub fn project_id(cwd: &Path) -> String {
    std::fs::canonicalize(cwd)
        .unwrap_or_else(|_| cwd.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// Scope viewer for this session and working directory.
pub fn scope_view(handle: &SessionHandle, cwd: &Path) -> ScopeView {
    crate::memory_control::scope_view_for(cwd, Some(&handle.id()))
}

/// Emit a durable `memory_updated` event on the session (best effort).
pub(crate) fn emit_memory_updated(handle: &SessionHandle, payload: serde_json::Value) {
    let _ = handle.append_event("memory_updated", payload);
}

/// Scope for repository-scoped writes from this session.
pub fn repository_scope(handle: &SessionHandle, cwd: &Path) -> MemoryScope {
    let _ = handle;
    MemoryScope::Repository {
        repository_id: project_id(cwd),
    }
}

fn frozen_cache() -> &'static Mutex<HashMap<String, FrozenSnapshot>> {
    static CACHE: OnceLock<Mutex<HashMap<String, FrozenSnapshot>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_key(handle: &SessionHandle, settings: &MemoryRuntimeSettings) -> String {
    format!("{}::{}", settings.dir.display(), handle.id())
}

/// Frozen curated snapshot for this session (captured on first use; writes
/// during the session are only visible to the next session).
fn frozen_snapshot(
    handle: &SessionHandle,
    settings: &MemoryRuntimeSettings,
) -> Option<FrozenSnapshot> {
    if !settings.enabled {
        return None;
    }
    let key = cache_key(handle, settings);
    if let Ok(cache) = frozen_cache().lock()
        && let Some(snapshot) = cache.get(&key)
    {
        return Some(snapshot.clone());
    }
    let snapshot = FrozenSnapshot::capture(&settings.dir).unwrap_or_default();
    if let Ok(mut cache) = frozen_cache().lock() {
        cache.insert(key, snapshot.clone());
    }
    Some(snapshot)
}

fn first_prompt_turn(handle: &SessionHandle) -> bool {
    handle
        .events()
        .map(|events| {
            events
                .iter()
                .filter(|event| event.kind == "prompt_submitted")
                .count()
                <= 1
        })
        .unwrap_or(false)
}

/// Build the prompt `memory_guidance` value for one turn: enabled guidance,
/// frozen curated snapshot, first-turn continuity report and retrieved block.
/// Returns `None` when memory is disabled.
pub fn prompt_memory(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    user_text: &str,
    now: i64,
) -> Option<String> {
    let settings = settings_for(config, handle.home());
    if !settings.enabled {
        return None;
    }
    let frozen = frozen_snapshot(handle, &settings);
    let preferences = extract_preferences(user_text);
    let store_exists = settings.dir.join(omnicode_memory::STORE_FILE).exists();
    let mut retrieved: Option<RetrievalResult> = None;
    let mut continuity: Option<String> = None;
    if (store_exists || !preferences.is_empty())
        && let Ok(mut store) =
            MemoryStore::open_with_limit(&settings.dir, settings.max_content_chars)
    {
        let _ = store.expire_due(now);
        if !preferences.is_empty()
            && let Ok(records) =
                capture_user_preferences(&mut store, user_text, MemoryScope::Global, now)
        {
            for record in &records {
                emit_memory_updated(
                    handle,
                    crate::memory_control::record_event_payload("saved", record),
                );
            }
        }
        if first_prompt_turn(handle)
            && let Ok(Some(record)) = load_session_continuity(&store, &handle.id())
        {
            continuity = Some(render_continuity_block(&record));
        }
        let view = scope_view(handle, cwd);
        let query = RetrievalQuery::auto_inject(user_text.to_string(), view, now);
        if let Ok(result) = omnicode_memory::retrieve(&store, &query) {
            let _ = note_access(&mut store, &result, now);
            retrieved = Some(result);
        }
    }
    omnicode_memory::inject::render_prompt_memory_with_continuity(
        true,
        frozen.as_ref(),
        retrieved.as_ref(),
        continuity.as_deref(),
    )
}

/// Build the turn system prompt with memory injection applied, then delegate
/// to the standard prompt runtime (identity/AGENTS/skills/plan tail).
#[allow(clippy::too_many_arguments)]
pub fn system_prompt_for(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    model: &str,
    plan_mode: bool,
    plan_file: Option<&Path>,
    skills_listing: Option<&str>,
    baseline: Option<&std::collections::BTreeMap<String, String>>,
    user_text: &str,
) -> SystemPrompt {
    let now = omnicode_kernel::now_ms().max(0);
    let memory_guidance = prompt_memory(handle, config, cwd, user_text, now);
    crate::prompt_runtime::system_prompt_for_with_memory(
        handle,
        config,
        cwd,
        model,
        plan_mode,
        plan_file,
        skills_listing,
        baseline,
        memory_guidance,
    )
}

/// Capture compaction task state into the session-scoped memory store
/// (best-effort; never breaks compaction).
pub fn capture_compaction(handle: &SessionHandle, config: &Config, applied: &SdkEvent) {
    let settings = settings_for(config, handle.home());
    if !settings.enabled {
        return;
    }
    let Some(summary) = applied
        .payload
        .get("summary")
        .and_then(|value| value.as_str())
    else {
        return;
    };
    let Ok(mut store) = MemoryStore::open_with_limit(&settings.dir, settings.max_content_chars)
    else {
        return;
    };
    let now = omnicode_kernel::now_ms().max(0);
    if let Ok(Some(record)) =
        capture_compaction_task_state(&mut store, &handle.id(), summary, &handle.options.cwd, now)
    {
        emit_memory_updated(
            handle,
            crate::memory_control::record_event_payload("saved", &record),
        );
    }
}

/// Build a model-facing memory port for a session when memory is enabled.
pub fn memory_port(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
) -> Option<Arc<dyn omnicode_tools::MemoryPort>> {
    crate::memory_port::memory_port_if_enabled(handle, config, cwd)
}

/// Attach the memory port to an agent config when the feature is enabled.
pub(crate) fn apply_ports(
    agent_config: &mut omnicode_agent::AgentConfig,
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
) {
    agent_config.memory_port = crate::memory_port::memory_port_if_enabled(handle, config, cwd);
}

/// Explicit helper for W1-11/config wiring: repository scope id helper so
/// callers don't duplicate the stable project id logic.
pub fn repository_id(cwd: &Path) -> String {
    project_id(cwd)
}
