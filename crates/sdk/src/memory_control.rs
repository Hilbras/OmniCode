//! User-facing memory control operations (spec 0022c): `/memory` list/show/
//! confirm/forget/export/pending/approve and shared event payload helpers.

use std::path::Path;

use omnicode_config::Config;
use omnicode_memory::{
    MemoryRecord, MemoryScope, MemoryStatus, MemoryStore, ScopeView, TrustLevel,
};
use omnicode_session::{MAIN_AGENT, SessionStore};
use serde_json::{Value, json};

use crate::errors::{SdkError, SdkResult};
use crate::memory_runtime::{project_id, settings_for};

pub const MEMORY_DISABLED_MESSAGE: &str = "Memory is disabled. Enable the experimental memory flag (OMNICODE_EXPERIMENTAL_MEMORY=1) to manage memories.";
pub const MEMORY_NOT_FOUND_MESSAGE: &str = "Memory not found, or not visible to this session.";
pub const DEFAULT_LIST_LIMIT: usize = 200;
pub const MAX_LIST_LIMIT: usize = 1000;

#[derive(Debug, Clone)]
pub struct MemoryListView {
    pub enabled: bool,
    pub records: Vec<MemoryRecord>,
    pub truncated: bool,
}

#[derive(Debug, Clone)]
pub enum MemoryConfirmOutcome {
    Confirmed(MemoryRecord),
    Unchanged(MemoryRecord, String),
    NotFound,
    NotActive(MemoryRecord),
}

#[derive(Debug, Clone)]
pub enum MemoryForgetOutcome {
    Forgotten(MemoryRecord),
    NotFound,
    NotActive(MemoryRecord),
}

pub fn memory_enabled(config: &Config, home: &Path) -> bool {
    settings_for(config, home).enabled
}

/// Scope viewer for a work directory and optional session id.
pub fn scope_view_for(work_dir: &Path, session_id: Option<&str>) -> ScopeView {
    let project = project_id(work_dir);
    let mut view = ScopeView::new()
        .with_workspace(project.clone())
        .with_repository(project);
    if let Some(session_id) = session_id.filter(|id| !id.trim().is_empty()) {
        view = view.with_session(session_id);
    }
    view
}

/// Resolve a scope name (`global|workspace|repository|session|channel`) for
/// this session context.
pub fn resolve_scope(
    scope: Option<&str>,
    view: &ScopeView,
    session_id: Option<&str>,
) -> SdkResult<MemoryScope> {
    let scope = scope.unwrap_or("repository").trim();
    match scope {
        "global" => Ok(MemoryScope::Global),
        "workspace" => {
            let id = view.workspace_id.clone().ok_or_else(|| {
                SdkError::runtime("Workspace scope requires a working directory.")
            })?;
            Ok(MemoryScope::Workspace { workspace_id: id })
        }
        "repository" => {
            let id = view.repository_id.clone().ok_or_else(|| {
                SdkError::runtime("Repository scope requires a working directory.")
            })?;
            Ok(MemoryScope::Repository { repository_id: id })
        }
        "session" => {
            let id = session_id
                .map(str::to_string)
                .or_else(|| view.session_id.clone())
                .filter(|id| !id.trim().is_empty())
                .ok_or_else(|| SdkError::runtime("Session scope requires an active session."))?;
            Ok(MemoryScope::Session { session_id: id })
        }
        "channel" => Err(SdkError::runtime(
            "Channel scope requires a channel context and is not available here.",
        )),
        other => Err(SdkError::runtime(format!(
            "Invalid memory scope '{other}'. Use: global, workspace, repository, session, channel."
        ))),
    }
}

pub(crate) fn record_event_payload(action: &str, record: &MemoryRecord) -> Value {
    json!({
        "id": record.id,
        "action": action,
        "scope": record.scope.tier(),
        "scope_key": record.scope_key,
        "trust": record.trust.as_str(),
        "status": record.status.as_str(),
        "sensitivity": record.sensitivity.as_str(),
        "provenance": record.provenance.as_str(),
    })
}

pub(crate) fn append_session_event(home: &Path, session_id: Option<&str>, payload: Value) {
    let Some(session_id) = session_id.filter(|id| !id.trim().is_empty()) else {
        return;
    };
    if let Ok(store) = SessionStore::open(home) {
        let _ = store.append_event(session_id, MAIN_AGENT, "memory_updated", payload);
    }
}

pub(crate) fn open_store(
    config: &Config,
    home: &Path,
) -> SdkResult<(MemoryStore, crate::memory_runtime::MemoryRuntimeSettings)> {
    let settings = settings_for(config, home);
    if !settings.enabled {
        return Err(SdkError::runtime(MEMORY_DISABLED_MESSAGE));
    }
    let store = MemoryStore::open_with_limit(&settings.dir, settings.max_content_chars)
        .map_err(|error| SdkError::runtime(error.to_string()))?;
    Ok((store, settings))
}

pub(crate) fn open_existing_store(config: &Config, home: &Path) -> SdkResult<Option<MemoryStore>> {
    let settings = settings_for(config, home);
    if !settings.dir.join(omnicode_memory::STORE_FILE).exists() {
        return Ok(None);
    }
    let store = MemoryStore::open_with_limit(&settings.dir, settings.max_content_chars)
        .map_err(|error| SdkError::runtime(error.to_string()))?;
    Ok(Some(store))
}

/// List visible memories (`/memory list [scope] [status]`).
pub fn list_memories(
    config: &Config,
    home: &Path,
    work_dir: &Path,
    session_id: Option<&str>,
    scope: Option<&str>,
    status: Option<&str>,
    limit: Option<usize>,
) -> SdkResult<MemoryListView> {
    let settings = settings_for(config, home);
    if !settings.enabled {
        return Ok(MemoryListView {
            enabled: false,
            records: Vec::new(),
            truncated: false,
        });
    }
    let status = status.unwrap_or("active");
    if !matches!(
        status,
        "active" | "superseded" | "expired" | "invalidated" | "all"
    ) {
        return Err(SdkError::config(format!(
            "Invalid memory status '{status}'. Use: active, superseded, expired, invalidated, all."
        )));
    }
    if let Some(scope) = scope
        && !matches!(
            scope,
            "global" | "workspace" | "repository" | "session" | "channel"
        )
    {
        return Err(SdkError::config(format!(
            "Invalid memory scope '{scope}'. Use: global, workspace, repository, session, channel."
        )));
    }
    let Some(store) = open_existing_store(config, home)? else {
        return Ok(MemoryListView {
            enabled: true,
            records: Vec::new(),
            truncated: false,
        });
    };
    let view = scope_view_for(work_dir, session_id);
    let mut records = store
        .list_visible(&view)
        .map_err(|error| SdkError::runtime(error.to_string()))?;
    records.retain(|record| {
        scope.is_none_or(|tier| record.scope.tier() == tier)
            && (status == "all" || record.status.as_str() == status)
    });
    records.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    let limit = limit.unwrap_or(DEFAULT_LIST_LIMIT).clamp(1, MAX_LIST_LIMIT);
    let truncated = records.len() > limit;
    records.truncate(limit);
    Ok(MemoryListView {
        enabled: true,
        records,
        truncated,
    })
}

/// Fetch one visible memory by id.
pub fn get_memory(
    config: &Config,
    home: &Path,
    work_dir: &Path,
    session_id: Option<&str>,
    id: &str,
) -> SdkResult<Option<MemoryRecord>> {
    let settings = settings_for(config, home);
    if !settings.enabled {
        return Ok(None);
    }
    let Some(store) = open_existing_store(config, home)? else {
        return Ok(None);
    };
    let view = scope_view_for(work_dir, session_id);
    store
        .get_visible(id.trim(), &view)
        .map_err(|error| SdkError::runtime(error.to_string()))
}

/// User confirmation: raises an unverified memory to `trusted`.
pub fn confirm_memory(
    config: &Config,
    home: &Path,
    work_dir: &Path,
    session_id: Option<&str>,
    id: &str,
    now: i64,
) -> SdkResult<MemoryConfirmOutcome> {
    let (mut store, _settings) = open_store(config, home)?;
    let view = scope_view_for(work_dir, session_id);
    let Some(record) = store
        .get_visible(id.trim(), &view)
        .map_err(|error| SdkError::runtime(error.to_string()))?
    else {
        return Ok(MemoryConfirmOutcome::NotFound);
    };
    if record.status != MemoryStatus::Active {
        return Ok(MemoryConfirmOutcome::NotActive(record));
    }
    if record.trust.rank() >= TrustLevel::Trusted.rank() {
        return Ok(MemoryConfirmOutcome::Unchanged(
            record.clone(),
            format!("It is already {}.", record.trust.as_str()),
        ));
    }
    let updated = store
        .confirm_by_user(id.trim(), now)
        .map_err(|error| SdkError::runtime(error.to_string()))?;
    append_session_event(
        home,
        session_id,
        record_event_payload("confirmed", &updated),
    );
    Ok(MemoryConfirmOutcome::Confirmed(updated))
}

/// Forget (invalidate) one visible memory.
pub fn forget_memory(
    config: &Config,
    home: &Path,
    work_dir: &Path,
    session_id: Option<&str>,
    id: &str,
    reason: Option<&str>,
    now: i64,
) -> SdkResult<MemoryForgetOutcome> {
    let (mut store, _settings) = open_store(config, home)?;
    let view = scope_view_for(work_dir, session_id);
    let Some(record) = store
        .get_visible(id.trim(), &view)
        .map_err(|error| SdkError::runtime(error.to_string()))?
    else {
        return Ok(MemoryForgetOutcome::NotFound);
    };
    if record.status != MemoryStatus::Active {
        return Ok(MemoryForgetOutcome::NotActive(record));
    }
    let reason_text = match reason.map(str::trim).filter(|value| !value.is_empty()) {
        Some(reason) => format!("forgotten by the user: {reason}"),
        None => "forgotten by the user".to_string(),
    };
    let updated = store
        .forget(id.trim(), &reason_text, now)
        .map_err(|error| SdkError::runtime(error.to_string()))?;
    append_session_event(
        home,
        session_id,
        record_event_payload("forgotten", &updated),
    );
    Ok(MemoryForgetOutcome::Forgotten(updated))
}

/// Pending writes awaiting user approval.
pub use crate::memory_review_export::{
    MemoryExportOutcome, approve_review, export_memories, pending_reviews,
};
