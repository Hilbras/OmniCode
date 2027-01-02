//! Typed payload registry for the durable event families the web transcript
//! projects (WEB-02). The wire `SdkEvent` keeps `kind: string` + `payload` for
//! forward compatibility; this map gives generated TypeScript a concrete shape
//! per known kind. Unknown kinds stay supported at runtime.

use schemars::JsonSchema;
use serde_json::Value;

use omnicode_sdk::events::SdkEvent;

/// Compile-time proof the registry names only real `JsonSchema` roots.
pub fn check_event_schema<T: JsonSchema>() {}

macro_rules! payload {
    ($(#[$meta:meta])* $name:ident { $($field:ident : $ty:ty),* $(,)? }) => {
        #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, JsonSchema)]
        pub struct $name {
            $(#[serde(default)] pub $field: $ty,)*
        }
    };
}

payload!(PromptSubmittedPayload { text: String, hidden: bool, synthetic: bool, source: String, origin: Option<Value> });
payload!(AssistantDeltaPayload { text: Option<String>, thinking: Option<String> });
payload!(AssistantMessagePayload { id: Option<String>, text: String, thinking: Option<String>, usage: Option<UsagePayload>, stop: Option<Value>, partial: bool, tool_calls: Vec<ToolCallRef> });
payload!(UsagePayload { input_tokens: Option<u64>, output_tokens: Option<u64>, cache_read_tokens: Option<u64>, cache_write_tokens: Option<u64> });
payload!(ToolCallRef {
    id: String,
    name: String,
    args: Value
});
payload!(ToolCallPayload { assistant_message_id: Option<String>, calls: Vec<ToolCallRef> });
payload!(ToolResultPayload { assistant_message_id: Option<String>, call_id: String, name: String, output: String, is_error: bool, truncated: bool, cached: bool, output_path: Option<String>, metadata: Option<Value>, structured_output: Option<Value> });
payload!(ApprovalRequestedPayload {
    approval_id: String,
    tool_call_id: String,
    tool_name: String,
    action: String,
    args: Value
});
payload!(ApprovalDecidedPayload { approval_id: String, decision: String, fingerprint: Option<String>, reason: Option<String> });
payload!(TodoUpdatedPayload { kind: Option<String>, todos: Vec<TodoItemPayload> });
payload!(TodoItemPayload {
    title: String,
    status: String
});
payload!(GoalUpdatedPayload { kind: Option<String>, goal: Option<Value>, reason: Option<String> });
payload!(CompactionAppliedPayload { summary: Option<String>, context_summary: Option<String>, compacted_count: Option<u64>, tokens_before: Option<u64>, tokens_after: Option<u64>, partial: bool, instruction: Option<String>, fallback: Option<bool> });
payload!(FileChangedPayload { turn_seq: u64, path: String, before_hash: Option<String>, after_hash: Option<String>, op: String });
payload!(TurnDiffPayload { turn_seq: u64, files: Vec<Value> });
payload!(RetryScheduledPayload { attempt: Option<u64>, at: Option<i64>, class: Option<String>, delay_ms: Option<u64>, step: Option<u64>, durable: Option<bool> });
payload!(GuardStoppedPayload {
    guard: String,
    reason: String
});
payload!(SkillActivatedPayload { skill_name: Option<String>, name: Option<String>, kind: Option<String>, body: Option<String> });
payload!(NotePayload { phase: Option<String>, error: Option<String>, error_class: Option<String>, turn_outcome: Option<String>, usage: Option<UsagePayload>, steps: Option<u64>, plan_mode: Option<bool>, permission_mode: Option<String>, cancel_requested: Option<bool>, compact_requested: Option<bool>, btw: Option<Value>, usage_anchor: Option<Value>, todo_reminder: Option<bool>, plan_entered: Option<bool>, plan_exited: Option<bool>, retries_exhausted: Option<bool>, error_detail: Option<Value> });
payload!(MemoryUpdatedPayload { action: Option<String>, record: Option<Value>, id: Option<String> });
payload!(HookDecisionPayload { event: Option<String>, target: Option<String>, matched: Option<u64>, outcomes: Vec<Value> });
payload!(InboxEnqueuedPayload { item_id: Option<String>, text: Option<String>, item: Option<Value> });
payload!(InboxDeliveredPayload { item_id: Option<String>, text: Option<String> });
payload!(SessionRenamedPayload { title: String });
payload!(BudgetReachedPayload { limit: Option<String>, spent: Option<Value>, reason: Option<String> });

/// Mapping of durable event kind → typed payload name in generated TS.
pub const EVENT_PAYLOAD_MAP: &[(&str, &str)] = &[
    ("prompt_submitted", "PromptSubmittedPayload"),
    ("assistant_delta", "AssistantDeltaPayload"),
    ("assistant_message", "AssistantMessagePayload"),
    ("tool_call", "ToolCallPayload"),
    ("tool_result", "ToolResultPayload"),
    ("approval_requested", "ApprovalRequestedPayload"),
    ("approval_decided", "ApprovalDecidedPayload"),
    ("todo_updated", "TodoUpdatedPayload"),
    ("goal_set", "GoalUpdatedPayload"),
    ("goal_updated", "GoalUpdatedPayload"),
    ("compaction_applied", "CompactionAppliedPayload"),
    ("file_changed", "FileChangedPayload"),
    ("turn_diff", "TurnDiffPayload"),
    ("retry_scheduled", "RetryScheduledPayload"),
    ("guard_stopped", "GuardStoppedPayload"),
    ("skill_activated", "SkillActivatedPayload"),
    ("note", "NotePayload"),
    ("memory_updated", "MemoryUpdatedPayload"),
    ("hook_decision", "HookDecisionPayload"),
    ("inbox_enqueued", "InboxEnqueuedPayload"),
    ("inbox_delivered", "InboxDeliveredPayload"),
    ("session_renamed", "SessionRenamedPayload"),
    ("budget_reached", "BudgetReachedPayload"),
];

/// Keep the serialization helpers used by the `payload!` macro in scope.
pub fn _serde_marker(_: &SdkEvent) {}
