---
title: Agent loop
description: The turn state machine from prompt to settle.
---

# Agent loop

`crates/agent` implements the turn loop. One turn is:

```
prompt → model step → (tool batch → model step)* → final answer
```

## Entry point

`agent::run_turn(config, registry, hooks, history, emits)` runs until one of the terminal outcomes:

| Outcome | Meaning |
| --- | --- |
| `completed` | Model produced a final answer with no tool calls |
| `max_tokens` | Model hit its token limit |
| `content_filter` | Provider blocked the response |
| `max_steps` | Step budget reached |
| `guard_stopped` | A loop guard stopped the turn |
| `stopped_by_tool` | A tool requested stopping |
| `cancelled` | Caller cancelled |
| `failed` | Terminal model/config error |

## Configuration

`AgentConfig` carries model/provider/effort, cwd, permission mode, plan mode, hard-deny patterns,
todos, goal, tools allow/deny lists, retry policy, guards, shell policy, ports (memory, task, cron,
automation, subagent, swarm), hooks, and the request projector.

## Loop phases

1. **Cancellation and steering** — mid-turn steers enter the history at the next step boundary.
2. **Step budget** — `max_steps` caps the number of model steps.
3. **Request build** — history is normalized (message-shape invariants), tools are filtered by
   skill grant and deferred activation, and the request is sent (with retry taxonomy on failure).
4. **Streaming** — deltas are emitted live; the response is assembled into text, thinking and tool
   calls. Token usage is accumulated.
5. **Guards** — stall guard, repeat breaker, text-loop breaker and output cap observe the response.
6. **Tool batch** — calls are admitted in order with activation segmentation (`Skill`,
   `SelectTools`): static checks, permission policy, shell policy, hooks, approval; then
   conflict-aware parallel execution with read-only dedupe.
7. **Settle** — final answer, stop-hook continuation, pending steer/guard reminder, or loop again.

## Admission pipeline

For each tool call:

1. **Static admission** (`turn_checks`): unknown tool, allowlist, deferred gating, skill grant,
   plan-mode write guard.
2. **Permission policy** (`policy`): mode table, hard-deny, sensitive files, outside-workspace
   writes, session approvals — composed as an algebra (`Rules`/`Override`/`Fallback`) with
   case-aware path matching; `preview_call` mirrors `decide_call` without side effects.
3. **Shell policy**: dangerous-command guard and exec-policy verdict for `Bash`.
4. **PreToolUse hooks**: block refuses; approve turns `ask` into `allow`.
5. **Interactive approval**: event `approval_requested`, wait for handler, `approval_decided`.
6. **Execute**: scheduler runs the batch; read-only calls are cached per turn.
7. **Post hooks**: `PostToolUse` or `PostToolUseFailure`.

## Retry taxonomy

Model call failures are classified as retryable or terminal. Retryable errors schedule a retry
with exponential backoff and jitter, emit `retry_scheduled`, and handle partial output with a
continuation reminder. Non-retryable errors finish the turn with `failed`.

## Resilience

- **Retry** — configurable retries with backoff and jitter, partial-output continuation.
- **Repair** — message-shape normalization keeps role alternation and injection ordering valid.
- **Guard** — stall, repeat, text-loop and runaway limits prevent loops.
- **Steering** — `SteerInbox` injects user guidance at step boundaries.
- **Hooks** — Stop hooks can continue the turn (capped at 8 continuations).
- **Subagents** — child turns use the same loop with a filtered registry and inherited hooks.

## Events

Every phase emits events through `TurnHooks::on_event`. The SDK's `ProviderHooks` forwards
ephemeral streaming events live and appends durable events to the session log.
