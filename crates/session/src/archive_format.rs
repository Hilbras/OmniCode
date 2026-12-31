//! Archive manifest, entry hashing/path safety and wire-log verification
//! (spec 0023d).

use omnicode_kernel::chain;
use omnicode_protocol::{AgentId, EventRecord};
use serde::{Deserialize, Serialize};

use crate::transfer_error::{SessionTransferError, TransferResult};

/// Archive format identifier.
pub const ARCHIVE_FORMAT: &str = "omnicode.session.archive/1";
/// Regular session archive kind.
pub const ARCHIVE_KIND_SESSION: &str = "session";
/// Debug archive kind (redacted diagnostics; not importable as a session).
pub const ARCHIVE_KIND_DEBUG: &str = "debug";

/// One archive member with size and BLAKE3 digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveEntry {
    pub path: String,
    pub bytes: u64,
    pub blake3: String,
}

/// Hash manifest written as `manifest.json` (not listed in its own entries).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveManifest {
    pub format: String,
    pub kind: String,
    pub exported_at: String,
    pub omnicode_version: String,
    pub wire_protocol_version: u8,
    pub session_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub work_dir: String,
    #[serde(default)]
    pub include_blobs: bool,
    #[serde(default)]
    pub include_global_log: bool,
    #[serde(default)]
    pub encrypted: bool,
    pub entries: Vec<ArchiveEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blobs: Vec<String>,
}

/// One in-memory archive member being exported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

impl ArchiveFile {
    pub fn new(path: impl Into<String>, bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            path: path.into(),
            bytes: bytes.into(),
        }
    }
}

/// BLAKE3 hex digest of archive bytes.
pub fn blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// Whether a ZIP entry path is a safe relative POSIX path.
pub fn safe_archive_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') || path.contains('\0') {
        return false;
    }
    path.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Classification of one archive path for import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchivePath {
    Meta,
    State,
    History,
    Plan,
    Wire { agent: String },
    Blob { hash: String },
    IgnoreLog,
    Debug,
    Disallowed,
}

pub fn is_hex_hash(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Classify and validate one archive path.
pub fn classify_archive_path(path: &str) -> ArchivePath {
    if !safe_archive_path(path) {
        return ArchivePath::Disallowed;
    }
    match path {
        "meta.json" => return ArchivePath::Meta,
        "state.json" => return ArchivePath::State,
        "history/turns.jsonl" => return ArchivePath::History,
        _ => {}
    }
    if path.starts_with("plans/") {
        return ArchivePath::Plan;
    }
    if let Some(rest) = path.strip_prefix("blobs/") {
        return if is_hex_hash(rest) {
            ArchivePath::Blob {
                hash: rest.to_string(),
            }
        } else {
            ArchivePath::Disallowed
        };
    }
    if let Some(rest) = path.strip_prefix("agents/") {
        let mut parts = rest.split('/');
        let agent = parts.next().unwrap_or("");
        let second = parts.next().unwrap_or("");
        if agent.is_empty() || AgentId::parse(agent).is_err() {
            return ArchivePath::Disallowed;
        }
        if second == "wire.jsonl" && parts.next().is_none() {
            return ArchivePath::Wire {
                agent: agent.to_string(),
            };
        }
        if second == "plans" && parts.next().is_some() {
            return ArchivePath::Plan;
        }
        return ArchivePath::Disallowed;
    }
    if path.starts_with("logs/") {
        return ArchivePath::IgnoreLog;
    }
    if path.starts_with("debug/") {
        return ArchivePath::Debug;
    }
    ArchivePath::Disallowed
}

/// Events that grant permissions/approval state (or derived history state)
/// and must never be imported from an untrusted session document or archive.
pub(crate) fn is_import_authorization_event(kind: &str, payload: &serde_json::Value) -> bool {
    match kind {
        "execution_claimed" | "execution_released" | "approval_requested" | "approval_decided"
        | "swarm_mode_enter" | "swarm_mode_exit" | "compaction_applied" => true,
        "note" => payload.get("permission_mode").is_some() || payload.get("plan_mode").is_some(),
        _ => false,
    }
}

/// Rebuild a wire log from records with a fresh valid BLAKE3 chain (used after
/// import-time filtering).
pub(crate) fn reseal_wire_bytes(records: &[EventRecord]) -> TransferResult<Vec<u8>> {
    let mut out = Vec::new();
    let mut prev = String::new();
    for (index, record) in records.iter().enumerate() {
        let mut copy = record.clone();
        let seq = index as u64 + 1;
        omnicode_kernel::chain::seal(&mut copy, seq, &prev);
        prev = copy.hash.clone();
        let line = serde_json::to_vec(&copy)?;
        out.extend_from_slice(&line);
        out.push(b'\n');
    }
    Ok(out)
}

/// Parse and validate one agent's wire log bytes (chain links, ids, seqs).
pub fn validate_wire_bytes(
    bytes: &[u8],
    session_id: &str,
    agent_id: &str,
) -> TransferResult<Vec<EventRecord>> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| SessionTransferError::InvalidArchive("wire log is not UTF-8".into()))?;
    let mut records = Vec::new();
    let mut prev = String::new();
    let mut next_seq = 1u64;
    for (line_idx, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            return Err(SessionTransferError::InvalidArchive(format!(
                "wire line {} is blank",
                line_idx + 1
            )));
        }
        let record: EventRecord = serde_json::from_str(line).map_err(|error| {
            SessionTransferError::InvalidArchive(format!(
                "wire line {} is not a valid event: {error}",
                line_idx + 1
            ))
        })?;
        if record.session_id != session_id {
            return Err(SessionTransferError::InvalidArchive(format!(
                "wire line {} belongs to session '{}', expected '{session_id}'",
                line_idx + 1,
                record.session_id
            )));
        }
        if record.agent_id != agent_id {
            return Err(SessionTransferError::InvalidArchive(format!(
                "wire line {} belongs to agent '{}', expected '{agent_id}'",
                line_idx + 1,
                record.agent_id
            )));
        }
        if !chain::links(&record, next_seq, &prev) {
            return Err(SessionTransferError::InvalidArchive(format!(
                "wire chain is broken at seq {next_seq} (line {})",
                line_idx + 1
            )));
        }
        prev = record.hash.clone();
        next_seq += 1;
        records.push(record);
    }
    Ok(records)
}

/// Build a manifest from archive files (sorted by path).
#[allow(clippy::too_many_arguments)]
pub fn build_manifest(
    kind: &str,
    session_id: &str,
    title: &str,
    work_dir: &str,
    include_blobs: bool,
    include_global_log: bool,
    encrypted: bool,
    files: &[ArchiveFile],
) -> ArchiveManifest {
    let mut sorted: Vec<&ArchiveFile> = files.iter().collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    let entries: Vec<ArchiveEntry> = sorted
        .iter()
        .map(|file| ArchiveEntry {
            path: file.path.clone(),
            bytes: file.bytes.len() as u64,
            blake3: blake3_hex(&file.bytes),
        })
        .collect();
    let blobs: Vec<String> = entries
        .iter()
        .filter_map(|entry| entry.path.strip_prefix("blobs/").map(str::to_string))
        .collect();
    ArchiveManifest {
        format: ARCHIVE_FORMAT.to_string(),
        kind: kind.to_string(),
        exported_at: omnicode_kernel::utc_rfc3339(omnicode_kernel::now_ms()),
        omnicode_version: env!("CARGO_PKG_VERSION").to_string(),
        wire_protocol_version: omnicode_protocol::WIRE_VERSION,
        session_id: session_id.to_string(),
        title: title.to_string(),
        work_dir: work_dir.to_string(),
        include_blobs,
        include_global_log,
        encrypted,
        entries,
        blobs,
    }
}
