//! Durable main-agent profile binding (`--agent` / `--agent-file`, spec 0019d).

use std::path::{Path, PathBuf};

use serde_json::json;

use crate::errors::SdkResult;
use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// Main-agent profile bound to a session at creation time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundAgentProfile {
    pub name: String,
    /// Explicit `--agent-file` path kept so resume can rediscover the profile.
    pub file: Option<PathBuf>,
}

impl SessionHandle {
    /// Bind a main-agent profile to this session (durable event, restored on resume).
    pub fn bind_agent_profile(&self, name: &str, file: Option<&Path>) -> SdkResult<SdkEvent> {
        let mut payload = json!({ "name": name });
        if let Some(file) = file {
            payload["file"] = json!(file.display().to_string());
        }
        self.append_event("agent_profile_bound", payload)
    }

    /// Latest bound main-agent profile, if any (sessions without `--agent` use the default prompt).
    pub fn main_agent_profile(&self) -> Option<BoundAgentProfile> {
        let events = self.events().ok()?;
        events
            .iter()
            .rev()
            .find(|event| event.kind == "agent_profile_bound")
            .and_then(|event| {
                let name = event.payload.get("name")?.as_str()?.trim().to_string();
                if name.is_empty() {
                    return None;
                }
                let file = event
                    .payload
                    .get("file")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(PathBuf::from);
                Some(BoundAgentProfile { name, file })
            })
    }
}
