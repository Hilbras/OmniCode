//! Call admission for the tool-call batch runner: deny rules, permission
//! policy, and interactive approval (kept out of `turn_batch.rs` for size).

use omnicode_hooks::HookDecision;
use omnicode_providers::ToolCallOut;
use omnicode_tools::{ToolAccesses, ToolMeta};
use serde_json::json;

use crate::policy::{Permission, action_fingerprint, decide_call};
use crate::shell::ShellVerdict;
use crate::turn_checks::deny_reason;
use crate::{AgentEvent, ApprovalOutcome, ApprovalPrompt};

use crate::turn_batch::{Admit, Batch, BatchResult, BatchStop};

impl<H: crate::TurnHooks> Batch<'_, H> {
    /// Run admission checks + policy + approval for one call.
    pub(crate) async fn admit(
        &mut self,
        call: &ToolCallOut,
        meta: &ToolMeta,
    ) -> Result<Admit, BatchStop> {
        if let Some(content) = deny_reason(
            self.registry,
            call,
            self.config,
            self.grant.as_ref(),
            self.active_deferred,
        ) {
            self.refuse_with_hook(call, &content).await;
            return Ok(Admit::Refused);
        }
        let accesses: ToolAccesses = self
            .registry
            .resolve(&meta.name)
            .map(|e| e.tool.accesses(&call.args))
            .unwrap_or_default();
        // `tool.use` policy statements are gate-only: a deny stops the call
        // before permission/approval; allow statements never grant permission.
        if let Some(content) = self
            .config
            .statement_policy
            .tool_use_denied(meta, &call.args, &accesses)
        {
            self.refuse_with_hook(call, &content).await;
            return Ok(Admit::Refused);
        }
        let mut decision = decide_call(
            &self.config.permission_mode,
            meta,
            &call.args,
            &accesses,
            self.session_approved,
            self.path_policy,
        );
        if decision.permission == Permission::Deny {
            let content = decision
                .reason
                .unwrap_or_else(|| format!("tool '{}' is denied by policy", meta.name));
            self.refuse_with_hook(call, &content).await;
            return Ok(Admit::Refused);
        }
        // Shell policy (old permission chain): the dangerous-command guard and
        // exec-policy verdict pass run before session approvals, so a session
        // approval can never exempt a dangerous command or a forbidden rule.
        let shell_command = (meta.name == "Bash")
            .then(|| call.args.get("command").and_then(|v| v.as_str()))
            .flatten()
            .map(str::to_string);
        if let (Some(command), Some(shell)) = (&shell_command, self.config.shell_policy.as_ref())
            && !command.trim().is_empty()
        {
            match shell.verdict(&self.config.permission_mode, command) {
                Some(ShellVerdict::Deny(content)) => {
                    self.refuse_with_hook(call, &content).await;
                    return Ok(Admit::Refused);
                }
                Some(ShellVerdict::Ask(reason)) => {
                    decision.permission = Permission::Ask;
                    decision.reason = Some(reason);
                }
                Some(ShellVerdict::Allow) => {
                    // An exec-policy allow rule relaxes the mode default Ask,
                    // but never a safety escalation (sensitive file / outside
                    // write) computed by decide_call.
                    if !decision.safety_ask {
                        decision.permission = Permission::Allow;
                        decision.reason = None;
                    }
                }
                None => {}
            }
            // The exec-policy prompt pass runs after session approvals: an
            // already-approved command is not asked about again.
            if decision.permission == Permission::Ask
                && !self
                    .session_approved
                    .contains(&action_fingerprint(&meta.name, &call.args))
                && let Some(ShellVerdict::Ask(reason)) = shell.prompt(command)
            {
                decision.reason = Some(reason);
            }
        }
        // Old swarm approval rule: AgentSwarm is auto-approved while swarm
        // mode is active (rules match tool name only; hard denies stay denies).
        if meta.name == "AgentSwarm"
            && self
                .config
                .swarm_mode
                .load(std::sync::atomic::Ordering::SeqCst)
            && decision.permission == Permission::Ask
        {
            decision.permission = Permission::Allow;
            decision.reason = None;
        }
        // External PreToolUse hooks run after static policy/shell denies (so an
        // approve can never override a deny) and before interactive approval.
        if let Some(hook_decision) = self.pre_tool_use(call, meta).await {
            match hook_decision {
                HookDecision::Block { reason } => {
                    self.refuse_with_hook(call, &reason).await;
                    return Ok(Admit::Refused);
                }
                HookDecision::Approve { .. } => {
                    if decision.permission == Permission::Ask {
                        decision.permission = Permission::Allow;
                        decision.reason = None;
                    }
                }
            }
        }
        if decision.permission == Permission::Ask {
            let mut action = crate::describe_call(&meta.name, &call.args);
            if let Some(reason) = &decision.reason {
                action = format!("{action} — {reason}");
            }
            let prompt = ApprovalPrompt {
                tool_call_id: call.id.clone(),
                tool_name: meta.name.clone(),
                action: action.clone(),
                args: call.args.clone(),
            };
            self.push(AgentEvent {
                kind: "approval_requested".into(),
                payload: json!({
                    "approval_id": call.id,
                    "tool_call_id": call.id,
                    "tool_name": meta.name,
                    "action": action,
                    "args": call.args,
                }),
            });
            self.permission_request(call, &action).await;
            let outcome = tokio::select! {
                biased;
                _ = self.config.cancel.cancelled() => return Err(BatchStop::Cancelled),
                outcome = self.hooks.approve(prompt) => outcome,
            };
            let allowed = outcome != ApprovalOutcome::Deny;
            let fingerprint = action_fingerprint(&meta.name, &call.args);
            if outcome == ApprovalOutcome::AllowSession {
                self.session_approved.insert(fingerprint.clone());
            }
            let decision_label = match outcome {
                ApprovalOutcome::Allow => "allow",
                ApprovalOutcome::AllowSession => "allow_session",
                ApprovalOutcome::Deny => "deny",
            };
            self.push(AgentEvent {
                kind: "approval_decided".into(),
                payload: json!({
                    "approval_id": call.id,
                    "decision": decision_label,
                    "fingerprint": fingerprint,
                }),
            });
            self.permission_result(
                call,
                &action,
                decision_label,
                (outcome == ApprovalOutcome::AllowSession).then_some("session"),
            )
            .await;
            if !allowed {
                let content = format!("tool '{}' was not approved", meta.name);
                self.refuse_with_hook(call, &content).await;
                return Ok(Admit::Refused);
            }
        }
        Ok(Admit::Execute)
    }
}

impl<H: crate::TurnHooks> Batch<'_, H> {
    /// Old AgentSwarmService `onBeforeExecuteTool` veto: refuse the whole
    /// response batch before permission/approval adjudication.
    pub(crate) fn veto_agent_swarm_batch(&mut self, calls: &[ToolCallOut]) -> Option<BatchResult> {
        let message = crate::turn_checks::agent_swarm_batch_violation(calls)?;
        for call in calls {
            self.refuse(call, &message);
        }
        Some(BatchResult {
            blocks: std::mem::take(&mut self.blocks),
            stop: BatchStop::Continue,
        })
    }
}

impl<H: crate::TurnHooks> Batch<'_, H> {
    pub(crate) fn push(&mut self, ev: AgentEvent) {
        self.hooks.on_event(&ev);
        self.events.push(ev);
    }

    pub(crate) fn refuse(&mut self, call: &ToolCallOut, content: &str) {
        self.blocks
            .push(crate::tool_result_block(call, content, true));
        self.push(AgentEvent {
            kind: "tool_result".into(),
            payload: json!({
                "assistant_message_id": self.assistant_id,
                "call_id": call.id, "name": call.name,
                "output": content, "is_error": true,
                "truncated": false, "cached": false,
            }),
        });
    }
}
