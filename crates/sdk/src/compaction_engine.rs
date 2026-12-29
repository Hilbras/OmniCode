//! Minimal pluggable `ContextEngine` seam (spec 0045b): the default engine
//! prunes old tool results before summary boundary selection and builds the
//! deterministic fallback summary. A future plugin engine can replace this
//! without changing the compaction lifecycle or durable event fence.

use omnicode_config::ResolvedCompactionConfig;
use omnicode_providers::Message;

use crate::compaction_prune::{PreparedCompaction, prepare_history};

/// Context-engine contract for one compaction run.
pub trait ContextEngine: Send + Sync {
    /// Engine name recorded in diagnostics/events.
    fn name(&self) -> &'static str {
        "default"
    }

    /// Prepare the history for summarization: deterministic pruning first,
    /// then protected boundaries. Must not mutate the input or emit events.
    fn prepare(
        &self,
        history: &[Message],
        config: &ResolvedCompactionConfig,
        aggressive: bool,
    ) -> PreparedCompaction;

    /// Deterministic fallback summary when model summary generation stalls or
    /// fails repeatedly. Must not call a model.
    fn fallback_summary(
        &self,
        history: &[Message],
        instruction: Option<&str>,
        reason: Option<&str>,
    ) -> String;
}

/// Default compressor engine.
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultContextEngine;

impl ContextEngine for DefaultContextEngine {
    fn prepare(
        &self,
        history: &[Message],
        config: &ResolvedCompactionConfig,
        aggressive: bool,
    ) -> PreparedCompaction {
        prepare_history(history, config, aggressive)
    }

    fn fallback_summary(
        &self,
        history: &[Message],
        instruction: Option<&str>,
        reason: Option<&str>,
    ) -> String {
        crate::compaction_fallback::fallback_summary(history, instruction, reason)
    }
}

/// Process-wide default engine.
pub fn default_engine() -> &'static dyn ContextEngine {
    static ENGINE: DefaultContextEngine = DefaultContextEngine;
    &ENGINE
}
