//! OmniCode tools — one contract for builtin, user, MCP and plugin tools.
//!
//! ```text
//! Registry::with_builtins()  ->  resolve("Read")  ->  Scheduler::run_batch(calls)
//! ```
//!
//! Contract shape merged from the corpus (reference `toolContract.ts`, ZCode
//! `ToolEntry`, qwen `DeclarativeTool`, codex `ToolSpec`):
//! - `ToolMeta`: name, aliases, description, JSON-Schema parameters, readOnly/
//!   destructive/concurrentSafe, sideEffectScope, disclosure, maxOutputBytes;
//! - `ToolAccesses` + `conflict()` → scheduler runs non-conflicting calls concurrently;
//! - `ToolResult { output, isError, truncated, spill, stopTurn, note }`;
//! - errors are returned as model-visible results, never thrown to the loop.

pub mod builtins;
pub mod context;
pub mod contract;
pub mod dedupe;
pub mod execution;
pub mod file_cache;
pub mod goal;
pub mod hints;
pub mod limits;
pub mod lsp_port;
pub mod media_port;
pub mod memory_port;
mod path_commands;
pub mod path_policy;
mod path_resolve;
pub mod ports;
pub mod question;
pub mod registry;
pub mod scheduler;
pub mod schema;
pub mod search_port;
pub mod sensitive;
pub mod spill;
pub mod task_inline;
pub mod task_port;
pub mod truncate;

pub use contract::Spill;
pub use contract::{
    AllowedHostsResolver, CallRequest, Disclosure, SideEffect, Tool, ToolAccess, ToolAccesses,
    ToolContext, ToolMeta, ToolOutput, ToolResult, ToolSource, ToolUpdate, ToolUpdateCallback,
};
pub use execution::{AfterToolHook, METADATA_MAX_BYTES, ToolCallInfo};
pub use file_cache::{FileReadCache, FileStamp};
pub use memory_port::{
    CuratedMemoryRequest, CuratedMemoryResult, MemoryEvidenceView, MemoryForgetRequest,
    MemoryForgetResult, MemoryManageRequest, MemoryManageResult, MemoryPort, MemoryRecordView,
    MemorySaveRequest, MemorySaveResult, MemorySearchHit, MemorySearchRequest, MemorySearchResult,
};
pub use path_policy::{PathPolicy, PathVerdict, is_sensitive_file};
pub use ports::{
    AutomationCreateView, AutomationPort, AutomationView, CronCreateRequest, CronJobView, CronPort,
    FetchUrlPort, FetchUrlRequest, FetchUrlResponse, HistoryPort, LspOperation, LspPort,
    LspRequest, LspResult, MediaPort, MediaRegion, MediaRequest, MediaResponse, NotifyPort,
    PermissionGrant, PermissionPort, PermissionRuleRequest, SearchHitView, SearchPort,
    SearchRequestView, SearchResponseView, SubagentInfo, SubagentOutcome, SubagentPort,
    SubagentRequest, SubagentStopResult, SwarmPort, WebSearchPort, WebSearchRequest,
    WebSearchResponse, WebSearchResult,
};
pub use registry::{Entry, Registry, is_reserved_tool_name, normalize_tool_name};
pub use scheduler::{BatchOutcome, Scheduler};
pub use schema::ArgSchema;
pub use sensitive::sensitive_refusal;
pub use task_inline::InlineTaskManager;
pub use task_port::{TaskKind, TaskPort, TaskSnapshot, TaskSpec, TaskStatus};
pub use truncate::{DEFAULT_MAX_CHARS, truncate};

/// Tools error type.
#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error("unknown tool: {0}")]
    NotFound(String),
    #[error("invalid arguments for {tool}: {message}")]
    InvalidArgs { tool: String, message: String },
    #[error("tool {0} failed: {1}")]
    Failed(String, String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, ToolError>;
