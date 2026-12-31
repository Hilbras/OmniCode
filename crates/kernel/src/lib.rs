//! OmniCode kernel: the durable substrate.
//!
//! - [`wire`]: append-only `wire.jsonl` per agent with a BLAKE3 hash chain and
//!   repair-to-valid-prefix on corruption.
//! - [`index`]: rebuildable SQLite projection (WAL + FTS5) for fast listing/search.
//! - [`replay`]: pure fold of events into [`SessionState`].
//! - [`cas`]: BLAKE3-addressed blob store for large outputs/attachments.
//! - [`chain`]: canonical hashing helpers.

pub mod cas;
pub mod chain;
pub mod index;
mod index_inbox;
mod index_search;
pub use index_inbox::InboxRow;
pub mod limits;
pub mod replay;
pub mod search;
mod search_like;
mod search_rows;
mod search_schema;
mod search_tail;
pub mod search_text;
pub mod wire;

pub use replay::{Replay, SessionState};
pub use search::{
    REASON_SCAN_BUDGET, REASON_TIME_BUDGET, REASON_WORKER_FAILED, SearchHit, SearchLimits,
    SearchPage, SearchQuery, parse_time_bound, preview_snippet,
};
pub use search_schema::SEARCH_SCHEMA_VERSION;
pub use search_tail::{parse_message_id, tail_hits};
pub use search_text::SearchKind;

/// Kernel error type (typed, no panics on IO or corruption paths).
#[derive(Debug, thiserror::Error)]
pub enum KernelError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("protocol: {0}")]
    Protocol(#[from] omnicode_protocol::ProtoError),
    #[error("corrupt wire at line {line}: {reason}")]
    CorruptWire { line: usize, reason: String },
    #[error("session not found: {0}")]
    SessionNotFound(String),
    #[error("session already exists: {0}")]
    SessionExists(String),
    #[error("invalid state: {0}")]
    InvalidState(String),
    #[error("invalid blob key: {0:?}")]
    InvalidBlobKey(String),
    #[error(
        "inbox conflict for item {item_id}: already admitted as {existing_kind} in session {existing_session} (requested {requested_kind} in {requested_session})"
    )]
    InboxConflict {
        item_id: String,
        existing_session: String,
        existing_kind: String,
        requested_session: String,
        requested_kind: String,
    },
}

pub type Result<T> = std::result::Result<T, KernelError>;

/// Current Unix time in milliseconds.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Format UTC milliseconds as RFC 3339 (`YYYY-MM-DDTHH:MM:SSZ`); zero deps.
pub fn utc_rfc3339(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (h, m, s) = (sod / 3600, (sod % 3600) / 60, sod % 60);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}
