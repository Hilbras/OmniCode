//! Memory tool port (spec 0022c): model-facing memory operations injected by
//! the SDK via `ToolContext::memory_port`. Tools stay a leaf; all storage,
//! scope, trust and event wiring lives behind this trait.

use serde::{Deserialize, Serialize};

/// One evidence citation on a memory view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryEvidenceView {
    pub path: String,
    pub hash: String,
    pub captured_at: i64,
}

/// Model-facing snapshot of a memory record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryRecordView {
    pub id: String,
    pub content: String,
    /// Scope tier (`global|workspace|repository|session|channel`).
    pub scope: String,
    pub scope_key: String,
    pub trust: String,
    pub sensitivity: String,
    pub status: String,
    pub provenance: String,
    pub stale: bool,
    pub legal_hold: bool,
    pub tags: Vec<String>,
    pub evidence: Vec<MemoryEvidenceView>,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_used_at: Option<i64>,
    pub expires_at: Option<i64>,
    pub retention: String,
    pub superseded_by: Option<String>,
}

/// Explicit memory search request (`memory_search`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemorySearchRequest {
    pub query: String,
    pub scope: Option<String>,
    pub include_untrusted: bool,
    pub limit: Option<usize>,
}

/// One ranked search hit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemorySearchHit {
    pub record: MemoryRecordView,
    pub score: f64,
    pub matched_groups: usize,
    pub total_groups: usize,
}

/// Search result with honest completeness reporting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemorySearchResult {
    pub hits: Vec<MemorySearchHit>,
    pub complete: bool,
    pub reason: Option<String>,
}

/// Agent save request (`memory_save`). Provenance is always agent and trust
/// is always unverified; trust/legal_hold are not representable here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemorySaveRequest {
    pub content: String,
    pub scope: Option<String>,
    pub tags: Vec<String>,
    pub evidence_paths: Vec<String>,
    pub sensitivity: Option<String>,
    pub review: bool,
}

/// Save outcome: a stored record or a queued review item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemorySaveResult {
    pub record: Option<MemoryRecordView>,
    pub pending_id: Option<String>,
    pub queued: bool,
    pub message: String,
}

/// Forget request (`memory_forget`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryForgetRequest {
    pub id: String,
    pub reason: Option<String>,
}

/// Forget outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryForgetResult {
    /// `invalidated`, `not_found`, or `not_active`.
    pub status: String,
    pub record: Option<MemoryRecordView>,
    pub message: Option<String>,
}

/// Management request (`memory_manage`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryManageRequest {
    /// `list | show | consolidate | expire`.
    pub action: String,
    pub id: Option<String>,
    pub scope: Option<String>,
    pub status: Option<String>,
    pub limit: Option<usize>,
}

/// Management outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryManageResult {
    pub action: String,
    pub records: Vec<MemoryRecordView>,
    pub affected_ids: Vec<String>,
    pub summary: String,
}

/// Curated `memory` tool request (`MEMORY.md`/`USER.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CuratedMemoryRequest {
    pub target: String,
    pub action: String,
    pub content: Option<String>,
    pub old_text: Option<String>,
    pub new_text: Option<String>,
}

/// Curated `memory` tool outcome, including live entries and rendered block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CuratedMemoryResult {
    pub target: String,
    pub action: String,
    pub changed: bool,
    pub message: String,
    pub usage: String,
    pub entry_count: usize,
    pub entries: Vec<String>,
    pub rendered_block: Option<String>,
}

/// Host-injected memory port; absent port fails closed with
/// `memory port unavailable`.
pub trait MemoryPort: Send + Sync {
    fn search(&self, _request: MemorySearchRequest) -> Result<MemorySearchResult, String> {
        Err("memory port unavailable".into())
    }

    fn save(&self, _request: MemorySaveRequest) -> Result<MemorySaveResult, String> {
        Err("memory port unavailable".into())
    }

    fn forget(&self, _request: MemoryForgetRequest) -> Result<MemoryForgetResult, String> {
        Err("memory port unavailable".into())
    }

    fn manage(&self, _request: MemoryManageRequest) -> Result<MemoryManageResult, String> {
        Err("memory port unavailable".into())
    }

    fn curated(&self, _request: CuratedMemoryRequest) -> Result<CuratedMemoryResult, String> {
        Err("memory port unavailable".into())
    }
}
