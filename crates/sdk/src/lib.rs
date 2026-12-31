//! OmniCode SDK — one facade over the session store for in-process hosts,
//! editor/IDE embeds and language bindings.
//!
//! ```text
//! Harness::open(home)              -> create/list/get sessions
//! session.on_event(cb)             -> stream events
//! session.events_after(seq)        -> cursor replay (resume)
//! session.set_approval_handler(cb) -> interactive approvals
//! Channel (memory | stdio)         -> JSON-RPC 2.0 transport, same dispatcher
//! ```

pub mod approvals;
pub mod auxiliary;
pub mod auxiliary_ladder;
pub mod btw;
pub mod channel;
pub mod compaction;
pub mod compaction_clear;
pub mod compaction_cooldown;
pub mod compaction_core;
pub mod compaction_engine;
pub mod compaction_env;
pub mod compaction_fallback;
pub mod compaction_files;
pub mod compaction_footer;
pub mod compaction_handoff;
pub mod compaction_instr;
pub mod compaction_micro;
pub mod compaction_modes;
pub mod compaction_overflow;
pub mod compaction_prune;
pub mod compaction_recent;
pub mod compaction_runtime;
pub mod compaction_summary;
pub mod compaction_thresholds;
pub mod context;
pub mod context_lengths;
pub mod cron_runtime;
mod cron_runtime_automation;
pub mod errors;
pub mod events;
pub mod execution;
pub mod goal;
pub mod goal_queue;
pub mod harness;
pub mod history_runtime;
pub mod hooks_runtime;
pub mod hooks_runtime_turn;
mod inbox_delivery;
pub mod instruction_delta;
pub mod lsp_runtime;
pub mod mcp_bridge;
pub mod media_runtime;
pub mod memory_control;
mod memory_port;
mod memory_port_ops;
mod memory_review_export;
pub mod memory_runtime;
pub mod model_metadata;
pub mod orphan;
pub mod plan;
pub mod plugins_runtime;
pub mod policy_gate;
pub mod prompt_runtime;
pub mod prompt_surface;
pub mod recovery;
pub mod revert;
pub mod runtime;
mod runtime_budget;
pub mod runtime_config;
pub mod runtime_helpers;
pub mod runtime_history;
mod runtime_hooks;
mod runtime_turn;
pub mod schema;
pub mod search;
mod search_summary;
pub mod session;
pub mod session_agent;
pub mod session_archive;
pub mod session_context;
mod session_goal;
mod session_history;
mod session_inbox;
mod session_log;
mod session_permissions;
pub mod session_swarm;
pub mod shell_runtime;
pub mod subagent_runtime;
pub mod swarm_runtime;
pub mod task_runtime;
pub mod todo;
pub mod usage;
pub mod usage_anchor;
pub mod usage_budget;
pub mod web_host;
pub mod wire;
pub mod workspace;

pub use approvals::{
    ApprovalDecision, ApprovalHandler, ApprovalRequest, ApprovalResponse, QuestionAnswer,
    QuestionHandler, QuestionItem, QuestionOption, QuestionRequest,
};
pub use auxiliary::{
    POST_AUXILIARY_CALL, PRE_AUXILIARY_CALL, ResolvedAuxRuntime, call_aux,
    generate_title_if_configured, resolve_aux_runtime,
};
pub use channel::{Channel, MemoryChannel, StdioChannel};
pub use errors::{ErrorCategory, SdkError, SdkResult};
pub use events::{EventFilter, EventStream, SdkEvent};
pub use harness::{Harness, HarnessOptions};
pub use inbox_delivery::BoundaryDelivery;
pub use revert::{PreRevertSnapshot, RevertReport, RevertRequest};
pub use search::{SearchHit, SearchKind, SearchLimits, SearchPage, SearchQuery, search_store};
pub use session::{SessionHandle, Turn};
pub use session_agent::BoundAgentProfile;
pub use session_archive::{ImportConflictError, MessageConflictError, RevertBoundary, RevertPlan};
pub use session_log::{LogListener, SessionLog, log_sync_marker};
pub use web_host::EgressFetchUrlPort;
pub use wire::{Capabilities, Method, RpcRequest, RpcResponse};

/// Facade re-exports: hosts talk to the SDK, not the leaf crates directly.
pub use omnicode_cron as cron;
pub use omnicode_history as history;
pub use omnicode_mcp as mcp;
pub use omnicode_memory as memory;
pub use omnicode_plugins as plugins;
pub use omnicode_session::{
    ApplyTransferReport, ExportOptions, ExportResult, ImportOptions, ImportResult, SessionTransfer,
    SessionTransferError, export_debug_zip, read_transfer,
};
pub use omnicode_session::{MAIN_AGENT, SessionStore};
pub use omnicode_skills as skills;
pub use omnicode_subagent as subagent;
pub use omnicode_tasks as tasks;
pub use omnicode_tools as tools;
