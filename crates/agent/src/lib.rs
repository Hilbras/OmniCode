//! Agent turn state machine: prompt → model → tool calls → settle.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use omnicode_providers::{
    Block, Message, ModelRequest, ModelResponse, StreamEvent, ToolCallOut, ToolSpec, Usage,
};
use omnicode_tools::registry::Registry;
use serde_json::Value;

pub mod grant;
pub mod guard;
pub mod limits;
pub mod message_shape;
pub mod plan;
pub mod policy;
pub mod policy_algebra;
pub mod policy_statements;
pub mod repeat;
pub mod retry;
pub mod runaway;
pub mod shell;
pub mod stagnation;
pub mod stall;
pub mod steer;
pub mod text_loop;
pub use limits::GuardConfig;
pub use message_shape::{assert_message_shape, normalize_message_shape};
pub use policy::{
    CallDecision, Permission, action_fingerprint, decide_call, permission_for, preview_call,
};
pub use policy_algebra::{
    EXPLICIT_ACTIONS, EvaluateOptions, Policy, PolicyEffect, PolicyRule, evaluate, evaluate_all,
    ignores_case, wildcard_match,
};
pub use policy_statements::{
    ACTION_INTEGRATION_CONNECT, ACTION_INTEGRATION_USE, ACTION_MCP_USE, ACTION_PLUGIN_USE,
    ACTION_PROVIDER_USE, ACTION_SKILL_USE, ACTION_TOOL_USE, ACTION_WEBSEARCH_USE, BLOCKED_MESSAGE,
    POLICY_ACTIONS, PolicyStatement, StatementEffect, StatementPolicy, ToolUseRequest,
    integration_resource, tool_use_request,
};
pub use retry::RetryPolicy;
pub use shell::{ShellPolicy, ShellVerdict};
pub use steer::{SteerInbox, SteerMessage};
mod turn_admit;
mod turn_batch;
mod turn_checks;
mod turn_emit;
mod turn_facts;
mod turn_hooks;
mod turn_output;
mod turn_request;

/// Cooperative cancellation token shared between the UI and the running turn.
#[derive(Clone)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
    watch: Arc<tokio::sync::watch::Sender<bool>>,
    notify: Arc<tokio::sync::Notify>,
}

impl Default for CancelToken {
    fn default() -> Self {
        let (watch, _rx) = tokio::sync::watch::channel(false);
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
            watch: Arc::new(watch),
            notify: Arc::new(tokio::sync::Notify::new()),
        }
    }
}

impl std::fmt::Debug for CancelToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CancelToken")
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// Request cancellation; wakes anything awaiting [`CancelToken::cancelled`].
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        let _ = self.watch.send_replace(true);
        self.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// Handle tools await to abort an in-flight command.
    pub fn notify_handle(&self) -> Arc<tokio::sync::Notify> {
        self.notify.clone()
    }

    /// Whether two tokens share the same state (identity check for clearing
    /// only a finished turn's own token).
    pub fn same(&self, other: &CancelToken) -> bool {
        Arc::ptr_eq(&self.cancelled, &other.cancelled)
    }

    /// Resolves once cancellation has been requested (race-free).
    pub async fn cancelled(&self) {
        if self.is_cancelled() {
            return;
        }
        let mut rx = self.watch.subscribe();
        if *rx.borrow() {
            return;
        }
        let _ = rx.wait_for(|v| *v).await;
    }
}

/// Why the turn ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnOutcome {
    /// The model produced a final answer (no more tool calls).
    Completed,
    /// The model hit the token limit.
    MaxTokens,
    /// The provider blocked the response (content filter); partial output stays visible.
    ContentFilter,
    /// The loop hit its step cap.
    MaxSteps,
    /// A loop guard (repeat/text-loop/runaway) stopped the turn.
    GuardStopped,
    /// A tool requested stopping the turn.
    StoppedByTool,
    /// The caller cancelled.
    Cancelled,
    /// A terminal failure stopped the turn (auth/invalid request/model error).
    Failed,
    /// A configured token or wall-clock budget stopped the turn.
    BudgetReached,
}

impl TurnOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            TurnOutcome::Completed => "completed",
            TurnOutcome::MaxTokens => "max_tokens",
            TurnOutcome::ContentFilter => "content_filter",
            TurnOutcome::MaxSteps => "max_steps",
            TurnOutcome::GuardStopped => "guard_stopped",
            TurnOutcome::StoppedByTool => "stopped_by_tool",
            TurnOutcome::Cancelled => "cancelled",
            TurnOutcome::Failed => "failed",
            TurnOutcome::BudgetReached => "budget_reached",
        }
    }
}

/// One durable event emitted by the loop (kind + payload, SDK-ready).
#[derive(Debug, Clone, PartialEq)]
pub struct AgentEvent {
    pub kind: String,
    pub payload: Value,
}

/// Approval request raised for a tool call.
#[derive(Debug, Clone, PartialEq)]
pub struct ApprovalPrompt {
    pub tool_call_id: String,
    pub tool_name: String,
    pub action: String,
    pub args: Value,
}

/// What the approval handler answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalOutcome {
    Allow,
    AllowSession,
    Deny,
}

/// Async hooks the loop calls (model + approvals).
pub trait TurnHooks: Send + Sync {
    /// Run one model call; the returned events are the streamed response.
    fn model_call(
        &self,
        request: ModelRequest,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<StreamEvent>, String>> + Send + '_>,
    >;

    /// Decide a pending approval (default: deny, fail closed).
    fn approve(
        &self,
        prompt: ApprovalPrompt,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ApprovalOutcome> + Send + '_>> {
        let _ = prompt;
        Box::pin(async { ApprovalOutcome::Deny })
    }

    /// Called synchronously for every event as the loop emits it.
    fn on_event(&self, _event: &AgentEvent) {}

    /// True when `model_call` already forwarded streaming deltas live.
    fn streams_deltas_live(&self) -> bool {
        false
    }
}

mod config;
pub(crate) use config::describe_call;
pub use config::{AgentConfig, BudgetLimit, RequestProjector, TurnBudget};

/// Result of one turn.
#[derive(Debug, Clone)]
pub struct TurnResult {
    pub outcome: TurnOutcome,
    pub events: Vec<AgentEvent>,
    pub usage: Usage,
    pub steps: usize,
}

/// Tool definitions exposed to the model from a registry (name-sorted).
pub fn tool_specs(registry: &Registry) -> Vec<ToolSpec> {
    let specs: Vec<ToolSpec> = registry
        .list()
        .iter()
        .map(|e| ToolSpec {
            name: e.meta.name.clone(),
            description: e.meta.description.clone(),
            parameters: e.meta.parameters.clone(),
        })
        .collect();
    omnicode_providers::canonical_tool_specs(&specs)
}

/// Convert a model response into canonical assistant blocks.
pub fn assistant_blocks(response: &ModelResponse) -> Vec<Block> {
    let mut blocks = Vec::new();
    if !response.thinking.is_empty() {
        blocks.push(Block::Thinking {
            text: response.thinking.clone(),
            signature: response.thinking_signature.clone(),
        });
    }
    for item in &response.compaction_items {
        blocks.push(Block::Compaction {
            id: item.id.clone(),
            encrypted_content: item.encrypted_content.clone(),
        });
    }
    if !response.text.is_empty() {
        blocks.push(Block::Text {
            text: response.text.clone(),
        });
    }
    for call in &response.tool_calls {
        blocks.push(Block::ToolCall {
            id: call.id.clone(),
            name: call.name.clone(),
            args: call.args.clone(),
        });
    }
    blocks
}

/// Assemble a model response from stream events.
pub fn response_from_events(events: &[StreamEvent]) -> ModelResponse {
    omnicode_providers::adapter::assemble(events)
}

/// Build a model request from the canonical history.
pub fn build_request(
    config: &AgentConfig,
    history: &[Message],
    tools: &[ToolSpec],
) -> ModelRequest {
    let messages = normalize_message_shape(history);
    assert_message_shape(&messages);
    ModelRequest {
        model: config.model.clone(),
        messages,
        tools: omnicode_providers::canonical_tool_specs(tools),
        system: config.system.clone(),
        max_tokens: config.max_tokens,
        effort: config.effort.clone(),
        tool_choice: None,
    }
}

/// Build a `ToolResult` message block.
pub fn tool_result_block(call: &ToolCallOut, content: impl Into<String>, is_error: bool) -> Block {
    Block::ToolResult {
        call_id: call.id.clone(),
        name: call.name.clone(),
        content: content.into(),
        is_error,
    }
}

pub mod turn;
pub use turn::run_turn;
