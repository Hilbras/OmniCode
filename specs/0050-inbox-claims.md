# 0050 — Durable inbox, execution claims & crash recovery

Status: **0050a implemented 2026-12-29** — durable inbox and delivery modes
complete. **0050b planned** — execution coordinator, write-ahead claims,
recovery and the session log surface.

Behavior reference: opencode session inbox/exchange contract (rewritten, not
ported).

## Requirements

### 0050a — Durable inbox & delivery modes

- R1. Protocol events: `inbox_enqueued` and `inbox_delivered` are canonical
  `EventKind` variants in `KIND_NAMES` (`crates/protocol/src/event.rs`).
  Item kinds (`crates/protocol/src/inbox.rs`) are `user`, `synthetic`, `steer`,
  `queue`, `compaction_control`, `move_control` (`snake_case`), with
  `is_control()` for the two control kinds and `is_visible()` for the rest.
- R2. Rebuildable projection (`crates/kernel/src/index.rs`,
  `index_inbox.rs`): the SQLite index owns an `inbox` table keyed by
  `(session_id, item_id)` with `kind, text, payload, resume, seq, status,
  delivered_seq`. `insert_event` projects `inbox_enqueued` (pending row) and
  `inbox_delivered` (pending -> delivered, `delivered_seq = event.seq`), so
  `session rebuild-index` reconstructs pending and delivered rows from the
  wire logs. `delete_session` removes inbox rows for that session.
- R3. Admission (`SessionStore::inbox_admit`, `crates/session/src/inbox.rs`)
  happens before execution and appends `inbox_enqueued`:
  `{item_id, kind, text, payload, resume}`. Item ids match
  `[A-Za-z0-9._-]{1,128}` and are not `.`/`..`; visible kinds require
  non-empty text; the session must exist.
  - Idempotent by `(session, item_id, kind)`: an identical retry returns the
    original item with `duplicate = true`, `wake = false` and no new event
    (first wins).
  - Reusing an item id with a different kind or in another session returns
    the typed error `KernelError::InboxConflict { item_id, existing_session,
    existing_kind, requested_session, requested_kind }` (SDK code
    `inbox_conflict`).
  - `resume = false` records without waking (`wake = false`);
    `resume = true` wakes (`wake = true`).
- R4. Visibility: pending items are returned by `inbox_pending` in enqueue
  order and are never visible messages (`prompt_submitted` /
  `steer_delivered`); history reconstruction ignores pending rows.
- R5. Boundary delivery (`SessionStore::inbox_deliver`, pure selection in
  `select_delivery`):
  - `Step` (next safe step boundary): delivers steer-like items (`user`,
    `synthetic`, `steer`) in enqueue order, skips `queue` items, and stops
    before a control item. If the first pending item is a control, that
    control is delivered alone and ends the batch.
  - `Idle` (after the turn): delivers at most one `queue` item plus steer-like
    items that arrived, stopping before a second `queue` item or at a control
    boundary (a first control is delivered alone).
  - Visible delivery appends the visible event first, then `inbox_delivered`:
    `steer` -> `steer_delivered {text, inbox_item_id}`; `user`/`queue` ->
    `prompt_submitted {text, inbox_item_id}`; `synthetic` ->
    `prompt_submitted {text, synthetic: true, source: "inbox",
    inbox_item_id}`; marker `{item_id, kind, text, visible_kind, visible_seq,
    resume}`. The row becomes `delivered` with `delivered_seq = marker.seq`.
  - Control delivery appends only `inbox_delivered {item_id, kind, control,
    resume}`; it has no visible event and never enters the transcript.
  - `InboxDelivery::promotes_user_input()` is true for `user`/`queue`/`steer`
    batches (reset agent step allowance) and false for controls/synthetic.
- R6. External delivery: `SessionStore::inbox_mark_delivered(session, item_id)`
  consumes a pending row by appending `inbox_delivered` (`via: "external"`),
  returning `None` when the row is absent or already delivered.
- R7. Agent loop (`crates/agent/src/steer.rs`, `turn.rs`): `SteerInbox` carries
  an optional durable `item_id` (`push_item`, `drain_messages`), and the turn
  loop emits `steer_delivered {text, inbox_item_ids?}` for the drained batch.
  Promoting user input resets the agent step allowance once per drained steer
  batch (`steps = 0`), so a steer boundary grants a fresh step budget.
- R8. SDK (`crates/sdk/src/session_inbox.rs`, `runtime_hooks.rs`):
  `SessionHandle::steer` admits a durable `Steer` item before queueing and
  records `prompt_steered`; when the agent loop emits `steer_delivered` with
  `inbox_item_ids`, the hook consumes each row via `inbox_mark_delivered`.
  `SessionHandle` exposes `inbox_admit`, `inbox_pending`, `inbox_deliver` and
  re-exports the inbox types; emitted events follow wire order (visible then
  marker).
- Tests: `crates/session/tests/inbox.rs` (idempotency/conflicts, step/idle
  ordering, control boundaries, invisible-until-delivered, external delivery,
  rebuild, pure selection), `crates/sdk/tests/inbox.rs` (admission, conflict
  code, delivery events), `crates/sdk/tests/steer.rs` (durable steer consumed),
  `crates/agent/tests/steer_reset.rs` (step allowance reset),
  `crates/protocol/tests/protocol.rs` (inbox kind table).

### 0050b — Execution coordinator, claims, recovery & session log (planned)

- Coordinator keyed by session id; explicit resume joins active execution;
  repeated wakes coalesce into one follow-up drain; different sessions run
  concurrently; interrupt stops local execution without deleting pending input;
  `active()` is process-local only; doorbell/ring/poke coalescing.
- Write-ahead execution claim committed at busy-period start; released on
  success/failure/user interrupt; preserved on unclean death; startup resumes
  claimed sessions with a bounded recovery continuation; orphan tool calls
  reconciled at drain start; subagent recovery owned by its job. No
  exactly-once promise.
- Session durable log `events_after(seq, follow)`: verifies session, replays
  after an exclusive aggregate sequence, subscribes before replay, emits one
  sync marker at the watermark; live-only deltas excluded from replay.
