---
title: Events
description: Durable event kinds recorded on the wire log and emitted by the SDK.
---

# Events

Every durable event is a JSON record on an agent's `wire.jsonl`:

```json
{
  "v": 1,
  "seq": 42,
  "session_id": "s-...",
  "agent_id": "main",
  "kind": "tool_result",
  "ts": 1798200000000,
  "payload": { "...": "..." },
  "prev": "<blake3 of previous record>",
  "hash": "<blake3 of this record>"
}
```

`v` is the wire version (currently `1`). Unknown event kinds are preserved on read, never dropped.
Records are hash-chained with BLAKE3 over canonical fields and `prev`.

## Kinds

| Group | Kinds |
| --- | --- |
| Session | `session_created`, `session_renamed`, `session_forked`, `session_undone`, `session_moved` |
| Prompt | `prompt_submitted`, `prompt_steered`, `steer_delivered` |
| Inbox | `inbox_enqueued`, `inbox_delivered` |
| Execution | `execution_claimed`, `execution_released` |
| Model & tools | `assistant_delta`, `assistant_message`, `tool_call`, `tool_result`, `approval_requested`, `approval_decided` |
| Context | `instructions_updated`, `reminder_injected`, `compaction_started`, `compaction_applied` (`source`: `auto`/`manual`/`overflow`/`new_context_window`), `compaction_completed`, `compaction_cancelled`, `retry_scheduled`, `budget_reached`, `note` |
| Planning | `todo_updated`, `goal_set`, `goal_updated` |
| Subagents | `agent_spawned`, `agent_completed`, `agent_failed` |
| Tasks | `task_created`, `task_updated`, `task_completed` |
| Swarm | `swarm_mode_enter`, `swarm_mode_exit`, `swarm_started`, `swarm_item`, `swarm_completed` |
| Cron & automation | `cron_created`, `cron_fired`, `cron_deleted`, `automation_created`, `automation_updated`, `automation_deleted`, `automation_outcome` |
| Memory & hooks | `memory_updated`, `hook_decision` |
| File history | `file_changed`, `turn_diff`, `file_restored` |

## Ephemeral events

Streaming deltas (`assistant_delta`), tool output updates (`tool_output`), child events
(`child_event`), step markers (`turn_step`), and auxiliary-call observer events
(`pre_auxiliary_call`, `post_auxiliary_call`) are emitted live to subscribers but are not written
to the durable log. The SDK marks them with `seq = 0`.

## SDK event shape

`SdkEvent` is the SDK projection of a record plus ephemeral events:

```ts
interface SdkEvent {
  seq: number;          // per-agent cursor (0 for ephemeral)
  kind: string;
  ts: number;
  session_id: string;
  agent_id: string;
  payload: unknown;
  hash?: string;
}
```

`EventFilter` filters by kind; `EventStream::after(seq, filter)` returns events with `seq > after`.

## Payload highlights

| Event | Payload |
| --- | --- |
| `prompt_submitted` | `{text, hidden?, synthetic?, source?, inbox_item_id?}` |
| `inbox_enqueued` | `{item_id, kind, text?, payload?, resume}` |
| `inbox_delivered` | `{item_id, kind, text?, visible_kind?, visible_seq?, control?, resume, via?}` |
| `execution_claimed` | `{claim_id, attempt?, recovery_of?}` |
| `execution_released` | `{claim_id, outcome (success/failure/interrupted/recovered/recovery_exhausted), attempts?}` |
| `assistant_message` | `{id, text, thinking, thinking_signature?, compaction_items?, usage, stop, partial, tool_calls[]}` |
| `tool_call` | `{assistant_message_id, calls: [{id, name, args}]}` |
| `tool_result` | `{assistant_message_id, call_id, name, output, is_error, truncated, cached, output_path?, metadata?, structured_output?}` |
| `approval_requested` | `{approval_id, tool_call_id, tool_name, action, args}` |
| `approval_decided` | `{approval_id, decision (allow/allow_session/deny), fingerprint}` |
| `hook_decision` | `{event, target, action, reason, matched, failed}` |
| `note` (usage anchor) | `{usage_anchor: {prompt_tokens, completion_tokens, content_fingerprint, message_count, ts} \| null}` |
| `note` (compaction cooldown) | `{compaction_cooldown: {until_ms, seconds, reason, provider_proven, error} \| null}` |
| `note` (session archive, 0025b) | `{archived: bool, archived_at: ms}` — latest marker wins (`SessionHandle::is_archived`) |
| `note` (question answer, 0025b) | `{question_answered: {tool_call_id, answers, dismissed}}` recorded when the daemon broker resolves a question |
| `memory_updated` | `{id, action, scope, trust, status}` |
| `file_changed` | `{turn_seq, path, before_hash?, after_hash?, op (added/modified/deleted)}` |
| `turn_diff` | `{turn_seq, files: [{path, before_hash?, after_hash?, op}]}` |
| `file_restored` | `{turn_seq, files: [{path, outcome (restored/deleted)}]}` |
| `budget_reached` | `{scope (session/agent), limit (tokens/turns/wall_clock), used, limit_value}` |
| `new_context_window_requested` | `{instruction?}` durable request from the `NewContextWindow` tool; the SDK runs the fresh-window compaction at turn end |
| `session_renamed` | `{title, source?: "auxiliary", aux_task?: "title"}` |
| `compaction_applied` | `{summary, context_summary, recent_context, source, instruction?, compacted_count, tokens_before, tokens_after, summary_model?, ...}` |
| `pre_auxiliary_call` (ephemeral) | `{aux_task, request_id, provider, model, base_url, route (pinned/auto), streaming, started_at, message_count, tool_count, max_tokens}` |
| `post_auxiliary_call` (ephemeral) | `{...pre fields, ended_at, duration_ms, error, error_type (provider_error/credential_pool_exhausted/stream_stalled), finish_reason, response_model, usage, assistant_content_chars, assistant_tool_call_count}` |
