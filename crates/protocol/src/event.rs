//! Event contract stored in `wire.jsonl`.
//!
//! A record is self-describing and hash-chained: `hash = blake3(canonical
//! fields + prev)`. `seq` is per-agent, strictly increasing from 1.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::version::WIRE_VERSION;

/// Known durable event kinds for M0. Unknown kinds are still accepted on read
/// (forward compatibility) and flagged by the kernel, never dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    SessionCreated,
    SessionRenamed,
    PromptSubmitted,
    AssistantDelta,
    AssistantMessage,
    ToolCall,
    ToolResult,
    ApprovalRequested,
    ApprovalDecided,
    GoalSet,
    GoalUpdated,
    CompactionStarted,
    CompactionApplied,
    CompactionCompleted,
    CompactionCancelled,
    SessionForked,
    SessionUndone,
    SessionMoved,
    InstructionsUpdated,
    ReminderInjected,
    RetryScheduled,
    TodoUpdated,
    Note,
    AgentSpawned,
    AgentCompleted,
    AgentFailed,
    TaskCreated,
    TaskUpdated,
    TaskCompleted,
    SwarmModeEnter,
    SwarmModeExit,
    SwarmStarted,
    SwarmItem,
    SwarmCompleted,
    CronCreated,
    CronFired,
    CronDeleted,
    AutomationCreated,
    AutomationUpdated,
    AutomationDeleted,
    AutomationOutcome,
    MemoryUpdated,
    HookDecision,
    InboxEnqueued,
    InboxDelivered,
    ExecutionClaimed,
    ExecutionReleased,
    FileChanged,
    TurnDiff,
    FileRestored,
    BudgetReached,
}

/// Canonical name table (stable wire strings; do not rename).
pub const KIND_NAMES: &[&str] = &[
    "session_created",
    "session_renamed",
    "prompt_submitted",
    "assistant_delta",
    "assistant_message",
    "tool_call",
    "tool_result",
    "approval_requested",
    "approval_decided",
    "goal_set",
    "goal_updated",
    "compaction_started",
    "compaction_applied",
    "compaction_completed",
    "compaction_cancelled",
    "session_forked",
    "session_undone",
    "session_moved",
    "instructions_updated",
    "reminder_injected",
    "retry_scheduled",
    "todo_updated",
    "note",
    "agent_spawned",
    "agent_completed",
    "agent_failed",
    "task_created",
    "task_updated",
    "task_completed",
    "swarm_mode_enter",
    "swarm_mode_exit",
    "swarm_started",
    "swarm_item",
    "swarm_completed",
    "cron_created",
    "cron_fired",
    "cron_deleted",
    "automation_created",
    "automation_updated",
    "automation_deleted",
    "automation_outcome",
    "memory_updated",
    "hook_decision",
    "inbox_enqueued",
    "inbox_delivered",
    "execution_claimed",
    "execution_released",
    "file_changed",
    "turn_diff",
    "file_restored",
    "budget_reached",
];

impl EventKind {
    /// Return storing-format string for this kind.
    pub fn as_str(self) -> &'static str {
        match self {
            EventKind::SessionCreated => "session_created",
            EventKind::SessionRenamed => "session_renamed",
            EventKind::PromptSubmitted => "prompt_submitted",
            EventKind::AssistantDelta => "assistant_delta",
            EventKind::AssistantMessage => "assistant_message",
            EventKind::ToolCall => "tool_call",
            EventKind::ToolResult => "tool_result",
            EventKind::ApprovalRequested => "approval_requested",
            EventKind::ApprovalDecided => "approval_decided",
            EventKind::GoalSet => "goal_set",
            EventKind::GoalUpdated => "goal_updated",
            EventKind::CompactionStarted => "compaction_started",
            EventKind::CompactionApplied => "compaction_applied",
            EventKind::CompactionCompleted => "compaction_completed",
            EventKind::CompactionCancelled => "compaction_cancelled",
            EventKind::SessionForked => "session_forked",
            EventKind::SessionUndone => "session_undone",
            EventKind::SessionMoved => "session_moved",
            EventKind::InstructionsUpdated => "instructions_updated",
            EventKind::ReminderInjected => "reminder_injected",
            EventKind::RetryScheduled => "retry_scheduled",
            EventKind::TodoUpdated => "todo_updated",
            EventKind::Note => "note",
            EventKind::AgentSpawned => "agent_spawned",
            EventKind::AgentCompleted => "agent_completed",
            EventKind::AgentFailed => "agent_failed",
            EventKind::TaskCreated => "task_created",
            EventKind::TaskUpdated => "task_updated",
            EventKind::TaskCompleted => "task_completed",
            EventKind::SwarmModeEnter => "swarm_mode_enter",
            EventKind::SwarmModeExit => "swarm_mode_exit",
            EventKind::SwarmStarted => "swarm_started",
            EventKind::SwarmItem => "swarm_item",
            EventKind::SwarmCompleted => "swarm_completed",
            EventKind::CronCreated => "cron_created",
            EventKind::CronFired => "cron_fired",
            EventKind::CronDeleted => "cron_deleted",
            EventKind::AutomationCreated => "automation_created",
            EventKind::AutomationUpdated => "automation_updated",
            EventKind::AutomationDeleted => "automation_deleted",
            EventKind::AutomationOutcome => "automation_outcome",
            EventKind::MemoryUpdated => "memory_updated",
            EventKind::HookDecision => "hook_decision",
            EventKind::InboxEnqueued => "inbox_enqueued",
            EventKind::InboxDelivered => "inbox_delivered",
            EventKind::ExecutionClaimed => "execution_claimed",
            EventKind::ExecutionReleased => "execution_released",
            EventKind::FileChanged => "file_changed",
            EventKind::TurnDiff => "turn_diff",
            EventKind::FileRestored => "file_restored",
            EventKind::BudgetReached => "budget_reached",
        }
    }

    /// Parse a wire kind string. Returns `None` for unknown (future) kinds.
    pub fn parse(value: &str) -> Option<Self> {
        KIND_NAMES
            .iter()
            .zip([
                EventKind::SessionCreated,
                EventKind::SessionRenamed,
                EventKind::PromptSubmitted,
                EventKind::AssistantDelta,
                EventKind::AssistantMessage,
                EventKind::ToolCall,
                EventKind::ToolResult,
                EventKind::ApprovalRequested,
                EventKind::ApprovalDecided,
                EventKind::GoalSet,
                EventKind::GoalUpdated,
                EventKind::CompactionStarted,
                EventKind::CompactionApplied,
                EventKind::CompactionCompleted,
                EventKind::CompactionCancelled,
                EventKind::SessionForked,
                EventKind::SessionUndone,
                EventKind::SessionMoved,
                EventKind::InstructionsUpdated,
                EventKind::ReminderInjected,
                EventKind::RetryScheduled,
                EventKind::TodoUpdated,
                EventKind::Note,
                EventKind::AgentSpawned,
                EventKind::AgentCompleted,
                EventKind::AgentFailed,
                EventKind::TaskCreated,
                EventKind::TaskUpdated,
                EventKind::TaskCompleted,
                EventKind::SwarmModeEnter,
                EventKind::SwarmModeExit,
                EventKind::SwarmStarted,
                EventKind::SwarmItem,
                EventKind::SwarmCompleted,
                EventKind::CronCreated,
                EventKind::CronFired,
                EventKind::CronDeleted,
                EventKind::AutomationCreated,
                EventKind::AutomationUpdated,
                EventKind::AutomationDeleted,
                EventKind::AutomationOutcome,
                EventKind::MemoryUpdated,
                EventKind::HookDecision,
                EventKind::InboxEnqueued,
                EventKind::InboxDelivered,
                EventKind::ExecutionClaimed,
                EventKind::ExecutionReleased,
                EventKind::FileChanged,
                EventKind::TurnDiff,
                EventKind::FileRestored,
                EventKind::BudgetReached,
            ])
            .find_map(|(name, kind)| (*name == value).then_some(kind))
    }
}

impl std::fmt::Display for EventKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A single record in an agent's append-only wire log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EventRecord {
    /// Wire format version (`WIRE_VERSION` of the writer).
    pub v: u8,
    /// Per-agent sequence number, 1-based.
    pub seq: u64,
    pub session_id: String,
    pub agent_id: String,
    /// Wire kind string; unknown kinds are kept verbatim.
    pub kind: String,
    /// Milliseconds since Unix epoch (UTC).
    pub ts: i64,
    /// Arbitrary JSON payload validated by the writer.
    pub payload: serde_json::Value,
    /// BLAKE3 hex hash of the previous record (`""` for the first record).
    pub prev: String,
    /// BLAKE3 hex hash over the canonical fields of this record.
    pub hash: String,
}

impl EventRecord {
    /// Construct a record with an empty hash/prev; `kernel` fills the chain fields.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        session_id: impl Into<String>,
        agent_id: impl Into<String>,
        kind: impl Into<String>,
        ts: i64,
        payload: serde_json::Value,
    ) -> Self {
        Self {
            v: WIRE_VERSION,
            seq: 0,
            session_id: session_id.into(),
            agent_id: agent_id.into(),
            kind: kind.into(),
            ts,
            payload,
            prev: String::new(),
            hash: String::new(),
        }
    }

    /// Canonical bytes for hashing: fields in fixed order, prev included.
    pub fn hash_input(&self) -> Vec<u8> {
        let canonical = (
            self.v,
            self.seq,
            &self.session_id,
            &self.agent_id,
            &self.kind,
            self.ts,
            &self.payload,
            &self.prev,
        );
        serde_json::to_vec(&canonical).expect("protocol record is JSON-serializable")
    }
}
