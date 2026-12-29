//! Session metadata updates triggered by events: `updated_at` touch,
//! `last_prompt` + auto-title on `prompt_submitted`, explicit `/title`, and
//! session deletion.

use std::fs;

use omnicode_kernel::{KernelError, Result, now_ms, utc_rfc3339};
use omnicode_protocol::{EventRecord, SessionId, SessionMeta};

use crate::meta::{MAX_TITLE_CHARS, is_untitled, read_meta, sanitize_prompt_metadata, write_meta};
use crate::{MAIN_AGENT, SessionStore};

impl SessionStore {
    /// Apply metadata side effects for one appended event.
    pub(crate) fn after_event(&self, session_id: &str, record: &EventRecord) -> Result<()> {
        if record.kind == "prompt_submitted"
            && record.payload.get("synthetic").and_then(|v| v.as_bool()) != Some(true)
            && let Some(text) = record.payload.get("text").and_then(|v| v.as_str())
            && !text.trim().is_empty()
        {
            return self.apply_prompt_metadata(session_id, text);
        }
        self.touch_updated(session_id)
    }

    /// Touch `updated_at` (metadata + index) without rewriting the wire log.
    fn touch_updated(&self, session_id: &str) -> Result<()> {
        let sid = SessionId::parse(session_id)?;
        let path = self.meta_path(&sid);
        if !path.exists() {
            return Ok(());
        }
        let mut meta = read_meta(&path)?;
        meta.updated_at = utc_rfc3339(now_ms());
        write_meta(&path, &meta)?;
        self.index.upsert_session(&meta)?;
        Ok(())
    }

    /// Old `applyPromptMetadataUpdate`: record the sanitized `last_prompt` and,
    /// when the title is still the default or a previous replaceable title,
    /// replace it with the prompt text (max 200 chars).
    fn apply_prompt_metadata(&self, session_id: &str, text: &str) -> Result<()> {
        let sid = SessionId::parse(session_id)?;
        let path = self.meta_path(&sid);
        let mut meta = self.open_session(session_id)?;
        if let Some(prompt) = sanitize_prompt_metadata(text) {
            meta.last_prompt = Some(prompt);
        }
        let replaceable = !meta.custom_title && is_untitled(&meta.title);
        if replaceable && let Some(prompt) = meta.last_prompt.clone() {
            meta.title = prompt.chars().take(MAX_TITLE_CHARS).collect();
        }
        meta.updated_at = utc_rfc3339(now_ms());
        write_meta(&path, &meta)?;
        self.index.upsert_session(&meta)?;
        Ok(())
    }

    /// Set the title explicitly (`/title`): marks it custom so auto-title no
    /// longer replaces it.
    pub fn set_custom_title(&self, session_id: &str, title: &str) -> Result<SessionMeta> {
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
            serde_json::json!({ "title": meta.title }),
        )?;
        Ok(meta)
    }

    /// Apply a model-generated title without marking it custom. Refuses to
    /// overwrite a custom title; records `session_renamed` with
    /// `source: "auxiliary"` so regeneration is idempotent.
    pub fn apply_generated_title(
        &self,
        session_id: &str,
        title: &str,
    ) -> Result<Option<(SessionMeta, EventRecord)>> {
        let mut meta = self.open_session(session_id)?;
        if meta.custom_title {
            return Ok(None);
        }
        let cleaned: String = title.trim().chars().take(MAX_TITLE_CHARS).collect();
        if cleaned.is_empty() {
            return Ok(None);
        }
        meta.title = cleaned;
        meta.updated_at = utc_rfc3339(now_ms());
        write_meta(&self.meta_path(&SessionId::parse(session_id)?), &meta)?;
        self.index.upsert_session(&meta)?;
        let event = self.append_event(
            session_id,
            MAIN_AGENT,
            "session_renamed",
            serde_json::json!({
                "title": meta.title,
                "source": "auxiliary",
                "aux_task": "title",
            }),
        )?;
        Ok(Some((meta, event)))
    }

    /// Delete a session: remove its directory and index rows.
    pub fn delete(&self, session_id: &str) -> Result<()> {
        let sid = SessionId::parse(session_id)?;
        let dir = self.session_dir(&sid);
        if !dir.exists() {
            return Err(KernelError::SessionNotFound(session_id.to_string()));
        }
        fs::remove_dir_all(&dir)?;
        self.index.delete_session(session_id)?;
        Ok(())
    }
}
