//! SessionHandle context helpers: compaction (real summary call when a model
//! is configured) kept out of `session.rs` for size.

use serde_json::json;

use crate::compaction_modes::{CompactPreview, CompactRequest};
use crate::errors::{SdkError, SdkResult};
use crate::events::SdkEvent;
use crate::session::SessionHandle;

impl SessionHandle {
    /// Compact the context (M1 performs compaction; M0 records the request).
    pub fn compact(&self) -> SdkResult<SdkEvent> {
        let mut config = omnicode_config::read_file(&self.options.home.join("config.toml"))
            .map_err(|e| SdkError::config(e.to_string()))?
            .unwrap_or_default();
        if let Some(mode) = self.permission_mode()
            && let Some(parsed) = omnicode_config::PermissionMode::parse(&mode)
        {
            config.permissions.mode = parsed;
        }
        if crate::runtime::runtime_configured(&config, &self.options.home) {
            return crate::compaction::compact_session(self, &config, None);
        }
        self.append_event("note", json!({ "compact_requested": true }))
    }

    /// Compact with a custom instruction (`/compact <instruction>`).
    pub fn compact_with_instruction(&self, instruction: Option<&str>) -> SdkResult<SdkEvent> {
        let mut config = omnicode_config::read_file(&self.options.home.join("config.toml"))
            .map_err(|e| SdkError::config(e.to_string()))?
            .unwrap_or_default();
        if let Some(mode) = self.permission_mode()
            && let Some(parsed) = omnicode_config::PermissionMode::parse(&mode)
        {
            config.permissions.mode = parsed;
        }
        if crate::runtime::runtime_configured(&config, &self.options.home) {
            return crate::compaction::compact_session(self, &config, instruction);
        }
        self.append_event(
            "note",
            json!({ "compact_requested": true, "instruction": instruction }),
        )
    }

    /// Run a parsed manual `/compact` request (`here [N]`, focus,
    /// `--aggressive`). Preview requests are side-effect-free and must be
    /// handled through `compact_preview`.
    pub fn compact_request(&self, request: &CompactRequest) -> SdkResult<SdkEvent> {
        let mut config = omnicode_config::read_file(&self.options.home.join("config.toml"))
            .map_err(|e| SdkError::config(e.to_string()))?
            .unwrap_or_default();
        if let Some(mode) = self.permission_mode()
            && let Some(parsed) = omnicode_config::PermissionMode::parse(&mode)
        {
            config.permissions.mode = parsed;
        }
        if crate::runtime::runtime_configured(&config, &self.options.home) {
            return crate::compaction::compact_session_request(self, &config, request);
        }
        self.append_event(
            "note",
            json!({
                "compact_requested": true,
                "instruction": request.focus,
                "partial": request.partial,
                "keep_last": request.keep_last,
                "aggressive": request.aggressive,
            }),
        )
    }

    /// Side-effect-free preview of a manual `/compact` request.
    pub fn compact_preview(&self, request: &CompactRequest) -> SdkResult<CompactPreview> {
        let config = omnicode_config::read_file(&self.options.home.join("config.toml"))
            .map_err(|e| SdkError::config(e.to_string()))?
            .unwrap_or_default();
        let events = self.events()?;
        let history = crate::runtime_history::history_from_events(&events);
        let resolved = config.compaction.resolve();
        let overhead = crate::compaction_env::request_overhead(self, &self.options.cwd, false);
        Ok(crate::compaction_modes::preview_from_history(
            &history, request, &resolved, overhead,
        ))
    }
}

impl SessionHandle {
    /// Delete this session from the store (fires `SessionEnd` reason `archive`).
    pub fn delete(&self) -> SdkResult<()> {
        if let Ok(Some(config)) = omnicode_config::read_file(&self.options.home.join("config.toml"))
        {
            crate::hooks_runtime::session_end(self, &config, &self.options.cwd, "archive");
        }
        self.with_store(|s| s.delete(&self.id()).map_err(SdkError::from))
    }

    /// Fire `SessionEnd` (reason `exit`) when the host closes the session.
    pub fn end_session(&self) -> SdkResult<()> {
        if let Ok(Some(config)) = omnicode_config::read_file(&self.options.home.join("config.toml"))
        {
            crate::hooks_runtime::session_end(self, &config, &self.options.cwd, "exit");
        }
        Ok(())
    }
}
