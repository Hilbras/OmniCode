//! Memory scopes and visibility isolation.
//!
//! Scopes are `global | workspace | repository | session | channel`; each
//! non-global tier carries its identifying id. `scope_key` is the stable
//! persisted key used by the store and index; visibility is evaluated against
//! a [`ScopeView`] (the caller's current workspace/repository/session/channel).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::MemoryError;

/// The scope a memory belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MemoryScope {
    Global,
    Workspace { workspace_id: String },
    Repository { repository_id: String },
    Session { session_id: String },
    Channel { channel_id: String },
}

/// The identities a reader is acting under.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScopeView {
    pub workspace_id: Option<String>,
    pub repository_id: Option<String>,
    pub session_id: Option<String>,
    pub channel_id: Option<String>,
}

impl ScopeView {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_workspace(mut self, id: impl Into<String>) -> Self {
        self.workspace_id = Some(id.into());
        self
    }

    pub fn with_repository(mut self, id: impl Into<String>) -> Self {
        self.repository_id = Some(id.into());
        self
    }

    pub fn with_session(mut self, id: impl Into<String>) -> Self {
        self.session_id = Some(id.into());
        self
    }

    pub fn with_channel(mut self, id: impl Into<String>) -> Self {
        self.channel_id = Some(id.into());
        self
    }

    /// Whether a memory in `scope` is visible to this viewer.
    pub fn can_see(&self, scope: &MemoryScope) -> bool {
        match scope {
            MemoryScope::Global => true,
            MemoryScope::Workspace { workspace_id } => {
                self.workspace_id.as_deref() == Some(workspace_id.as_str())
            }
            MemoryScope::Repository { repository_id } => {
                self.repository_id.as_deref() == Some(repository_id.as_str())
            }
            MemoryScope::Session { session_id } => {
                self.session_id.as_deref() == Some(session_id.as_str())
            }
            MemoryScope::Channel { channel_id } => {
                self.channel_id.as_deref() == Some(channel_id.as_str())
            }
        }
    }
}

/// Validate a scope and return its stable key (`global`, `workspace:<id>`, ...).
pub fn scope_key(scope: &MemoryScope) -> Result<String, MemoryError> {
    let key = match scope {
        MemoryScope::Global => "global".to_string(),
        MemoryScope::Workspace { workspace_id } => {
            format!("workspace:{}", require_id("workspace_id", workspace_id)?)
        }
        MemoryScope::Repository { repository_id } => {
            format!("repository:{}", require_id("repository_id", repository_id)?)
        }
        MemoryScope::Session { session_id } => {
            format!("session:{}", require_id("session_id", session_id)?)
        }
        MemoryScope::Channel { channel_id } => {
            format!("channel:{}", require_id("channel_id", channel_id)?)
        }
    };
    Ok(key)
}

impl MemoryScope {
    /// Validate and return the stable scope key.
    pub fn key(&self) -> Result<String, MemoryError> {
        scope_key(self)
    }

    /// Short tier name (`global`, `workspace`, `repository`, `session`, `channel`).
    pub fn tier(&self) -> &'static str {
        match self {
            MemoryScope::Global => "global",
            MemoryScope::Workspace { .. } => "workspace",
            MemoryScope::Repository { .. } => "repository",
            MemoryScope::Session { .. } => "session",
            MemoryScope::Channel { .. } => "channel",
        }
    }

    /// Whether a viewer can see a memory in this scope.
    pub fn visible_to(&self, view: &ScopeView) -> bool {
        view.can_see(self)
    }
}

fn require_id<'a>(field: &str, value: &'a str) -> Result<&'a str, MemoryError> {
    if value.trim().is_empty() {
        return Err(MemoryError::InvalidScope(format!(
            "{field} must not be empty"
        )));
    }
    Ok(value)
}
