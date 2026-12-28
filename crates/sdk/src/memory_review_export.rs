//! Pending review approvals and JSON export (spec 0022c).

use std::fs;
use std::path::{Path, PathBuf};

use omnicode_config::Config;
use omnicode_memory::{MemoryError, MemoryRecord, ReviewItem, ReviewQueue, Sensitivity};
use serde_json::json;

use crate::errors::{SdkError, SdkResult};
use crate::memory_control::{
    MAX_LIST_LIMIT, MEMORY_DISABLED_MESSAGE, append_session_event, open_existing_store, open_store,
    scope_view_for,
};
use crate::memory_runtime::settings_for;

#[derive(Debug, Clone)]
pub struct MemoryExportOutcome {
    pub path: PathBuf,
    pub count: usize,
    pub truncated: bool,
}

pub fn pending_reviews(config: &Config, home: &Path) -> SdkResult<Vec<ReviewItem>> {
    let settings = settings_for(config, home);
    if !settings.enabled {
        return Err(SdkError::runtime(MEMORY_DISABLED_MESSAGE));
    }
    ReviewQueue::in_dir(&settings.dir)
        .pending()
        .map_err(|error| SdkError::runtime(error.to_string()))
}

/// Approve a pending write: create the memory and remove it from the queue.
pub fn approve_review(
    config: &Config,
    home: &Path,
    work_dir: &Path,
    session_id: Option<&str>,
    id: &str,
    now: i64,
) -> SdkResult<MemoryRecord> {
    let (mut store, settings) = open_store(config, home)?;
    let queue = ReviewQueue::in_dir(&settings.dir);
    let record = queue
        .approve(&mut store, id.trim(), now)
        .map_err(map_review_error)?;
    append_session_event(
        home,
        session_id,
        json!({
            "id": record.id,
            "action": "saved",
            "approved": true,
            "scope": record.scope.tier(),
            "scope_key": record.scope_key,
            "trust": record.trust.as_str(),
            "status": record.status.as_str(),
            "sensitivity": record.sensitivity.as_str(),
            "provenance": record.provenance.as_str(),
        }),
    );
    let _ = work_dir;
    Ok(record)
}

fn map_review_error(error: MemoryError) -> SdkError {
    match error {
        MemoryError::ReviewNotFound(id) => {
            SdkError::runtime(format!("No pending memory write with id {id}."))
        }
        other => SdkError::runtime(other.to_string()),
    }
}

/// Export visible non-secret memories to JSON (default under work_dir).
pub fn export_memories(
    config: &Config,
    home: &Path,
    work_dir: &Path,
    session_id: Option<&str>,
    requested_path: Option<&str>,
    now: i64,
) -> SdkResult<MemoryExportOutcome> {
    let settings = settings_for(config, home);
    if !settings.enabled {
        return Err(SdkError::runtime(MEMORY_DISABLED_MESSAGE));
    }
    let view = scope_view_for(work_dir, session_id);
    let mut records: Vec<MemoryRecord> = match open_existing_store(config, home)? {
        Some(store) => store
            .list_visible(&view)
            .map_err(|error| SdkError::runtime(error.to_string()))?
            .into_iter()
            .filter(|record| record.sensitivity != Sensitivity::Secret)
            .collect(),
        None => Vec::new(),
    };
    records.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    let truncated = records.len() > MAX_LIST_LIMIT;
    records.truncate(MAX_LIST_LIMIT);
    let export = json!({
        "format": "omnicode.memory.export",
        "version": 1,
        "exported_at": now,
        "truncated": truncated,
        "memories": records,
    });
    let path = resolve_export_path(work_dir, requested_path, now);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| SdkError::runtime(format!("create {}: {error}", parent.display())))?;
    }
    let text = serde_json::to_string_pretty(&export)
        .map_err(|error| SdkError::runtime(error.to_string()))?;
    fs::write(&path, format!("{text}\n"))
        .map_err(|error| SdkError::runtime(format!("write {}: {error}", path.display())))?;
    Ok(MemoryExportOutcome {
        path,
        count: records.len(),
        truncated,
    })
}

fn resolve_export_path(work_dir: &Path, requested: Option<&str>, now: i64) -> PathBuf {
    let Some(raw) = requested.map(str::trim).filter(|path| !path.is_empty()) else {
        return work_dir.join(format!(
            "omnicode-memory-export-{}.json",
            export_timestamp(now)
        ));
    };
    if let Some(rest) = raw.strip_prefix("~/") {
        let base = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| work_dir.to_path_buf());
        return base.join(rest);
    }
    let candidate = Path::new(raw);
    if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        work_dir.join(candidate)
    }
}

fn export_timestamp(now: i64) -> String {
    let stamp = omnicode_kernel::utc_rfc3339(now);
    let date = stamp.get(0..10).unwrap_or("").replace('-', "");
    let time = stamp.get(11..19).unwrap_or("").replace(':', "");
    format!("{date}-{time}")
}
