//! Session and agent identifiers + metadata contract.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::ProtoError;

/// Newtype wrapper for a validated session id.
#[derive(
    Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct SessionId(pub String);

/// Newtype wrapper for a validated agent id.
#[derive(
    Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct AgentId(pub String);

impl SessionId {
    /// Validate `[A-Za-z0-9._-]{1,128}` (no path separators, no dot-only names).
    pub fn parse(value: impl Into<String>) -> Result<Self, ProtoError> {
        let value = value.into();
        validate_id(&value).map_err(|_| ProtoError::InvalidId(value.clone()))?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AgentId {
    /// Validate `[A-Za-z0-9._-]{1,64}`.
    pub fn parse(value: impl Into<String>) -> Result<Self, ProtoError> {
        let value = value.into();
        let ok = !value.is_empty()
            && value.len() <= 64
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
            && value != "."
            && value != "..";
        if ok {
            Ok(Self(value))
        } else {
            Err(ProtoError::InvalidId(value))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn validate_id(value: &str) -> Result<(), ()> {
    let ok = !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && value != "."
        && value != "..";
    if ok { Ok(()) } else { Err(()) }
}

/// Cached metadata file `sessions/<id>/session.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SessionMeta {
    pub id: String,
    pub title: String,
    /// RFC 3339 creation time (UTC).
    pub created_at: String,
    /// RFC 3339 last-update time (UTC).
    pub updated_at: String,
    /// Primary agent id (always `"main"` in M0).
    pub main_agent: String,
    /// Parent session id when created by fork.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked_from: Option<String>,
    /// Last sequence number of the parent included in a fork.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork_at_seq: Option<u64>,
    /// Workspace directory the session belongs to (old `workDir`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub work_dir: String,
    /// Last submitted prompt text, sanitized + truncated (old `lastPrompt`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_prompt: Option<String>,
    /// True once the user set the title explicitly (`/title`), so auto-title
    /// from the first prompt no longer replaces it (old `titleKind: custom`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub custom_title: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}
