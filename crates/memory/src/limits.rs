//! Pinned memory limits and durable layout constants (spec 0022a).

/// Maximum memory content length in Unicode scalar values.
pub const MAX_CONTENT_CHARS: usize = 4000;
/// Maximum tags per record.
pub const MAX_TAGS: usize = 32;
/// Maximum tag length in Unicode scalar values.
pub const MAX_TAG_CHARS: usize = 64;
/// Maximum evidence entries per record.
pub const MAX_EVIDENCE: usize = 32;
/// Maximum retained history pre-images per memory id.
pub const MAX_HISTORY_PER_RECORD: usize = 20;
/// Maximum memory id length in bytes.
pub const MAX_ID_BYTES: usize = 128;
/// Memory id prefix.
pub const MEMORY_ID_PREFIX: &str = "mem_";
/// Default directory under the OmniCode home.
pub const MEMORY_DIR_NAME: &str = "memory";
/// Versioned store file name.
pub const STORE_FILE: &str = "memory.json";
/// Derived index file name.
pub const INDEX_FILE: &str = "index.json";
/// Single-writer lock file name.
pub const LOCK_FILE: &str = ".memory.lock";
/// Current store schema version.
pub const STORE_VERSION: u32 = 1;
/// Current index schema version.
pub const INDEX_VERSION: u32 = 1;
/// Evidence hash scheme prefix.
pub const EVIDENCE_HASH_PREFIX: &str = "blake3:";

// --- retrieval / capture / injection (spec 0022b) ---

/// Maximum query length in Unicode scalar values before truncation.
pub const MAX_QUERY_CHARS: usize = 512;
/// Explicit search defaults.
pub const RETRIEVAL_DEFAULT_MAX_RESULTS: usize = 8;
pub const RETRIEVAL_DEFAULT_MAX_CONTEXT_CHARS: usize = 4000;
pub const RETRIEVAL_DEFAULT_MAX_MEMORY_CHARS: usize = 600;
pub const RETRIEVAL_DEFAULT_MAX_CANDIDATES: usize = 400;
/// Auto-injection defaults (trusted+ only).
pub const AUTO_INJECT_MAX_RESULTS: usize = 5;
pub const AUTO_INJECT_MAX_CONTEXT_CHARS: usize = 1500;
pub const AUTO_INJECT_MAX_MEMORY_CHARS: usize = 300;
pub const AUTO_INJECT_MAX_CANDIDATES: usize = 60;
/// Curated snapshot files and budgets.
pub const CURATED_MEMORY_FILE: &str = "MEMORY.md";
pub const CURATED_USER_FILE: &str = "USER.md";
pub const CURATED_MEMORY_LIMIT_CHARS: usize = 2200;
pub const CURATED_USER_LIMIT_CHARS: usize = 1375;
pub const CURATED_ENTRY_DELIMITER: &str = "\n§\n";
/// Review queue file and limits.
pub const REVIEW_FILE: &str = "review-queue.json";
pub const REVIEW_VERSION: u32 = 1;
pub const MAX_REVIEW_ITEMS: usize = 200;
/// Continuity/task-state capture bounds.
pub const MAX_CONTINUITY_ITEMS: usize = 12;
pub const MAX_CONTINUITY_ITEM_CHARS: usize = 300;
pub const CONTINUITY_TAG: &str = "continuity";
pub const TASK_STATE_TAG: &str = "task_state";
