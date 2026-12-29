//! Legacy JSON session export/import and full projection rebuild, kept out
//! of `lib.rs` for file size.

use std::fs;

use omnicode_kernel::wire::{WireLog, read_records};
use omnicode_kernel::{KernelError, Result, now_ms, utc_rfc3339};
use omnicode_protocol::{AgentId, EventRecord, SessionId, SessionMeta};

use crate::meta::{read_meta, uuid_v7_like, write_meta};
use crate::{MAIN_AGENT, SessionStore};

impl SessionStore {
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
