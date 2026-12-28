---
title: Sessions
description: Session lifecycle, event log, replay, fork, undo, export and import.
---

# Sessions

A session is a durable, event-sourced conversation bound to a workspace directory. It owns one
append-only wire log per agent (`main` plus any subagents), cached metadata, and per-session state
for tasks, cron jobs, plans and approvals.

## Lifecycle

| Operation | CLI | TUI | SDK |
| --- | --- | --- | --- |
| Create | `omnicode session create --title "..."` | automatic on first message | `harness.create_session(title)` / `create_session_in(title, work_dir)` |
| List | `omnicode session list` | `/sessions` | `harness.list_sessions()` |
| Show | `omnicode session show <id>` | `/status` | `session.meta()` |
| Replay | `omnicode session replay <id> [--upto N]` | resume replays the transcript | `session.events()` / `session.events_after(seq, filter)` |
| Search | `omnicode session search <query> [--limit N]` | — | `store.index().search_events(...)` |
| Rename | `omnicode session rename <id> <title>` | `/title <title>` | `session.rename(title)` |
| Fork | `omnicode session fork <id> [--at N]` | `/fork` | `harness.fork_session(id, at)` |
| Undo | `omnicode session undo <id>` | `/undo` | `session.undo()` |
| Export | `omnicode session export <id>` | — | `harness.export_session(id)` |
| Import | `omnicode session import <file>` | — | `harness.import_session(doc)` |
| Delete | — | `/sessions` → delete | `harness.delete_session(id)` / `session.delete()` |
| Rebuild index | `omnicode session rebuild-index` | — | `store.rebuild_index()` |

The TUI resumes a session with `--resume <id>`, `--resume` (bare, opens the picker), `--continue`
(most recent for the working directory), or `/sessions`.

## Event sourcing

Every turn records durable events on `sessions/<id>/agents/<agent>/wire.jsonl`:

- `session_created`, `session_renamed`, `session_forked`, `session_undone`
- `prompt_submitted`, `prompt_steered`, `steer_delivered`
- `inbox_enqueued`, `inbox_delivered`
- `assistant_message`, `tool_call`, `tool_result`, `approval_requested`, `approval_decided`
- `reminder_injected`, `retry_scheduled`, `todo_updated`, `goal_set`, `goal_updated`
- `compaction_started`, `compaction_applied`, `compaction_completed`, `compaction_cancelled`
- `agent_spawned`, `agent_completed`, `agent_failed`
- `task_created`, `task_updated`, `task_completed`
- `swarm_mode_enter`, `swarm_mode_exit`, `swarm_started`, `swarm_item`, `swarm_completed`
- `cron_created`, `cron_fired`, `cron_deleted`
- `automation_created`, `automation_updated`, `automation_deleted`, `automation_outcome`
- `memory_updated`, `hook_decision`
- `instructions_updated`, `session_moved`, `note`

Each record is hash-chained with BLAKE3 over its canonical fields and the previous hash. The SQLite
projection (with FTS5 when available) is derived and rebuildable from the logs; corruption is
repaired to the valid prefix rather than panicking.

## Turn history

The model-facing history is rebuilt from durable events: user prompts, injected reminders, assistant
messages, grouped tool results, instruction updates and compaction summaries. Steering and queued
messages enter at step boundaries so the request order matches the recorded order.

## Durable inbox

Input can be admitted to a durable per-session inbox before execution:

- **Item kinds** — `user`, `synthetic`, `steer`, `queue`, `compaction_control`, `move_control`.
  Control kinds run as actions and never enter the transcript.
- **Admission** — `inbox_admit` appends `inbox_enqueued {item_id, kind, text, payload, resume}`.
  It is idempotent by `(session, item_id, kind)` (first wins; retries return the original item with
  no new event). Reusing an item id with a different kind or in another session is a typed
  `inbox_conflict` error. `resume = false` records without waking; `resume = true` wakes.
- **Visibility** — pending items are invisible to model history; only delivery inserts a visible
  message.
- **Delivery boundaries** — at a step boundary (`Step`), steer-like items (`user`, `synthetic`,
  `steer`) are delivered in enqueue order, `queue` items are skipped, and delivery stops before a
  control item (a leading control is delivered alone). At an idle boundary (`Idle`), at most one
  `queue` item is delivered plus steer-like items that arrived, stopping before a second queued item
  or a control boundary.
- **Atomic consumption** — a visible delivery appends the visible event first (`steer_delivered`
  for steers, `prompt_submitted` for user/queue/synthetic with `inbox_item_id`), then
  `inbox_delivered {item_id, kind, visible_kind, visible_seq}` which consumes the projected row.
  Control delivery appends only `inbox_delivered {item_id, kind, control}`.
- **Projection** — the SQLite `inbox` table is derived from the wire log and rebuilt by
  `session rebuild-index`. Steering through the SDK admits a durable `Steer` item and consumes it
  when the agent loop emits `steer_delivered`; a steer batch resets the agent step allowance once.

## Export format

`session export` produces a JSON document containing metadata and the event records. `session import`
restores it into the store. Fork copies the session up to an optional sequence number and records
`session_forked` on the new session.
