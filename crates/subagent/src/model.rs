//! Scriptable child-model seam used by the runner (production: SDK provider
//! hooks; tests: scripted responses without network).

use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;

use omnicode_agent::{AgentEvent, ApprovalOutcome, ApprovalPrompt, CancelToken};
use omnicode_providers::{ModelRequest, StreamEvent};

use crate::depth::ChildCredential;
use crate::pool::ModelBinding;

/// Per-child context handed to the host model/approval backend.
#[derive(Clone)]
pub struct ChildModelContext {
    pub agent_id: String,
    pub binding: ModelBinding,
    /// Child cancellation token; fires on timeout, parent cancel or stop.
    pub cancel: CancelToken,
    /// Parent session's approved action fingerprints (inherited).
    pub session_approved: BTreeSet<String>,
    /// Optional per-child credential lease from the host pool.
    pub credential: Option<ChildCredential>,
}

/// Host backend for one subagent run. Implementations stream one model call
/// and decide approvals; the runner owns isolation, tools and persistence.
pub trait ChildModel: Send + Sync {
    fn call(
        &self,
        ctx: &ChildModelContext,
        request: ModelRequest,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<StreamEvent>, String>> + Send + '_>>;

    /// Decide a tool approval not already covered by inherited approvals.
    fn approve(
        &self,
        _ctx: &ChildModelContext,
        _prompt: ApprovalPrompt,
    ) -> Pin<Box<dyn Future<Output = ApprovalOutcome> + Send + '_>> {
        Box::pin(async { ApprovalOutcome::Deny })
    }

    /// Observe child loop events (transient streaming/progress hooks).
    fn on_event(&self, _agent_id: &str, _event: &AgentEvent) {}

    /// True when `call` streams text/thinking deltas live through `on_event`
    /// instead of returning one aggregated delta after the step completes.
    fn streams_deltas_live(&self) -> bool {
        false
    }

    /// Resolved model metadata for a child binding (capabilities, limits).
    /// The default `None` keeps heuristic capability lookup for tests and
    /// simple host implementations.
    fn model_info(&self, _provider: &str, _model: &str) -> Option<omnicode_providers::ModelInfo> {
        None
    }
}
