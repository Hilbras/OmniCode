//! Deterministic named sessions (`ses_<aut>_<run>` automation run sessions).

use std::fs;

use omnicode_kernel::wire::WireLog;
use omnicode_kernel::{Result, now_ms, utc_rfc3339};
use omnicode_protocol::{AgentId, EventRecord, SessionId, SessionMeta};

use crate::meta::write_meta;
use crate::{MAIN_AGENT, SessionStore};

impl SessionStore {
    /// Ensure a session with an explicit id exists (deterministic automation run
    /// sessions `ses_<aut>_<run>`); retries adopt the existing session.
    pub fn ensure_with_id_in(&self, id: &str, title: &str, work_dir: &str) -> Result<SessionMeta> {
        let id = SessionId::parse(id)?;
        if let Some(meta) = self.index.get_session(id.as_str())? {
            return Ok(meta);
        }
        let path = self.meta_path(&id);
        if path.exists() {
            return self.open_session(id.as_str());
        }
        let dir = self.session_dir(&id);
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
        write_meta(&path, &meta)?;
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
}
