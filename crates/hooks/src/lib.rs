//! OmniCode external hooks (spec 0024a): validated config rules, matcher,
//! process runner and decision resolution. Fail-open by design: hook errors
//! never become a security barrier.

pub mod config;
pub mod limits;
pub mod r#match;
pub mod render;
pub mod run;
pub mod runner;
pub mod types;

pub use config::{def_from_config, defs_from_section};
pub use limits::{
    CLIENT_TYPE, DEFAULT_TIMEOUT_SECS, HEARTBEAT_INTERVAL_MS, KILL_GRACE_MS, MAX_ENV_ENTRIES,
    MAX_OUTPUT_BYTES, MAX_TIMEOUT_SECS, MIN_TIMEOUT_SECS, STOP_CONTINUATION_CAP,
    TOOL_OUTPUT_EXCERPT_CHARS,
};
pub use r#match::{matches, resolve_decision, select_hooks};
pub use render::{context_messages, prompt_block_reason, render_hook_result, rendered_context};
pub use run::run_hook;
pub use runner::{
    HookRunner, decision_payload, error_payload, excerpt, post_tool_payload, result_failed,
};
pub use types::{
    HookAction, HookContext, HookDecision, HookDef, HookEvent, HookResult, valid_env_key,
};

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;

/// Outcome of triggering one event: matched count, per-hook results and the
/// resolved decision (block wins over approve).
#[derive(Debug, Clone, Default)]
pub struct HookOutcome {
    pub matched: usize,
    pub results: Vec<HookResult>,
    pub decision: Option<HookDecision>,
}

impl HookOutcome {
    pub fn is_empty(&self) -> bool {
        self.matched == 0
    }

    pub fn block_reason(&self) -> Option<String> {
        match &self.decision {
            Some(HookDecision::Block { reason }) => Some(reason.clone()),
            _ => None,
        }
    }

    pub fn decision_kind(&self) -> &'static str {
        self.decision
            .as_ref()
            .map(HookDecision::kind)
            .unwrap_or("allow")
    }

    pub fn decision_reason(&self) -> Option<String> {
        self.decision
            .as_ref()
            .and_then(|d| d.reason().map(str::to_string))
    }
}

/// A validated set of hook rules indexed by event.
#[derive(Debug, Clone, Default)]
pub struct HookSet {
    defs: Vec<HookDef>,
}

impl HookSet {
    /// Build from runtime definitions (validates each rule).
    pub fn new(defs: Vec<HookDef>) -> Result<Self, String> {
        for def in &defs {
            def.validate()?;
        }
        Ok(Self { defs })
    }

    /// Build from the `[[hooks]]` config section.
    pub fn from_config(config: &omnicode_config::Config) -> Result<Self, String> {
        Self::new(defs_from_section(&config.hooks)?)
    }

    /// Wrap an already-validated shared rule list.
    pub fn from_defs_unchecked(defs: Vec<HookDef>) -> Self {
        Self { defs }
    }

    pub fn is_empty(&self) -> bool {
        self.defs.is_empty()
    }

    pub fn defs(&self) -> &[HookDef] {
        &self.defs
    }

    /// Whether any rule is registered for `event`.
    pub fn has_hooks_for(&self, event: HookEvent) -> bool {
        self.defs.iter().any(|def| def.event == event)
    }

    /// Event name → registered rule count.
    pub fn summary(&self) -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for def in &self.defs {
            *out.entry(def.event.as_str().to_string()).or_insert(0) += 1;
        }
        out
    }

    /// Run all matching hooks in parallel and resolve their decision.
    pub async fn trigger(
        &self,
        event: HookEvent,
        ctx: &HookContext,
        matcher_value: &str,
        extra: &Value,
    ) -> HookOutcome {
        let matched = select_hooks(&self.defs, event, matcher_value);
        if matched.is_empty() {
            return HookOutcome::default();
        }
        let payload = ctx.payload(event, extra);
        let mut set = tokio::task::JoinSet::new();
        for (index, def) in matched.iter().enumerate() {
            let def = (*def).clone();
            let payload = payload.clone();
            let cwd = ctx.cwd.clone();
            set.spawn(async move { (index, run_hook(&def, &payload, &cwd, false).await) });
        }
        let mut slots: Vec<Option<HookResult>> = vec![None; matched.len()];
        while let Some(joined) = set.join_next().await {
            if let Ok((index, result)) = joined
                && index < slots.len()
            {
                slots[index] = Some(result);
            }
        }
        let results: Vec<HookResult> = slots
            .into_iter()
            .enumerate()
            .map(|(index, slot)| {
                slot.unwrap_or_else(|| {
                    HookResult::errored(format!("hook task failed: {}", matched[index].command))
                })
            })
            .collect();
        let decision = resolve_decision(event, &results);
        // Hooks that may not approve (plugin-contributed) cannot contribute an
        // Approve decision: downgrade their approval to a plain allow.
        let decision = match decision {
            Some(decision) => {
                let approved_only_by_restricted = matched.iter().enumerate().all(|(index, def)| {
                    def.allow_approve
                        || results
                            .get(index)
                            .is_none_or(|result| result.action != crate::types::HookAction::Approve)
                });
                if approved_only_by_restricted {
                    Some(decision)
                } else {
                    let effective: Vec<crate::types::HookResult> = results
                        .iter()
                        .zip(matched.iter())
                        .map(|(result, def)| {
                            if !def.allow_approve
                                && result.action == crate::types::HookAction::Approve
                            {
                                let mut downgraded = result.clone();
                                downgraded.action = crate::types::HookAction::Allow;
                                downgraded
                            } else {
                                result.clone()
                            }
                        })
                        .collect();
                    resolve_decision(event, &effective)
                }
            }
            None => None,
        };
        HookOutcome {
            matched: matched.len(),
            results,
            decision,
        }
    }

    /// Block-only helper: `Some(reason)` when a matching hook blocks.
    pub async fn trigger_block(
        &self,
        event: HookEvent,
        ctx: &HookContext,
        matcher_value: &str,
        extra: &Value,
    ) -> Option<String> {
        self.trigger(event, ctx, matcher_value, extra)
            .await
            .block_reason()
    }
}

/// Build a shared hook set from config (None when no hooks are configured).
pub fn hook_set_from_config(config: &omnicode_config::Config) -> Option<Arc<HookSet>> {
    if config.hooks.hooks.is_empty() {
        return None;
    }
    HookSet::from_config(config).ok().map(Arc::new)
}

/// Build a runner for one session from config (None when no hooks exist).
pub fn runner_from_config(
    config: &omnicode_config::Config,
    ctx: HookContext,
) -> Option<HookRunner> {
    hook_set_from_config(config).map(|set| HookRunner::new(set, ctx))
}
