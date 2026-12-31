//! Memory, task, cron and history operations for the daemon (spec 0025e
//! R46–R49), each delegating to the same SDK helpers the TUI and tools use.

use std::path::Path;

use omnicode_config::Config;
use omnicode_sdk::memory_control::{
    MemoryConfirmOutcome, MemoryForgetOutcome, get_memory, list_memories,
};
use serde_json::Value;

use crate::error::{ApiError, ApiErrorCode};
use crate::service::map_sdk_error;

fn internal(message: impl Into<String>) -> ApiError {
    ApiError::new(ApiErrorCode::Internal, message)
}

/// Visible memories for one work dir / session.
pub fn memories(
    config: &Config,
    home: &Path,
    work_dir: &Path,
    session_id: Option<&str>,
    scope: Option<&str>,
    status: Option<&str>,
    limit: Option<usize>,
) -> Result<(Value, bool), ApiError> {
    let view = list_memories(config, home, work_dir, session_id, scope, status, limit)
        .map_err(map_sdk_error)?;
    let records = serde_json::to_value(&view.records).unwrap_or(Value::Array(Vec::new()));
    Ok((
        serde_json::json!({
            "enabled": view.enabled,
            "records": records,
            "truncated": view.truncated,
        }),
        view.enabled,
    ))
}

/// One visible memory.
pub fn memory(
    config: &Config,
    home: &Path,
    work_dir: &Path,
    session_id: Option<&str>,
    id: &str,
) -> Result<Value, ApiError> {
    match get_memory(config, home, work_dir, session_id, id).map_err(map_sdk_error)? {
        Some(record) => Ok(serde_json::json!({ "record": record })),
        None => Err(ApiError::new(
            ApiErrorCode::NotFound,
            omnicode_sdk::memory_control::MEMORY_NOT_FOUND_MESSAGE,
        )),
    }
}

/// User confirmation (`unverified` → `trusted`).
pub fn confirm(
    config: &Config,
    home: &Path,
    work_dir: &Path,
    session_id: Option<&str>,
    id: &str,
    now: i64,
) -> Result<Value, ApiError> {
    match omnicode_sdk::memory_control::confirm_memory(config, home, work_dir, session_id, id, now)
        .map_err(map_sdk_error)?
    {
        MemoryConfirmOutcome::Confirmed(record) => {
            Ok(serde_json::json!({ "outcome": "confirmed", "record": record }))
        }
        MemoryConfirmOutcome::Unchanged(record, reason) => {
            Ok(serde_json::json!({ "outcome": "unchanged", "reason": reason, "record": record }))
        }
        MemoryConfirmOutcome::NotFound => Err(ApiError::new(
            ApiErrorCode::NotFound,
            omnicode_sdk::memory_control::MEMORY_NOT_FOUND_MESSAGE,
        )),
        MemoryConfirmOutcome::NotActive(record) => Ok(serde_json::json!({
            "outcome": "not_active",
            "record": record,
        })),
    }
}

/// Forget (invalidate) one visible memory.
pub fn forget(
    config: &Config,
    home: &Path,
    work_dir: &Path,
    session_id: Option<&str>,
    id: &str,
    reason: Option<&str>,
    now: i64,
) -> Result<Value, ApiError> {
    match omnicode_sdk::memory_control::forget_memory(
        config, home, work_dir, session_id, id, reason, now,
    )
    .map_err(map_sdk_error)?
    {
        MemoryForgetOutcome::Forgotten(record) => {
            Ok(serde_json::json!({ "outcome": "forgotten", "record": record }))
        }
        MemoryForgetOutcome::NotFound => Err(ApiError::new(
            ApiErrorCode::NotFound,
            omnicode_sdk::memory_control::MEMORY_NOT_FOUND_MESSAGE,
        )),
        MemoryForgetOutcome::NotActive(record) => Ok(serde_json::json!({
            "outcome": "not_active",
            "record": record,
        })),
    }
}

/// Tasks of one session, from the shared manager the tools use.
pub fn tasks(
    config: &Config,
    handle: &omnicode_sdk::SessionHandle,
    active_only: bool,
    limit: usize,
) -> Result<Value, ApiError> {
    let manager = omnicode_sdk::task_runtime::session_task_manager(handle, config);
    let records = manager.records(active_only, limit);
    serde_json::to_value(&records)
        .map(|records| serde_json::json!({ "tasks": records }))
        .map_err(|error| internal(error.to_string()))
}

/// Stop one task (the tool's `TaskStop` semantics).
pub fn stop_task(
    config: &Config,
    home: &Path,
    session_id: &str,
    task_id: &str,
    reason: &str,
) -> Result<bool, ApiError> {
    Ok(omnicode_sdk::task_runtime::stop_session_task(
        home, session_id, config, task_id, reason,
    ))
}

/// Cron jobs of one session; `next_fire_at` is the closest of the jobs.
pub fn cron_jobs(config: &Config, handle: &omnicode_sdk::SessionHandle) -> Result<Value, ApiError> {
    let port = omnicode_sdk::cron_runtime::cron_port(handle, config);
    let jobs = port.list().map_err(internal)?;
    let next = jobs.iter().filter_map(|job| job.next_fire_at.clone()).min();
    Ok(serde_json::json!({ "jobs": jobs, "next_fire_at": next }))
}

/// Create a cron job (validated by the cron service's own schedule parser).
pub fn cron_add(
    config: &Config,
    handle: &omnicode_sdk::SessionHandle,
    schedule: &str,
    prompt: &str,
    recurring: bool,
) -> Result<Value, ApiError> {
    let port = omnicode_sdk::cron_runtime::cron_port(handle, config);
    let request = omnicode_sdk::tools::CronCreateRequest {
        cron: schedule.to_string(),
        prompt: prompt.to_string(),
        recurring,
    };
    // The port reports a rejected schedule as a plain message (400, not 500).
    let job = port
        .create(request)
        .map_err(|message| ApiError::new(ApiErrorCode::InvalidRequest, message))?;
    Ok(serde_json::to_value(job).unwrap_or(Value::Null))
}

/// Delete a cron job.
pub fn cron_remove(
    config: &Config,
    handle: &omnicode_sdk::SessionHandle,
    job_id: &str,
) -> Result<bool, ApiError> {
    let port = omnicode_sdk::cron_runtime::cron_port(handle, config);
    port.delete(job_id).map_err(internal)
}

/// File history of one session: recorded turns.
pub fn history(
    handle: &omnicode_sdk::SessionHandle,
    limit: Option<usize>,
) -> Result<Value, ApiError> {
    let mut turns = handle.history_turns().map_err(map_sdk_error)?;
    let total = turns.len();
    if let Some(limit) = limit
        && turns.len() > limit
    {
        turns.drain(..turns.len() - limit);
    }
    let status = handle.history_status().map_err(map_sdk_error)?;
    Ok(serde_json::json!({
        "turns": turns,
        "total": total,
        "status": status,
    }))
}

/// Diff of one recorded turn.
pub fn history_diff(
    handle: &omnicode_sdk::SessionHandle,
    turn: Option<u64>,
    max_chars: Option<usize>,
) -> Result<Value, ApiError> {
    let diff = handle
        .history_diff(turn, max_chars)
        .map_err(map_sdk_error)?;
    Ok(serde_json::json!({ "turn": turn, "diff": diff }))
}

/// Restore files from a recorded turn (honours the file-restore flag).
pub fn history_restore(
    config: &Config,
    handle: &omnicode_sdk::SessionHandle,
    turn: Option<u64>,
    paths: Option<Vec<String>>,
    force: bool,
) -> Result<Value, ApiError> {
    if !config.experimental.resolve_file_restore() {
        return Err(ApiError::new(
            ApiErrorCode::InvalidRequest,
            omnicode_sdk::history_runtime::FILE_RESTORE_DISABLED,
        ));
    }
    let report = handle
        .restore_files(turn, paths, force)
        .map_err(map_sdk_error)?;
    // RestoreReport is owned by the history crate without Serialize; expose
    // its rendered form plus the structured outcome pairs.
    let mut outcomes = serde_json::Map::new();
    for file in &report.files {
        let verb = match file.outcome {
            omnicode_sdk::history::RestoreOutcome::Restored => "restored",
            omnicode_sdk::history::RestoreOutcome::Deleted => "deleted",
        };
        outcomes.insert(file.path.clone(), Value::String(verb.into()));
    }
    Ok(serde_json::json!({
        "turn_seq": report.turn_seq,
        "files": report.files.len(),
        "outcomes": Value::Object(outcomes),
        "text": report.render(),
    }))
}
