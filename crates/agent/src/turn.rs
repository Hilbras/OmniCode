//! Turn loop: model step → tool batch → settle.

use std::sync::Arc;

use omnicode_providers::{Message, ModelCallFailure, Role, StopReason, Usage};
use omnicode_tools::registry::Registry;
use serde_json::json;

use crate::grant::{SkillGrant, visible_tool_specs};
use crate::guard::TurnGuards;
use crate::turn_emit::{emit_deltas, finish, push_assistant_message};
use crate::{
    AgentConfig, AgentEvent, TurnHooks, TurnOutcome, TurnResult, assistant_blocks,
    response_from_events,
};

/// Run one agent turn: call the model, execute tool calls, repeat until done.
/// `history` is mutated with the assistant + tool messages produced by the turn.
pub async fn run_turn<H: TurnHooks>(
    config: &AgentConfig,
    registry: Arc<Registry>,
    hooks: &H,
    history: &mut Vec<Message>,
    emits: &mut Vec<AgentEvent>,
) -> TurnResult {
    let mut events: Vec<AgentEvent> = Vec::new();
    let mut total_usage = Usage::default();
    let mut session_approved = config.session_approved.clone();
    let path_policy = crate::policy::policy_for(config);
    let mut steps = 0usize;
    let mut assistant_count = 0usize;
    let mut guards = TurnGuards::new(config.guards.clone());
    let mut turn_dedupe = omnicode_tools::dedupe::TurnDedupe::new();
    let mut grant: Option<SkillGrant> = None;
    // Deferred tools activated through `SelectTools` during this turn.
    let mut active_deferred: Vec<String> = Vec::new();
    let mut todos: Vec<omnicode_tools::builtins::todo::TodoItem> = config.todos.clone();
    let mut goal: Option<omnicode_tools::goal::GoalState> = config.goal.clone();
    let mut stop_state = crate::turn_hooks::StopState::default();

    // Live forwarding: every push goes through this closure-equivalent helper.
    macro_rules! push {
        ($ev:expr) => {{
            hooks.on_event(&$ev);
            events.push($ev);
        }};
    }
    macro_rules! finish_turn {
        ($outcome:expr) => {{
            return finish($outcome, events, total_usage, steps, emits, hooks);
        }};
    }
    // Per-turn hard budget: stop at the boundary instead of starting more work.
    macro_rules! budget_hit {
        ($limit:expr, $kind:expr, $used:expr) => {{
            let limit = $limit;
            push!(AgentEvent {
                kind: "budget_reached".into(),
                payload: json!({
                    "scope": limit.scope,
                    "limit": $kind,
                    "used": $used,
                    "limit_value": limit.limit_value,
                }),
            });
            finish_turn!(TurnOutcome::BudgetReached);
        }};
    }
    let turn_started = std::time::Instant::now();
    loop {
        if config.cancel.is_cancelled() {
            finish_turn!(TurnOutcome::Cancelled);
        }
        if let Some(limit) = config
            .budget
            .as_ref()
            .and_then(|budget| budget.wall_clock_ms.as_ref())
        {
            let elapsed_ms = turn_started.elapsed().as_millis() as u64;
            let used = limit.base.saturating_add(elapsed_ms);
            if used >= limit.limit_value {
                budget_hit!(limit, "wall_clock", used);
            }
        }
        // Mid-turn steers enter history at the next step boundary. Promoting
        // user input resets the step allowance once per drained batch.
        if let Some(inbox) = &config.steer {
            let messages = inbox.drain_messages();
            if !messages.is_empty() {
                let joined = messages
                    .iter()
                    .map(|m| m.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n\n");
                let ids: Vec<&str> = messages
                    .iter()
                    .filter_map(|m| m.item_id.as_deref())
                    .collect();
                steps = 0;
                history.push(Message::user(&joined));
                let mut payload = json!({ "text": joined });
                if !ids.is_empty() {
                    payload["inbox_item_ids"] = json!(ids);
                }
                let ev = AgentEvent {
                    kind: "steer_delivered".into(),
                    payload,
                };
                push!(ev);
            }
        }
        if steps >= config.max_steps {
            finish_turn!(TurnOutcome::MaxSteps);
        }
        let final_step = steps + 1 >= config.max_steps;
        steps += 1;
        let tools = visible_tool_specs(
            &registry,
            grant.as_ref(),
            &active_deferred,
            config.allowed_tools.as_deref(),
        );
        // Capture the effective registry for this model request: calls from the
        // response execute against the tools advertised in that request.
        let request_registry = Arc::new(registry.snapshot());
        push!(AgentEvent {
            kind: "turn_step".into(),
            payload: json!({ "step": steps }),
        });
        let mut retries_used: u32 = 0;
        let mut continuation_used = false;
        let mut continuation_rebuilt = false;
        let mut continuation_mark: Option<usize> = None;
        let response_assistant_id: String;
        let response = loop {
            let request =
                crate::turn_request::build_step_request(config, history, &tools, final_step);
            let stream_result = tokio::select! {
                biased;
                _ = config.cancel.cancelled() => {
                    finish_turn!(TurnOutcome::Cancelled);
                }
                result = hooks.model_call(request) => result,
            };
            let failure = match stream_result {
                Ok(stream) => {
                    let response = response_from_events(&stream);
                    total_usage.input_tokens += response.usage.input_tokens;
                    total_usage.output_tokens += response.usage.output_tokens;
                    total_usage.cache_read_tokens += response.usage.cache_read_tokens;
                    total_usage.cache_write_tokens += response.usage.cache_write_tokens;
                    emit_deltas(&stream, &mut events, hooks);
                    let blocks = assistant_blocks(&response);
                    history.push(Message {
                        role: Role::Assistant,
                        blocks,
                        origin: omnicode_providers::MessageOrigin::User,
                    });
                    assistant_count += 1;
                    response_assistant_id = push_assistant_message(
                        &mut events,
                        hooks,
                        &response,
                        steps,
                        assistant_count,
                        false,
                    );
                    if let Some(limit) = config
                        .budget
                        .as_ref()
                        .and_then(|budget| budget.tokens.as_ref())
                    {
                        let used = limit.base.saturating_add(total_usage.context_tokens());
                        if used >= limit.limit_value {
                            budget_hit!(limit, "tokens", used);
                        }
                    }
                    break response;
                }
                Err(raw) => ModelCallFailure::decode(&raw),
            };
            let class = failure.class;
            // A provider rejection of the synthetic continuation: one immediate
            // full-context rebuild (no scheduled retry / backoff).
            if continuation_used && !continuation_rebuilt && !class.retryable() {
                if let Some(mark) = continuation_mark.take() {
                    history.truncate(mark);
                }
                continuation_used = false;
                continuation_rebuilt = true;
                push!(AgentEvent {
                    kind: "note".into(),
                    payload: json!({
                        "phase": "model",
                        "error": failure.message,
                        "error_class": class.as_str(),
                        "rebuild": "full_context",
                    }),
                });
                continue;
            }
            if !class.retryable() {
                push!(AgentEvent {
                    kind: "note".into(),
                    payload: json!({
                        "error": failure.message,
                        "phase": "model",
                        "error_class": class.as_str(),
                    }),
                });
                finish_turn!(TurnOutcome::Failed);
            }
            if retries_used >= config.retry.max_retries {
                push!(AgentEvent {
                    kind: "note".into(),
                    payload: json!({
                        "error": failure.message,
                        "phase": "model",
                        "error_class": class.as_str(),
                        "retries_exhausted": true,
                    }),
                });
                finish_turn!(TurnOutcome::Failed);
            }
            let mut durable = false;
            if crate::retry::has_partial_output(&failure.partial) {
                let partial_stream = &failure.partial;
                let partial = response_from_events(partial_stream);
                total_usage.input_tokens += partial.usage.input_tokens;
                total_usage.output_tokens += partial.usage.output_tokens;
                total_usage.cache_read_tokens += partial.usage.cache_read_tokens;
                total_usage.cache_write_tokens += partial.usage.cache_write_tokens;
                emit_deltas(partial_stream, &mut events, hooks);
                let mark = history.len();
                if continuation_mark.is_none() {
                    continuation_mark = Some(mark);
                }
                let blocks = assistant_blocks(&partial);
                history.push(Message {
                    role: Role::Assistant,
                    blocks,
                    origin: omnicode_providers::MessageOrigin::User,
                });
                assistant_count += 1;
                let _ = push_assistant_message(
                    &mut events,
                    hooks,
                    &partial,
                    steps,
                    assistant_count,
                    true,
                );
                if !continuation_used {
                    history.push(Message::injected(crate::retry::CONTINUATION_TEXT));
                    push!(AgentEvent {
                        kind: "reminder_injected".into(),
                        payload: json!({
                            "source": "continuation",
                            "text": crate::retry::CONTINUATION_TEXT,
                        }),
                    });
                    continuation_used = true;
                }
                durable = true;
            }
            retries_used += 1;
            let delay_ms = config.retry.delay_ms(retries_used, failure.retry_after_ms);
            let at = crate::retry::now_ms().saturating_add(delay_ms as i64);
            push!(AgentEvent {
                kind: "retry_scheduled".into(),
                payload: crate::retry::retry_scheduled_payload(
                    retries_used,
                    at,
                    class,
                    delay_ms,
                    steps,
                    durable,
                ),
            });
            if delay_ms > 0 {
                tokio::select! {
                    biased;
                    _ = config.cancel.cancelled() => {
                        finish_turn!(TurnOutcome::Cancelled);
                    }
                    _ = tokio::time::sleep(crate::retry::sleep(delay_ms)) => {}
                }
            }
        };

        if response.stop == StopReason::ContentFilter {
            finish_turn!(TurnOutcome::ContentFilter);
        }
        let guard_outcome = guards.observe_response(&response, total_usage.output_tokens);
        if let Some((guard, reason)) = guard_outcome.stop {
            push!(AgentEvent {
                kind: "guard_stopped".into(),
                payload: json!({ "guard": guard, "reason": reason }),
            });
            finish_turn!(TurnOutcome::GuardStopped);
        }
        let tools_present = !response.tool_calls.is_empty();
        let mut guard_injected = false;
        let mut deferred_guards: Vec<(&'static str, String)> = Vec::new();
        for (source, text) in guard_outcome.injects {
            if tools_present {
                deferred_guards.push((source, text));
            } else {
                history.push(Message::injected(text.clone()));
                push!(AgentEvent {
                    kind: "reminder_injected".into(),
                    payload: json!({ "source": source, "text": text }),
                });
                guard_injected = true;
            }
        }
        if final_step && !response.tool_calls.is_empty() {
            // A provider ignored `tool_choice: none`; do not execute tools
            // past the step budget.
            finish_turn!(TurnOutcome::MaxSteps);
        }

        if response.tool_calls.is_empty() {
            // A pending steer or guard reminder keeps the turn running.
            if guard_injected || config.steer.as_ref().is_some_and(|s| s.has_pending()) {
                continue;
            }
            // External Stop hooks may block completion and append a continuation.
            if crate::turn_hooks::maybe_stop_continue(
                config,
                history,
                &mut events,
                hooks,
                &mut stop_state,
            )
            .await
            {
                continue;
            }
            let outcome = match response.stop {
                StopReason::MaxTokens => TurnOutcome::MaxTokens,
                _ => TurnOutcome::Completed,
            };
            return finish(outcome, events, total_usage, steps, emits, hooks);
        }

        // Execute tool calls in one conflict-aware, activation-segmented batch.
        let batch = crate::turn_batch::execute_tool_calls(
            config,
            &request_registry,
            hooks,
            &response.tool_calls,
            &mut grant,
            &mut active_deferred,
            &mut session_approved,
            &mut todos,
            &mut goal,
            &path_policy,
            &mut events,
            &response_assistant_id,
            &mut turn_dedupe,
        )
        .await;
        let result_blocks = batch.blocks;
        let stop_turn = batch.stop == crate::turn_batch::BatchStop::StoppedByTool;
        if batch.stop == crate::turn_batch::BatchStop::Cancelled {
            finish_turn!(TurnOutcome::Cancelled);
        }

        let had_progress = result_blocks.iter().any(|block| {
            matches!(
                block,
                omnicode_providers::Block::ToolResult {
                    is_error: false,
                    ..
                }
            )
        });
        guards.record_progress(had_progress);
        history.push(Message {
            role: Role::Tool,
            blocks: result_blocks,
            origin: omnicode_providers::MessageOrigin::User,
        });
        for (source, text) in deferred_guards.drain(..) {
            history.push(Message::injected(text.clone()));
            push!(AgentEvent {
                kind: "reminder_injected".into(),
                payload: json!({ "source": source, "text": text }),
            });
        }
        if stop_turn {
            finish_turn!(TurnOutcome::StoppedByTool);
        }
        if config.cancel.is_cancelled() {
            finish_turn!(TurnOutcome::Cancelled);
        }
    }
}
