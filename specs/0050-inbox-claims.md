# 0050 — Durable inbox, execution claims & crash recovery

Status: **0050a–0050b implemented 2026-12-29** — durable inbox/delivery modes,
execution coordinator, write-ahead claims, startup recovery and the session
log surface complete.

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

### 0050b — Execution coordinator, claims, recovery & session log

- R9. Protocol events: `execution_claimed` and `execution_released` are
  canonical `EventKind` variants in `KIND_NAMES` (`crates/protocol/src/event.rs`).
- R10. Session claims (`crates/session/src/claims.rs`): folded from the main
  agent log as the latest `execution_claimed` not superseded by another claim
  or closed by a matching `execution_released`.
  - `SessionStore::claim_execution(session, claim_id)` appends
    `execution_claimed {claim_id}` (attempt 0).
  - `release_execution(session, claim_id, outcome)` appends
    `execution_released {claim_id, outcome}` only when `claim_id` matches the
    active claim; otherwise returns `None`. Outcomes are pinned:
    `success`, `failure`, `interrupted`, `recovered`, `recovery_exhausted`.
  - `claim_recovery(session, replacement_id)` supersedes the active claim with
    `execution_claimed {claim_id, attempt: old+1, recovery_of: old}` up to
    `MAX_RECOVERY_ATTEMPTS = 3`; beyond the bound it releases the claim as
    `recovery_exhausted` (`RecoveryClaimOutcome::Exhausted`). With no active
    claim it returns `NoClaim`.
  - Claim ids match `[A-Za-z0-9._-]{1,128}` and are not `.`/`..`; missing
    sessions fail with `SessionNotFound`. Fork and import drop claim events so
    they never inherit an active claim. Child-agent logs are ignored here: a
    subagent job owns its child's recovery.
- R11. Execution coordinator (`crates/sdk/src/execution.rs`), process-local and
  keyed only by session id:
  - `begin(session)` joins any active execution for that session (condvar wait)
    and returns a lease with a fresh `CancelToken` and a `follow_up` flag
    consumed from the coalesced doorbell bit.
  - `wake(session)` returns `Woke` when idle with no pending wake, otherwise
    `Coalesced`; repeated wakes collapse into one pending bit that schedules
    one follow-up busy period (never concurrent execution for one session).
  - Different sessions hold leases concurrently.
  - `interrupt(session)` cancels the active lease token without deleting
    pending inbox input; returns false when nothing is active.
  - `active()`/`is_active()` are process-local snapshots only.
  - `ClaimGuard::{begin, adopt}` appends `execution_claimed` and releases on
    explicit outcome or drop (failure); forgetting/crashing preserves the
    claim. `SessionHandle::{wake,is_executing,interrupt,active_claim}` expose
    the same surface.
- R12. Prompt wiring (`crates/sdk/src/session.rs`, `runtime.rs`,
  `runtime_turn.rs`): `SessionHandle::prompt` acquires the coordinator lease
  (join semantics) and passes the lease token to provider turns; `cancel()`
  interrupts the coordinator token and the active cancel handle.
  `run_prompt` commits a write-ahead claim before orphan reconciliation and
  `prompt_submitted`, then `execute_prompt_turn` releases it with `success`
  (`Completed`), `interrupted` (`Cancelled`) or `failure` (other outcomes and
  error/drop paths). The record-only path (no provider configured) holds the
  lease without adding claim events.
- R13. Startup recovery (`crates/sdk/src/recovery.rs`,
  `Harness::recover_claimed`): scans sessions for active claims; bounded
  `claim_recovery` (attempts 1..3, `Exhausted` report after 3); reconciles
  orphan tool calls at drain start (`tool_result` with `orphan: true` and
  preserved `assistant_message_id`); admits a durable synthetic continuation
  item (`source: "recovery"`, `hidden` turn prompt) and delivers it at the
  idle boundary; runs the continuation turn when a provider is configured
  (releasing success/failure/interrupted through the adopted claim guard) or
  releases `recovered` when only recording the continuation. Recovery is
  explicitly **not** exactly-once: provider requests and ambiguous tool effects
  may repeat; orphan calls are never replayed.
- R14. Instruction-delta admission with inbox delivery
  (`crates/sdk/src/inbox_delivery.rs`): before a boundary delivery that selects
  visible items, `instruction_delta::sync_before_delivery` commits one
  `instructions_updated` baseline/delta; wire order is
  `instructions_updated? -> visible message -> inbox_delivered`.
  `SessionHandle::inbox_deliver` uses this path; `deliver_inbox` returns the
  instruction event plus the delivery.
- R15. Session durable log (`crates/session/src/log.rs`,
  `crates/sdk/src/session_log.rs`): `SessionStore::events_after(session, after)`
  verifies the session (`SessionNotFound` otherwise) and returns main-session
  records with `seq > after`, excluding live-only kinds (`assistant_delta`,
  `tool_output`, `tool_call_delta`, `turn_step`, `child_event`).
  `SessionHandle::log_after(after, follow)`: when `follow` is true the log
  subscriber is registered before replay is read; the snapshot returns durable
  replay plus exactly one `log_sync` marker at the captured watermark
  `{after, watermark, replay_count, following}`; live forwarding delivers
  durable events with `seq > watermark` and live-only events (`seq = 0`)
  without duplicating events already carried by replay; dropping the follower
  unsubscribes. There is no finite history endpoint; callers page with `after`.
- Tests: `crates/session/tests/claims_log.rs` (release matrix, bounded
  recovery claims, fork/import isolation, child-agent ownership, exclusive
  log cursor/live-only filter), `crates/sdk/tests/execution.rs` (wake
  coalescing, concurrent sessions/join, interrupt keeps pending input, claim
  release on success/failure/interrupt, orphan fail via recovery),
  `crates/sdk/tests/recovery.rs` (crash simulation reopen, continuation
  ordering, provider resume, exhausted bound), `crates/sdk/tests/session_log.rs`
  (follow sync marker/order/dedupe/unsubscribe), `crates/sdk/tests/inbox.rs`
  (instruction delta before visible delivery).
