//! OmniCode memory (spec 0022): record model, scope isolation, trust algebra,
//! durable store, lexical retrieval, capture, consolidation, continuity and
//! prompt injection/curated snapshot.
//!
//! Leaf crate: no internal crate dependencies. Tools and TUI are layered on
//! top in W1-11.

pub mod capture;
pub mod consolidate;
pub mod continuity;
pub mod curated;
pub mod inject;
mod lexical;
pub mod limits;
pub mod model;
pub mod retrieve;
pub mod review;
pub mod scope;
pub mod store;
mod store_legal;
mod store_ops;
pub mod trust;

use thiserror::Error;

pub use capture::{
    capture_agent, capture_compaction_task_state, capture_user_preferences, collect_file_evidence,
    extract_preferences, note_access, parse_compaction_summary,
};
pub use consolidate::{
    ConsolidationReport, RelevanceItem, consolidate_duplicates, normalize_for_fingerprint,
    relevance_score, select_relevant,
};
pub use continuity::{
    SessionContinuityState, capture_session_continuity, load_session_continuity,
    render_continuity_block,
};
pub use curated::{CuratedMemory, CuratedOutcome, CuratedTarget, CuratedUsage};
pub use inject::{
    FrozenSnapshot, MEMORY_GUIDANCE, memory_guidance, render_prompt_memory,
    render_prompt_memory_with_continuity, render_retrieved_block, render_retrieved_entry,
};
pub use limits::{
    AUTO_INJECT_MAX_CANDIDATES, AUTO_INJECT_MAX_CONTEXT_CHARS, AUTO_INJECT_MAX_MEMORY_CHARS,
    AUTO_INJECT_MAX_RESULTS, CONTINUITY_TAG, CURATED_ENTRY_DELIMITER, CURATED_MEMORY_FILE,
    CURATED_MEMORY_LIMIT_CHARS, CURATED_USER_FILE, CURATED_USER_LIMIT_CHARS, EVIDENCE_HASH_PREFIX,
    INDEX_FILE, LOCK_FILE, MAX_CONTENT_CHARS, MAX_CONTINUITY_ITEM_CHARS, MAX_CONTINUITY_ITEMS,
    MAX_EVIDENCE, MAX_HISTORY_PER_RECORD, MAX_ID_BYTES, MAX_QUERY_CHARS, MAX_REVIEW_ITEMS,
    MAX_TAG_CHARS, MAX_TAGS, MEMORY_DIR_NAME, MEMORY_ID_PREFIX, REVIEW_FILE, REVIEW_VERSION,
    STORE_FILE, STORE_VERSION, TASK_STATE_TAG,
};
pub use model::{
    MemoryDraft, MemoryEvidence, MemoryRecord, MemoryStatus, Provenance, Retention, Sensitivity,
};
pub use retrieve::{
    RetrievalBudget, RetrievalBudgetReport, RetrievalPurpose, RetrievalQuery, RetrievalResult,
    RetrievedMemory, index_terms, retrieve, split_identifiers, stem, tokenize,
};
pub use review::{ReviewItem, ReviewQueue};
pub use scope::{MemoryScope, ScopeView, scope_key};
pub use store::{
    EvidenceRefreshReport, MemoryExport, MemoryHistoryEntry, MemoryIndex, MemoryIndexEntry,
    MemoryStore,
};
pub use trust::{
    EvidenceCheck, EvidenceOutcome, TrustActor, TrustLevel, apply_evidence_check, check_evidence,
    confirm_by_user, evidence_for_file, evidence_for_text, hash_bytes, hash_text, initial_trust,
    may_promote, promote, verify_record_evidence,
};

/// Typed memory errors (no panics on IO, corruption or policy paths).
#[derive(Debug, Error)]
pub enum MemoryError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("memory json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("memory content must not be empty")]
    EmptyContent,
    #[error("memory content exceeds {max} characters (got {got})")]
    ContentTooLong { max: usize, got: usize },
    #[error("invalid memory scope: {0}")]
    InvalidScope(String),
    #[error("invalid memory record: {0}")]
    InvalidRecord(String),
    #[error("too many tags (max {max})")]
    TooManyTags { max: usize },
    #[error("invalid tag: {0}")]
    InvalidTag(String),
    #[error("too many evidence entries (max {max})")]
    TooManyEvidence { max: usize },
    #[error("invalid evidence: {0}")]
    InvalidEvidence(String),
    #[error("memory not found: {0}")]
    NotFound(String),
    #[error("memory already exists: {0}")]
    AlreadyExists(String),
    #[error("memory store is read-only (locked by another process)")]
    ReadOnly,
    #[error("legal hold blocks {operation} on memory {id}")]
    LegalHold { id: String, operation: &'static str },
    #[error("trust escalation denied: {0}")]
    TrustEscalation(String),
    #[error("unsupported memory store version {found} (supported {supported})")]
    UnsupportedVersion { found: u32, supported: u32 },
    #[error("corrupt memory store: {0}")]
    Corrupt(String),
    #[error("curated memory {file} is unreadable: {reason}")]
    CuratedRead { file: String, reason: String },
    #[error(
        "would put {target} at {new_total}/{limit} chars: over limit by {over} chars; shorten or remove entries"
    )]
    CuratedOverLimit {
        target: String,
        new_total: usize,
        limit: usize,
        over: usize,
    },
    #[error("no entry matched '{query}' in {target}")]
    CuratedNotFound { target: String, query: String },
    #[error("multiple entries matched '{query}' in {target}")]
    CuratedAmbiguous {
        target: String,
        query: String,
        matches: Vec<String>,
    },
    #[error("invalid curated memory edit: {0}")]
    CuratedInvalid(String),
    #[error("pending review not found: {0}")]
    ReviewNotFound(String),
}

pub type MemoryResult<T> = Result<T, MemoryError>;
