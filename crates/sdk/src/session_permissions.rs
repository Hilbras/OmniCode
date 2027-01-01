//! Session-scoped permission mode override and durable session approvals
//! (`approval_decided` fingerprints on the wire log).

use serde_json::json;

use crate::errors::{SdkError, SdkResult};
use crate::events::SdkEvent;
use crate::session::SessionHandle;

impl SessionHandle {
    /// Change permission mode (`manual|auto|yolo`).
    pub fn set_permission(&self, mode: &str) -> SdkResult<SdkEvent> {
        if omnicode_config::PermissionMode::parse(mode).is_none() {
            return Err(SdkError::config(format!(
                "invalid permission mode '{mode}'"
            )));
        }
        if let Ok(mut slot) = self.permission_mode.lock() {
            *slot = Some(mode.to_string());
        }
        self.append_event("note", json!({ "permission_mode": mode }))
    }

    /// Set a permission mode for this handle's next turns without writing a
    /// durable note (print mode forces Never Ask / `yolo` for one run).
    pub fn set_permission_transient(&self, mode: &str) -> SdkResult<()> {
        if omnicode_config::PermissionMode::parse(mode).is_none() {
            return Err(SdkError::config(format!(
                "invalid permission mode '{mode}'"
            )));
        }
        if let Ok(mut slot) = self.permission_transient.lock() {
            *slot = Some(mode.to_string());
        }
        Ok(())
    }

    /// Transient override set by [`Self::set_permission_transient`].
    pub(crate) fn permission_override(&self) -> Option<String> {
        self.permission_transient
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
    }

    /// Apply the transient override, `set_permission` or wire-log note to a
    /// loaded config for the next turn.
    pub(crate) fn apply_permission_override(&self, config: &mut omnicode_config::Config) {
        let mode = self
            .permission_override()
            .or_else(|| self.permission_mode());
        if let Some(mode) = mode
            && let Some(parsed) = omnicode_config::PermissionMode::parse(&mode)
        {
            config.permissions.mode = parsed;
        }
    }

    /// Effective permission mode for this handle: explicit `set_permission`,
    /// else the last `note { permission_mode }` recorded on the wire log.
    pub fn permission_mode(&self) -> Option<String> {
        if let Ok(slot) = self.permission_mode.lock()
            && let Some(mode) = slot.clone()
        {
            return Some(mode);
        }
        let events = self.events().ok()?;
        let mode = events.iter().rev().find_map(|e| {
            if e.kind != "note" {
                return None;
            }
            e.payload
                .get("permission_mode")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })?;
        if let Ok(mut slot) = self.permission_mode.lock() {
            *slot = Some(mode.clone());
        }
        Some(mode)
    }

    /// Durable session approvals recorded on this session's wire log
    /// (`approval_decided` with `decision == allow_session` + `fingerprint`).
    pub fn session_approved_fingerprints(&self) -> std::collections::BTreeSet<String> {
        let mut out = std::collections::BTreeSet::new();
        let Ok(events) = self.events() else {
            return out;
        };
        for event in events {
            if event.kind != "approval_decided" {
                continue;
            }
            if event.payload.get("decision").and_then(|v| v.as_str()) != Some("allow_session") {
                continue;
            }
            if let Some(fp) = event.payload.get("fingerprint").and_then(|v| v.as_str()) {
                out.insert(fp.to_string());
            }
        }
        out
    }
}
