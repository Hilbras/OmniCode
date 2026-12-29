//! Session data transfer export/import with sanitize (spec 0023d): carries
//! session metadata, main-agent messages, tool usage metadata and skill
//! activation metadata; applies into an existing session with duplicate-message
//! and session-id conflict errors.

use std::collections::BTreeMap;
use std::fs;

use omnicode_kernel::wire::WireLog;
use omnicode_kernel::{now_ms, utc_rfc3339};
use omnicode_protocol::{AgentId, EventRecord, SessionId, SessionMeta};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::meta::write_meta;
use crate::transfer_error::{
    ImportConflictError, MessageConflictError, SessionTransferError, TransferResult,
};
use crate::{MAIN_AGENT, SessionStore};

/// Transfer document format identifier.
pub const TRANSFER_FORMAT: &str = "omnicode.session.transfer/1";

/// Portable session transfer document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionTransfer {
    pub format: String,
    pub exported_at: String,
    #[serde(default)]
    pub sanitized: bool,
    pub session: TransferSession,
    #[serde(default)]
    pub messages: Vec<TransferMessage>,
    #[serde(default)]
    pub tools: Vec<TransferToolMeta>,
    #[serde(default)]
    pub skills: Vec<TransferSkillMeta>,
    #[serde(default)]
    pub project: TransferProject,
}

/// Session metadata carried by a transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferSession {
    pub id: String,
    pub title: String,
    pub work_dir: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub custom_title: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked_from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork_at_seq: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_prompt: Option<String>,
}

/// One durable event carried by a transfer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransferMessage {
    pub seq: u64,
    pub kind: String,
    pub ts: i64,
    pub payload: Value,
}

/// Aggregated tool usage metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferToolMeta {
    pub name: String,
    pub calls: u64,
    pub errors: u64,
}

/// Aggregated skill activation metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferSkillMeta {
    pub name: String,
    pub activations: u64,
}

/// Project binding carried by a transfer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferProject {
    #[serde(default)]
    pub work_dir: String,
}

/// Result of applying a transfer into an existing session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyTransferReport {
    pub session_id: String,
    pub appended: u64,
    pub skipped: u64,
    pub project_updated: bool,
}

use crate::transfer_util::{collect_tool_and_skill_metadata, sanitize_value};
pub(crate) use crate::transfer_util::{redact_text, sensitive_key};

impl SessionStore {
    /// Export a session as a portable transfer document; `sanitize` redacts
    /// token-shaped secrets and sensitive payload keys.
    pub fn export_transfer(
        &self,
        session_id: &str,
        sanitize: bool,
    ) -> TransferResult<SessionTransfer> {
        let meta = self
            .open_session(session_id)
            .map_err(|_| SessionTransferError::SessionNotFound(session_id.to_string()))?;
        let records = self.records(session_id, MAIN_AGENT)?;
        let (tools, skills) = collect_tool_and_skill_metadata(&records);
        let messages = records
            .into_iter()
            .map(|record| {
                let mut payload = record.payload;
                if sanitize {
                    sanitize_value(&mut payload);
                }
                TransferMessage {
                    seq: record.seq,
                    kind: record.kind,
                    ts: record.ts,
                    payload,
                }
            })
            .collect();
        Ok(SessionTransfer {
            format: TRANSFER_FORMAT.to_string(),
            exported_at: utc_rfc3339(now_ms()),
            sanitized: sanitize,
            session: TransferSession {
                id: meta.id.clone(),
                title: meta.title.clone(),
                work_dir: meta.work_dir.clone(),
                created_at: meta.created_at.clone(),
                updated_at: meta.updated_at.clone(),
                custom_title: meta.custom_title,
                forked_from: meta.forked_from.clone(),
                fork_at_seq: meta.fork_at_seq,
                last_prompt: meta.last_prompt.clone(),
            },
            messages,
            tools,
            skills,
            project: TransferProject {
                work_dir: meta.work_dir.clone(),
            },
        })
    }

    /// Import a transfer as a new session (same id or an explicit target id).
    /// An existing target is a typed `ImportConflictError` unless `force`.
    pub fn import_transfer(
        &self,
        transfer: &SessionTransfer,
        target_id: Option<&str>,
        force: bool,
    ) -> TransferResult<SessionMeta> {
        validate_transfer(transfer)?;
        let target = target_id.unwrap_or(&transfer.session.id);
        let sid = SessionId::parse(target)?;
        let dir = self.session_dir(&sid);
        if self.index.get_session(target)?.is_some() || dir.exists() {
            if !force {
                return Err(ImportConflictError::session_id(target).into());
            }
            if dir.exists() {
                fs::remove_dir_all(&dir)?;
            }
            self.index.delete_session(target)?;
        }
        fs::create_dir_all(dir.join("agents").join(MAIN_AGENT))?;
        let meta = SessionMeta {
            id: sid.0.clone(),
            title: transfer.session.title.clone(),
            created_at: transfer.session.created_at.clone(),
            updated_at: utc_rfc3339(now_ms()),
            main_agent: MAIN_AGENT.to_string(),
            forked_from: if target != transfer.session.id {
                Some(transfer.session.id.clone())
            } else {
                transfer.session.forked_from.clone()
            },
            fork_at_seq: transfer.session.fork_at_seq,
            work_dir: transfer.project.work_dir.clone(),
            last_prompt: transfer.session.last_prompt.clone(),
            custom_title: transfer.session.custom_title,
        };
        write_meta(&self.meta_path(&sid), &meta)?;
        let agent = AgentId::parse(MAIN_AGENT)?;
        let log = WireLog::new(self.wire_path(&sid, &agent));
        for message in &transfer.messages {
            let record = EventRecord::new(
                sid.as_str(),
                agent.as_str(),
                message.kind.clone(),
                message.ts,
                message.payload.clone(),
            );
            let appended = log.append(record)?;
            self.index.insert_event(&appended)?;
        }
        self.index.upsert_session(&meta)?;
        Ok(meta)
    }

    /// Apply/merge a transfer into an existing session. Existing events at the
    /// same sequence with identical content are skipped; differing content is
    /// a typed `MessageConflictError`. New events append in transfer order;
    /// an empty target work_dir is filled from the transfer project.
    pub fn apply_transfer(
        &self,
        target_id: &str,
        transfer: &SessionTransfer,
    ) -> TransferResult<ApplyTransferReport> {
        validate_transfer(transfer)?;
        let mut meta = self.open_session(target_id)?;
        let existing = self.records(target_id, MAIN_AGENT)?;
        let by_seq: BTreeMap<u64, &EventRecord> =
            existing.iter().map(|record| (record.seq, record)).collect();
        let mut appended = 0u64;
        let mut skipped = 0u64;
        for message in &transfer.messages {
            if let Some(record) = by_seq.get(&message.seq) {
                if record.kind == message.kind && record.payload == message.payload {
                    skipped += 1;
                    continue;
                }
                return Err(MessageConflictError {
                    message_id: format!("{target_id}:{}", message.seq),
                    message: format!(
                        "existing event at seq {} is '{}' but the transfer carries '{}'",
                        message.seq, record.kind, message.kind
                    ),
                }
                .into());
            }
            self.append_event(
                target_id,
                MAIN_AGENT,
                &message.kind,
                message.payload.clone(),
            )?;
            appended += 1;
        }
        let mut project_updated = false;
        if meta.work_dir.is_empty() && !transfer.project.work_dir.is_empty() {
            meta.work_dir = transfer.project.work_dir.clone();
            meta.updated_at = utc_rfc3339(now_ms());
            write_meta(&self.meta_path(&SessionId::parse(target_id)?), &meta)?;
            self.index.upsert_session(&meta)?;
            project_updated = true;
        }
        Ok(ApplyTransferReport {
            session_id: target_id.to_string(),
            appended,
            skipped,
            project_updated,
        })
    }
}

fn validate_transfer(transfer: &SessionTransfer) -> TransferResult<()> {
    if transfer.format != TRANSFER_FORMAT {
        return Err(SessionTransferError::Unsupported(format!(
            "unsupported transfer format '{}' (expected {TRANSFER_FORMAT})",
            transfer.format
        )));
    }
    let _ = SessionId::parse(&transfer.session.id)?;
    Ok(())
}

/// Load a transfer document from JSON text.
pub fn parse_transfer(text: &str) -> TransferResult<SessionTransfer> {
    let transfer: SessionTransfer = serde_json::from_str(text)?;
    validate_transfer(&transfer)?;
    Ok(transfer)
}

/// Load a transfer document from a JSON file.
pub fn read_transfer(path: &std::path::Path) -> TransferResult<SessionTransfer> {
    let text = fs::read_to_string(path)?;
    parse_transfer(&text)
}
