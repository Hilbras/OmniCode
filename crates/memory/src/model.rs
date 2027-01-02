//! Durable memory record model (spec 0022a).
//!
//! One record carries its content, scope, scope key, trust, sensitivity,
//! status, provenance, evidence citations, timestamps, retention, legal hold,
//! tags and supersession link. Trust-changing algebra lives in [`crate::trust`].

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scope::ScopeView;
use crate::trust::TrustLevel;
use crate::{MemoryError, limits};

/// Who authored a memory. Agent-authored memories always start unverified.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Provenance {
    Agent,
    User,
    System,
}

impl Provenance {
    pub fn as_str(self) -> &'static str {
        match self {
            Provenance::Agent => "agent",
            Provenance::User => "user",
            Provenance::System => "system",
        }
    }
}

/// Sensitivity classification. Secret memories never reach a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Sensitivity {
    Normal,
    Secret,
}

impl Sensitivity {
    pub fn as_str(self) -> &'static str {
        match self {
            Sensitivity::Normal => "normal",
            Sensitivity::Secret => "secret",
        }
    }
}

/// Lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MemoryStatus {
    Active,
    Superseded,
    Expired,
    Invalidated,
}

impl MemoryStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            MemoryStatus::Active => "active",
            MemoryStatus::Superseded => "superseded",
            MemoryStatus::Expired => "expired",
            MemoryStatus::Invalidated => "invalidated",
        }
    }
}

/// Retention mode. Pinned records ignore expiry timestamps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Retention {
    Pinned,
    #[default]
    Persistent,
    Ephemeral,
    Decaying,
}

impl Retention {
    pub fn as_str(self) -> &'static str {
        match self {
            Retention::Pinned => "pinned",
            Retention::Persistent => "persistent",
            Retention::Ephemeral => "ephemeral",
            Retention::Decaying => "decaying",
        }
    }
}

/// One citation backing a memory. `hash` is the content hash at capture time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryEvidence {
    pub path: String,
    pub hash: String,
    pub captured_at: i64,
}

/// A stored memory record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryRecord {
    pub id: String,
    pub content: String,
    pub scope: crate::scope::MemoryScope,
    pub scope_key: String,
    pub trust: TrustLevel,
    pub sensitivity: Sensitivity,
    pub status: MemoryStatus,
    pub provenance: Provenance,
    pub evidence: Vec<MemoryEvidence>,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_used_at: Option<i64>,
    pub retention: Retention,
    pub legal_hold: bool,
    pub tags: Vec<String>,
    pub superseded_by: Option<String>,
    /// Set when evidence changed and trust was demoted; shown as `(stale)`.
    #[serde(default)]
    pub stale: bool,
    /// Optional expiry timestamp (ignored when retention is pinned).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
}

/// Fields supplied when creating a new memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryDraft {
    pub content: String,
    pub scope: crate::scope::MemoryScope,
    pub provenance: Provenance,
    pub sensitivity: Sensitivity,
    pub retention: Retention,
    pub evidence: Vec<MemoryEvidence>,
    pub tags: Vec<String>,
    pub expires_at: Option<i64>,
}

impl MemoryDraft {
    pub fn new(
        content: impl Into<String>,
        scope: crate::scope::MemoryScope,
        provenance: Provenance,
    ) -> Self {
        Self {
            content: content.into(),
            scope,
            provenance,
            sensitivity: Sensitivity::Normal,
            retention: Retention::Persistent,
            evidence: Vec::new(),
            tags: Vec::new(),
            expires_at: None,
        }
    }

    pub fn with_sensitivity(mut self, sensitivity: Sensitivity) -> Self {
        self.sensitivity = sensitivity;
        self
    }

    pub fn with_retention(mut self, retention: Retention) -> Self {
        self.retention = retention;
        self
    }

    pub fn with_evidence(mut self, evidence: Vec<MemoryEvidence>) -> Self {
        self.evidence = evidence;
        self
    }

    pub fn with_tags(mut self, tags: Vec<String>) -> Self {
        self.tags = tags;
        self
    }

    pub fn with_expires_at(mut self, expires_at: Option<i64>) -> Self {
        self.expires_at = expires_at;
        self
    }
}

impl MemoryRecord {
    /// Normalize and validate memory content (trimmed, non-empty, default cap).
    pub fn normalize_content(content: &str) -> Result<String, MemoryError> {
        Self::normalize_content_with_limit(content, limits::MAX_CONTENT_CHARS)
    }

    /// Normalize and validate memory content against an explicit char cap.
    pub fn normalize_content_with_limit(
        content: &str,
        max_chars: usize,
    ) -> Result<String, MemoryError> {
        let trimmed = content.trim();
        if trimmed.is_empty() {
            return Err(MemoryError::EmptyContent);
        }
        let len = trimmed.chars().count();
        if len > max_chars {
            return Err(MemoryError::ContentTooLong {
                max: max_chars,
                got: len,
            });
        }
        Ok(trimmed.to_string())
    }

    /// Validate and normalize tags: non-empty, bounded count and length.
    pub fn normalize_tags(tags: &[String]) -> Result<Vec<String>, MemoryError> {
        if tags.len() > limits::MAX_TAGS {
            return Err(MemoryError::TooManyTags {
                max: limits::MAX_TAGS,
            });
        }
        let mut out = Vec::with_capacity(tags.len());
        for tag in tags {
            let trimmed = tag.trim();
            if trimmed.is_empty() {
                return Err(MemoryError::InvalidTag("tag must not be empty".into()));
            }
            if trimmed.chars().count() > limits::MAX_TAG_CHARS {
                return Err(MemoryError::InvalidTag(format!(
                    "tag exceeds {} characters",
                    limits::MAX_TAG_CHARS
                )));
            }
            out.push(trimmed.to_string());
        }
        Ok(out)
    }

    /// Validate evidence entries (non-empty paths and hashes, bounded count).
    pub fn validate_evidence(evidence: &[MemoryEvidence]) -> Result<(), MemoryError> {
        if evidence.len() > limits::MAX_EVIDENCE {
            return Err(MemoryError::TooManyEvidence {
                max: limits::MAX_EVIDENCE,
            });
        }
        for item in evidence {
            if item.path.trim().is_empty() {
                return Err(MemoryError::InvalidEvidence(
                    "evidence path must not be empty".into(),
                ));
            }
            if item.hash.trim().is_empty() {
                return Err(MemoryError::InvalidEvidence(
                    "evidence hash must not be empty".into(),
                ));
            }
        }
        Ok(())
    }

    /// True when the record's retention/expiry says it has expired at `now`.
    pub fn is_expired(&self, now: i64) -> bool {
        if self.status == MemoryStatus::Expired {
            return true;
        }
        if self.retention == Retention::Pinned {
            return false;
        }
        self.expires_at.is_some_and(|expires| expires <= now)
    }

    /// Trusted or higher, active, not expired, and not secret.
    pub fn can_inject(&self, now: i64) -> bool {
        self.trust.is_trusted_or_higher()
            && self.status == MemoryStatus::Active
            && !self.is_expired(now)
            && self.sensitivity != Sensitivity::Secret
    }

    /// Secret memories may never be sent to a model provider.
    pub fn can_send_to_provider(&self) -> bool {
        self.sensitivity != Sensitivity::Secret
    }

    /// Whether this memory is visible to a viewer's scope context.
    pub fn visible_to(&self, view: &ScopeView) -> bool {
        view.can_see(&self.scope)
    }

    /// True when evidence change demoted this record.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// Trust level as a numeric rank (`unverified` = 0 .. `system` = 3).
    pub fn trust_rank(&self) -> u8 {
        self.trust.rank()
    }
}
