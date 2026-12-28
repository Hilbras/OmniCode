//! Tool-call batch execution with skill/SelectTools segmentation.
//!
//! The model's tool calls are admitted in order. A `Skill` or `SelectTools`
//! call is a boundary: pending earlier calls execute first, the activation
//! runs alone, its grant/deferred set is applied, and only then are later
//! calls admitted (old `SkillToolEnforcer`: a call outside the grant is
//! refused, even when emitted in the same assistant batch).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use omnicode_providers::{Block, ToolCallOut};
use omnicode_tools::builtins::todo::TodoItem;
use omnicode_tools::dedupe::TurnDedupe;
use omnicode_tools::path_policy::PathPolicy;
use omnicode_tools::registry::Registry;
use omnicode_tools::scheduler::Scheduler;
use omnicode_tools::{CallRequest, ToolContext, ToolMeta, ToolResult};
use serde_json::{Value, json};

use crate::grant::SkillGrant;
use crate::{AgentConfig, AgentEvent, TurnHooks, tool_result_block};

/// Why batch execution stopped early.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BatchStop {
    Continue,
    Cancelled,
    StoppedByTool,
}

/// Result of executing all tool calls for one model step.
pub(crate) struct BatchResult {
    pub blocks: Vec<Block>,
    pub stop: BatchStop,
}

pub(crate) enum Admit {
    Execute,
    Refused,
}

pub(crate) struct Batch<'a, H: TurnHooks> {
    pub(crate) config: &'a AgentConfig,
    pub(crate) registry: &'a Arc<Registry>,
    pub(crate) hooks: &'a H,
    pub(crate) scheduler: &'a Scheduler,
    pub(crate) grant: &'a mut Option<SkillGrant>,
    pub(crate) active_deferred: &'a mut Vec<String>,
    pub(crate) session_approved: &'a mut BTreeSet<String>,
    pub(crate) todos: &'a mut Vec<TodoItem>,
    pub(crate) goal: &'a mut Option<omnicode_tools::goal::GoalState>,
    pub(crate) path_policy: &'a Arc<PathPolicy>,
    pub(crate) events: &'a mut Vec<AgentEvent>,
    pub(crate) assistant_id: &'a str,
    pub(crate) dedupe: &'a mut TurnDedupe,
    pub(crate) blocks: Vec<Block>,
    pub(crate) stop_turn: bool,
    pub(crate) pending: Vec<CallRequest>,
}

/// Execute all tool calls for one assistant message.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute_tool_calls<H: TurnHooks>(
    config: &AgentConfig,
    registry: &Arc<Registry>,
    hooks: &H,
    calls: &[ToolCallOut],
    grant: &mut Option<SkillGrant>,
    active_deferred: &mut Vec<String>,
    session_approved: &mut BTreeSet<String>,
    todos: &mut Vec<TodoItem>,
    goal: &mut Option<omnicode_tools::goal::GoalState>,
    path_policy: &Arc<PathPolicy>,
    events: &mut Vec<AgentEvent>,
    assistant_message_id: &str,
    dedupe: &mut TurnDedupe,
) -> BatchResult {
    let scheduler = Scheduler::new();
    let mut batch = Batch {
        config,
        registry,
        hooks,
        scheduler: &scheduler,
        grant,
        active_deferred,
        session_approved,
        todos,
        goal,
        path_policy,
        events,
        assistant_id: assistant_message_id,
        dedupe,
        blocks: Vec::new(),
        stop_turn: false,
        pending: Vec::new(),
    };
    // Old AgentSwarmService veto runs before any other adjudication.
    if let Some(result) = batch.veto_agent_swarm_batch(calls) {
        return result;
    }
    for call in calls {
        if config.cancel.is_cancelled() {
            return BatchResult {
                blocks: batch.blocks,
                stop: BatchStop::Cancelled,
            };
        }
        let Some(meta) = registry.resolve(&call.name).map(|e| e.meta.clone()) else {
            let message = crate::turn_checks::missing_tool_message(config, &call.name);
            batch.refuse_with_hook(call, &message).await;
            continue;
        };
        let activation = meta.name == "Skill" || meta.name == "SelectTools";
        if activation {
            if let Err(stop) = batch.flush().await {
                return BatchResult {
                    blocks: batch.blocks,
                    stop,
                };
            }
            if let Err(stop) = batch.run_single(call, &meta).await {
                return BatchResult {
                    blocks: batch.blocks,
                    stop,
                };
            }
        } else {
            match batch.admit(call, &meta).await {
                Ok(Admit::Execute) => batch.pending.push(CallRequest {
                    call_id: call.id.clone(),
                    name: call.name.clone(),
                    args: call.args.clone(),
                }),
                Ok(Admit::Refused) => {}
                Err(stop) => {
                    return BatchResult {
                        blocks: batch.blocks,
                        stop,
                    };
                }
            }
        }
    }
    if let Err(stop) = batch.flush().await {
        return BatchResult {
            blocks: batch.blocks,
            stop,
        };
    }
    let stop = if batch.stop_turn {
        BatchStop::StoppedByTool
    } else {
        BatchStop::Continue
    };
    BatchResult {
        blocks: batch.stop_turn_blocks(),
        stop,
    }
}

impl<H: TurnHooks> Batch<'_, H> {
    fn stop_turn_blocks(&mut self) -> Vec<Block> {
        std::mem::take(&mut self.blocks)
    }

    fn context(&self) -> ToolContext {
        crate::turn_facts::context_facts(
            self.config,
            self.todos,
            self.goal.as_ref(),
            self.path_policy,
        )
    }

    /// Apply side-channel notes from a tool result: `todo_updated` and
    /// `goal_updated` notes replace the turn state and emit their durable
    /// events.
    fn apply_state_notes(&mut self, note: Option<&str>) {
        let Some(note) = note else { return };
        if let Some(todos) = crate::turn_facts::parse_todo_note(note) {
            *self.todos = todos.clone();
            self.push(crate::turn_facts::todo_event(&todos));
        }
        if let Some((goal, actor)) = crate::turn_facts::parse_goal_note(note) {
            self.push(crate::turn_facts::goal_event(
                goal.as_ref(),
                actor.as_deref(),
            ));
            *self.goal = goal;
        }
        if let Some(message) = crate::turn_facts::parse_notify_note(note) {
            self.push(AgentEvent {
                kind: "notify_user".into(),
                payload: json!({ "message": message }),
            });
        }
        if let Some(record) = crate::turn_facts::parse_record_note(note) {
            self.push(AgentEvent {
                kind: "record_saved".into(),
                payload: json!({ "record": record }),
            });
        }
        if let Some(instruction) = crate::turn_facts::parse_new_context_window_note(note) {
            self.push(AgentEvent {
                kind: "new_context_window_requested".into(),
                payload: json!({ "instruction": instruction }),
            });
        }
    }

    /// Execute the currently pending (non-activation) calls as one batch.
    async fn flush(&mut self) -> Result<(), BatchStop> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let pending = std::mem::take(&mut self.pending);
        let ctx = self.context();
        self.push(AgentEvent {
            kind: "tool_call".into(),
            payload: json!({
                "assistant_message_id": self.assistant_id,
                "calls": pending.iter().map(|c| json!({
                    "id": c.call_id, "name": c.name, "args": c.args
                })).collect::<Vec<_>>(),
            }),
        });
        let mut results: BTreeMap<String, ToolResult> = BTreeMap::new();
        let mut run_calls: Vec<CallRequest> = Vec::new();
        for call in &pending {
            let read_only = self
                .registry
                .resolve(&call.name)
                .is_some_and(|entry| entry.meta.read_only);
            if read_only && let Some(cached) = self.dedupe.get(&call.name, &call.args) {
                results.insert(call.call_id.clone(), cached);
                continue;
            }
            run_calls.push(call.clone());
        }
        if !run_calls.is_empty() {
            let outcomes = tokio::select! {
                biased;
                _ = self.config.cancel.cancelled() => return Err(BatchStop::Cancelled),
                outcomes = self.scheduler.run_batch(self.registry.clone(), run_calls.clone(), &ctx) => outcomes,
            };
            for outcome in &outcomes {
                let result = outcome.result.clone();
                if let Some(call) = run_calls.iter().find(|c| c.call_id == outcome.call_id) {
                    let read_only = self
                        .registry
                        .resolve(&call.name)
                        .is_some_and(|entry| entry.meta.read_only);
                    if read_only && !result.cached {
                        self.dedupe.insert(&call.name, &call.args, &result);
                    }
                }
                results.insert(outcome.call_id.clone(), result);
            }
        }
        for call in &pending {
            let result = results
                .remove(&call.call_id)
                .unwrap_or_else(|| ToolResult::err("call did not complete"));
            let result =
                crate::turn_output::apply_output_limit(self.registry, self.config, call, result);
            if result.stop_turn {
                self.stop_turn = true;
            }
            let call_out = ToolCallOut {
                id: call.call_id.clone(),
                name: call.name.clone(),
                args: call.args.clone(),
            };
            let mut payload = json!({
                "assistant_message_id": self.assistant_id,
                "call_id": call.call_id,
                "name": call.name,
                "output": result.content,
                "is_error": result.is_error,
                "truncated": result.truncated,
                "cached": result.cached,
                "output_path": result.spill.as_ref().map(|spill| spill.path.clone()),
            });
            if let Some(metadata) = &result.metadata {
                payload["metadata"] = metadata.clone();
            }
            if let Some(output) = &result.output {
                payload["structured_output"] = output.clone();
            }
            self.push(AgentEvent {
                kind: "tool_result".into(),
                payload,
            });
            if !result.cached {
                self.apply_state_notes(result.note.as_deref());
            }
            self.post_tool_use(&call_out, &result.content, result.is_error)
                .await;
            self.blocks.push(tool_result_block(
                &call_out,
                result.content,
                result.is_error,
            ));
        }
        Ok(())
    }

    /// Run one activation call (Skill / SelectTools) alone, then apply its
    /// effect to the turn's grant / deferred set.
    async fn run_single(&mut self, call: &ToolCallOut, meta: &ToolMeta) -> Result<(), BatchStop> {
        match self.admit(call, meta).await? {
            Admit::Refused => return Ok(()),
            Admit::Execute => {}
        }
        let ctx = self.context();
        self.push(AgentEvent {
            kind: "tool_call".into(),
            payload: json!({
                "assistant_message_id": self.assistant_id,
                "calls": [json!({ "id": call.id, "name": call.name, "args": call.args })],
            }),
        });
        let req = CallRequest {
            call_id: call.id.clone(),
            name: call.name.clone(),
            args: call.args.clone(),
        };
        let outcome = tokio::select! {
            biased;
            _ = self.config.cancel.cancelled() => return Err(BatchStop::Cancelled),
            outcome = self.scheduler.run_one(self.registry, &req, &ctx) => outcome,
        };
        if outcome.stop_turn {
            self.stop_turn = true;
        }
        self.push(AgentEvent {
            kind: "tool_result".into(),
            payload: json!({
                "assistant_message_id": self.assistant_id,
                "call_id": call.id,
                "name": meta.name,
                "output": outcome.content,
                "is_error": outcome.is_error,
                "truncated": outcome.truncated,
                "cached": false,
            }),
        });
        let mut activation: Option<Value> = None;
        if let Some(note) = &outcome.note
            && let Ok(parsed) = serde_json::from_str::<Value>(note)
            && parsed.get("kind").and_then(|v| v.as_str()) == Some("skill_activated")
        {
            activation = Some(parsed);
        }
        if meta.name == "SelectTools" && !outcome.is_error {
            let called = call
                .args
                .get("tools")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            for name in called {
                if !self.active_deferred.contains(&name) {
                    self.active_deferred.push(name);
                }
            }
        }
        if let Some(record) = activation {
            // An unrestricted skill still replaces the previous grant
            // (grants never outlive their activation).
            *self.grant = SkillGrant::from_activation(&record);
            self.push(AgentEvent {
                kind: "skill_activated".into(),
                payload: record,
            });
        }
        self.apply_state_notes(outcome.note.as_deref());
        self.post_tool_use(call, &outcome.content, outcome.is_error)
            .await;
        self.blocks
            .push(tool_result_block(call, outcome.content, outcome.is_error));
        Ok(())
    }
}
