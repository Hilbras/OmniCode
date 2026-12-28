//! Durable task rows for the `/tasks` page and completion cards (spec 0020b).

use std::path::Path;

use omnicode_sdk::tasks::{TaskRecord, TaskStore};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRow {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub description: String,
    pub elapsed_ms: i64,
    pub output_path: Option<String>,
    pub command: Option<String>,
    pub exit_code: Option<i32>,
    pub error: Option<String>,
    pub agent: String,
    pub detached: bool,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub owner_turn: Option<u64>,
}

/// Load a session's durable task records, computing elapsed/wall time against
/// `now_ms` for non-terminal rows.
pub fn task_rows(home: &Path, session_id: Option<&str>, now_ms: i64) -> Vec<TaskRow> {
    let Some(sid) = session_id else {
        return Vec::new();
    };
    let dir = home.join("sessions").join(sid).join("tasks");
    if !dir.exists() {
        return Vec::new();
    }
    let Ok(store) = TaskStore::new(dir) else {
        return Vec::new();
    };
    let Ok(records) = store.list() else {
        return Vec::new();
    };
    records
        .into_iter()
        .map(|record| row_from_record(record, now_ms))
        .collect()
}

pub fn row_from_record(record: TaskRecord, now_ms: i64) -> TaskRow {
    let end = record.ended_at.unwrap_or(now_ms);
    let elapsed_ms = if record.started_at > 0 {
        (end - record.started_at).max(0)
    } else {
        0
    };
    TaskRow {
        id: record.id,
        kind: record.kind.as_str().to_string(),
        status: record.status.as_str().to_string(),
        description: record.description,
        elapsed_ms,
        output_path: record.output_path,
        command: record.command,
        exit_code: record.exit_code,
        error: record.error,
        agent: record.agent,
        detached: record.detached,
        started_at: record.started_at,
        ended_at: record.ended_at,
        owner_turn: record.owner_turn,
    }
}

pub fn format_elapsed(ms: i64) -> String {
    let secs = (ms.max(0) as f64) / 1000.0;
    if secs < 60.0 {
        format!("{secs:.1}s")
    } else {
        let total = secs as u64;
        format!("{}m {:02}s", total / 60, total % 60)
    }
}

/// Read the newest `max_bytes` of a task log for detail/card display.
pub fn read_output_tail(path: &str, max_bytes: usize) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() {
        return Some(String::new());
    }
    let mut start = bytes.len().saturating_sub(max_bytes);
    while start < bytes.len() && (bytes[start] & 0xC0) == 0x80 {
        // Trim leading continuation bytes so the tail starts on a scalar.
        start += 1;
    }
    Some(String::from_utf8_lossy(&bytes[start..]).to_string())
}
