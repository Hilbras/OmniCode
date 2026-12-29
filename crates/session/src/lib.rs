//! Session manager over the kernel: lifecycle, events, replay, fork, undo,
//! export/import.
//!
//! Layout under the home directory (default `~/.omnicode`):
//! ```text
//! sessions/<id>/session.json                cached metadata
//! sessions/<id>/agents/<agent>/wire.jsonl   append-only truth (BLAKE3 chain)
//! index/omnicode.db                         rebuildable SQLite projection
//! blobs/<hash>                              BLAKE3 content-addressed blobs
//! ```

use std::fs;
use std::path::{Path, PathBuf};

use omnicode_kernel::index::Index;
use omnicode_kernel::wire::{WireLog, read_records};
use omnicode_kernel::{
    KernelError, Replay, Result, SessionState, cas::BlobStore, now_ms, utc_rfc3339,
};
use omnicode_protocol::{AgentId, EventRecord, SessionId, SessionMeta};

pub mod claims;
mod history_export;
pub mod inbox;
mod inbox_types;
pub mod log;
mod meta;
mod meta_ops;
mod meta_sanitize;
mod named;
pub use claims::{ExecutionClaim, MAX_RECOVERY_ATTEMPTS, RecoveryClaimOutcome, new_claim_id};
pub use inbox::new_inbox_item_id;
pub use inbox::{
    DeliveryBoundary, InboxAdmission, InboxDelivery, InboxDraft, InboxItem, InboxStatus,
};
pub use log::{LIVE_ONLY_KINDS, is_live_only};
use meta::{MAX_TITLE_CHARS, read_meta, uuid_v7_like, write_meta};

/// Default primary agent id.
pub const MAIN_AGENT: &str = "main";

/// Session store rooted at a home directory.
pub struct SessionStore {
    home: PathBuf,
    index: Index,
    blobs: BlobStore,
}

impl SessionStore {
    /// Open (creating if needed) the store at `home`.
    pub fn open(home: impl Into<PathBuf>) -> Result<Self> {
        let home = home.into();
        fs::create_dir_all(home.join("sessions"))?;
        fs::create_dir_all(home.join("index"))?;
        fs::create_dir_all(home.join("blobs"))?;
        let index = Index::open(&home.join("index").join("omnicode.db"))?;
        let blobs = BlobStore::new(home.join("blobs"));
        Ok(Self { home, index, blobs })
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    pub fn index(&self) -> &Index {
        &self.index
    }

    pub fn blobs(&self) -> &BlobStore {
        &self.blobs
    }

    fn session_dir(&self, id: &SessionId) -> PathBuf {
        self.home.join("sessions").join(id.as_str())
    }

    fn wire_path(&self, id: &SessionId, agent: &AgentId) -> PathBuf {
        self.session_dir(id)
            .join("agents")
            .join(agent.as_str())
            .join("wire.jsonl")
    }

    fn meta_path(&self, id: &SessionId) -> PathBuf {
        self.session_dir(id).join("session.json")
    }

    /// Create a new empty session with a `session_created` event.
    pub fn create(&self, title: &str) -> Result<SessionMeta> {
        self.create_in(title, "")
    }

    /// Create a session bound to a workspace directory (old `createSession({ workDir })`).
    pub fn create_in(&self, title: &str, work_dir: &str) -> Result<SessionMeta> {
        let id = SessionId::parse(format!("s-{}", uuid_v7_like()))?;
        let dir = self.session_dir(&id);
        if dir.exists() {
            return Err(KernelError::SessionExists(id.0));
        }
        fs::create_dir_all(dir.join("agents").join(MAIN_AGENT))?;
        let now = utc_rfc3339(now_ms());
        let meta = SessionMeta {
            id: id.0.clone(),
            title: title.to_string(),
            created_at: now.clone(),
            updated_at: now,
            main_agent: MAIN_AGENT.to_string(),
            forked_from: None,
            fork_at_seq: None,
            work_dir: work_dir.to_string(),
            last_prompt: None,
            custom_title: false,
        };
        write_meta(&self.meta_path(&id), &meta)?;
        self.index.upsert_session(&meta)?;
        let agent = AgentId::parse(MAIN_AGENT)?;
        let log = WireLog::new(self.wire_path(&id, &agent));
        let record = EventRecord::new(
            id.as_str(),
            agent.as_str(),
            "session_created",
            now_ms(),
            serde_json::json!({ "title": meta.title, "work_dir": work_dir }),
        );
        let record = log.append(record)?;
        self.index.insert_event(&record)?;
        Ok(meta)
    }

    /// Ensure the session exists; return metadata.
    pub fn open_session(&self, id: &str) -> Result<SessionMeta> {
        let sid = SessionId::parse(id)?;
        if let Some(meta) = self.index.get_session(id)? {
            return Ok(meta);
        }
        let path = self.meta_path(&sid);
        if !path.exists() {
            return Err(KernelError::SessionNotFound(id.to_string()));
        }
        let meta = read_meta(&path)?;
        self.index.upsert_session(&meta)?;
        Ok(meta)
    }

    /// List sessions from the index.
    pub fn list(&self) -> Result<Vec<SessionMeta>> {
        self.index.list_sessions()
    }

    /// Append an event to `agent`'s wire log and project it into the index.
    pub fn append_event(
        &self,
        session_id: &str,
        agent: &str,
        kind: &str,
        payload: serde_json::Value,
    ) -> Result<EventRecord> {
        let sid = SessionId::parse(session_id)?;
        let aid = AgentId::parse(agent)?;
        self.open_session(sid.as_str())?;
        let log = WireLog::new(self.wire_path(&sid, &aid));
        let record = EventRecord::new(sid.as_str(), aid.as_str(), kind, now_ms(), payload);
        let record = log.append(record)?;
        self.index.insert_event(&record)?;
        self.after_event(sid.as_str(), &record)?;
        Ok(record)
    }

    /// Append an event to an arbitrary agent's wire log. Metadata side effects
    /// (`last_prompt`, auto-title) only run for the main agent, so child-agent
    /// prompts never rewrite session metadata.
    pub fn append_agent_event(
        &self,
        session_id: &str,
        agent: &str,
        kind: &str,
        payload: serde_json::Value,
    ) -> Result<EventRecord> {
        let sid = SessionId::parse(session_id)?;
        let aid = AgentId::parse(agent)?;
        self.open_session(sid.as_str())?;
        let log = WireLog::new(self.wire_path(&sid, &aid));
        let record = EventRecord::new(sid.as_str(), aid.as_str(), kind, now_ms(), payload);
        let record = log.append(record)?;
        self.index.insert_event(&record)?;
        if aid.as_str() == MAIN_AGENT {
            self.after_event(sid.as_str(), &record)?;
        }
        Ok(record)
    }

    /// Read the valid records of an agent's log.
    pub fn records(&self, session_id: &str, agent: &str) -> Result<Vec<EventRecord>> {
        let sid = SessionId::parse(session_id)?;
        let aid = AgentId::parse(agent)?;
        read_records(&self.wire_path(&sid, &aid))
    }

    /// Replay a session (optionally up to `seq`).
    pub fn replay(
        &self,
        session_id: &str,
        agent: &str,
        upto_seq: Option<u64>,
    ) -> Result<SessionState> {
        let records = self.records(session_id, agent)?;
        Replay::new(records).fold(upto_seq)
    }

    /// Rename a session (event + metadata + index). Marks the title custom.
    pub fn rename(&self, session_id: &str, title: &str) -> Result<SessionMeta> {
        let mut meta = self.open_session(session_id)?;
        meta.title = title.chars().take(MAX_TITLE_CHARS).collect();
        meta.custom_title = true;
        meta.updated_at = utc_rfc3339(now_ms());
        write_meta(&self.meta_path(&SessionId::parse(session_id)?), &meta)?;
        self.index.upsert_session(&meta)?;
        self.append_event(
            session_id,
            MAIN_AGENT,
            "session_renamed",
            serde_json::json!({ "title": title }),
        )?;
        Ok(meta)
    }

    /// Fork a session: deep-copy its wire logs up to `at_seq` (inclusive) into a
    /// new session. The fork shares history; its log continues from a cut.
    pub fn fork(&self, session_id: &str, at_seq: Option<u64>) -> Result<SessionMeta> {
        let parent = self.open_session(session_id)?;
        let id = SessionId::parse(format!("s-{}", uuid_v7_like()))?;
        let dir = self.session_dir(&id);
        fs::create_dir_all(dir.join("agents").join(MAIN_AGENT))?;
        let now = utc_rfc3339(now_ms());
        let meta = SessionMeta {
            id: id.0.clone(),
            title: format!("{} (fork)", parent.title),
            created_at: now.clone(),
            updated_at: now.clone(),
            main_agent: MAIN_AGENT.to_string(),
            forked_from: Some(parent.id.clone()),
            fork_at_seq: at_seq,
            work_dir: parent.work_dir.clone(),
            last_prompt: parent.last_prompt.clone(),
            custom_title: true,
        };
        let records = self.records(session_id, MAIN_AGENT)?;
        let cut: Vec<EventRecord> = records
            .into_iter()
            .filter(|r| at_seq.map(|m| r.seq <= m).unwrap_or(true))
            .filter(|r| !matches!(r.kind.as_str(), "execution_claimed" | "execution_released"))
            .collect();
        let log = WireLog::new(self.wire_path(&id, &AgentId::parse(MAIN_AGENT)?));
        for r in &cut {
            // Rewrite into the new session id; the chain is re-sealed by `append`.
            let copy = EventRecord::new(
                id.as_str(),
                MAIN_AGENT,
                r.kind.clone(),
                r.ts,
                r.payload.clone(),
            );
            let appended = log.append(copy)?;
            self.index.insert_event(&appended)?;
        }
        write_meta(&self.meta_path(&id), &meta)?;
        self.index.upsert_session(&meta)?;
        self.append_event(
            &id.0,
            MAIN_AGENT,
            "session_forked",
            serde_json::json!({ "parent": parent.id, "at_seq": at_seq }),
        )?;
        Ok(meta)
    }

    /// Undo the last `turn` (records a `session_undone` marker event).
    pub fn undo(&self, session_id: &str) -> Result<u64> {
        let state = self.replay(session_id, MAIN_AGENT, None)?;
        let record = self.append_event(
            session_id,
            MAIN_AGENT,
            "session_undone",
            serde_json::json!({ "turn": state.turn }),
        )?;
        Ok(record.seq)
    }

    /// Move a session to a new workspace directory (records `session_moved`).
    pub fn move_to(&self, session_id: &str, work_dir: &str) -> Result<SessionMeta> {
        let sid = SessionId::parse(session_id)?;
        let mut meta = self.open_session(session_id)?;
        meta.work_dir = work_dir.to_string();
        meta.updated_at = utc_rfc3339(now_ms());
        write_meta(&self.meta_path(&sid), &meta)?;
        self.index.upsert_session(&meta)?;
        self.append_event(
            session_id,
            MAIN_AGENT,
            "session_moved",
            serde_json::json!({ "work_dir": work_dir }),
        )?;
        Ok(meta)
    }

    /// Export a session as one JSON document (deterministic key order).
    pub fn export(&self, session_id: &str) -> Result<serde_json::Value> {
        let meta = self.open_session(session_id)?;
        let records = self.records(session_id, MAIN_AGENT)?;
        Ok(serde_json::json!({
            "format": "omnicode.session/1",
            "meta": meta,
            "records": records,
        }))
    }

    /// Import a session from an exported document. Returns the new meta.
    pub fn import(&self, doc: &serde_json::Value) -> Result<SessionMeta> {
        let meta_val = doc
            .get("meta")
            .cloned()
            .ok_or_else(|| KernelError::InvalidState("missing meta".into()))?;
        let parent: SessionMeta = serde_json::from_value(meta_val)?;
        let records_val = doc
            .get("records")
            .and_then(|v| v.as_array())
            .ok_or_else(|| KernelError::InvalidState("missing records".into()))?;
        let id = SessionId::parse(format!("s-{}", uuid_v7_like()))?;
        let dir = self.session_dir(&id);
        fs::create_dir_all(dir.join("agents").join(MAIN_AGENT))?;
        let now = utc_rfc3339(now_ms());
        let meta = SessionMeta {
            id: id.0.clone(),
            title: parent.title,
            created_at: parent.created_at,
            updated_at: now,
            main_agent: MAIN_AGENT.to_string(),
            forked_from: Some(parent.id),
            fork_at_seq: None,
            work_dir: parent.work_dir,
            last_prompt: parent.last_prompt,
            custom_title: parent.custom_title,
        };
        let log = WireLog::new(self.wire_path(&id, &AgentId::parse(MAIN_AGENT)?));
        for val in records_val {
            let rec: EventRecord = serde_json::from_value(val.clone())?;
            if matches!(
                rec.kind.as_str(),
                "execution_claimed" | "execution_released"
            ) {
                continue;
            }
            let copy = EventRecord::new(id.as_str(), MAIN_AGENT, rec.kind, rec.ts, rec.payload);
            let appended = log.append(copy)?;
            self.index.insert_event(&appended)?;
        }
        write_meta(&self.meta_path(&id), &meta)?;
        self.index.upsert_session(&meta)?;
        Ok(meta)
    }

    /// Rebuild the SQLite index from every wire log on disk.
    pub fn rebuild_index(&self) -> Result<u64> {
        self.index.clear_projection()?;
        let sessions_dir = self.home.join("sessions");
        let mut count = 0u64;
        let entries = fs::read_dir(&sessions_dir)?;
        for entry in entries {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let meta_file = entry.path().join("session.json");
            if !meta_file.exists() {
                continue;
            }
            let meta = read_meta(&meta_file)?;
            self.index.upsert_session(&meta)?;
            let agents_dir = entry.path().join("agents");
            if !agents_dir.is_dir() {
                continue;
            }
            for agent_entry in fs::read_dir(&agents_dir)? {
                let agent_entry = agent_entry?;
                let wire = agent_entry.path().join("wire.jsonl");
                if !wire.exists() {
                    continue;
                }
                let records = read_records(&wire)?;
                for record in &records {
                    self.index.insert_event(record)?;
                    count += 1;
                }
            }
        }
        Ok(count)
    }
}
