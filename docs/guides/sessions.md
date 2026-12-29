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
| Search | `omnicode session search <query> [--limit N] [--offset N] [--session ID] [--project PATH] [--kind user\|assistant\|tool] [--since TIME] [--until TIME]` | — | `session.search_sessions(&SearchQuery)` / `harness.search_sessions(&SearchQuery)` / `sdk::search::search_store(&store, &query, limits)` |
| Rename | `omnicode session rename <id> <title>` | `/title <title>` | `session.rename(title)` |
| Fork | `omnicode session fork <id> [--at N]` | `/fork` | `harness.fork_session(id, at)` |
| Undo | `omnicode session undo <id>` | `/undo` | `session.undo()` |
| Export | `omnicode session export <id>` (JSON) / `session export-zip <id>` (ZIP) / `session export-debug <id>` (redacted debug ZIP) | — | `harness.export_session(id)` / `session.export_zip(&options)` / `harness.export_debug_zip(id, &options)` |
| Import | `omnicode session import <file>` (JSON) / `session import-zip <file>` | — | `harness.import_session(doc)` / `harness.import_session_zip(path, &options)` |
| Delete | — | `/sessions` → delete | `harness.delete_session(id)` / `session.delete()` |
| Rebuild index | `omnicode session rebuild-index` | — | `store.rebuild_index()` |

The TUI resumes a session with `--resume <id>`, `--resume` (bare, opens the picker), `--continue`
(most recent for the working directory), or `/sessions`.

## Event sourcing

Every turn records durable events on `sessions/<id>/agents/<agent>/wire.jsonl`:

- `session_created`, `session_renamed`, `session_forked`, `session_undone`
- `prompt_submitted`, `prompt_steered`, `steer_delivered`
- `inbox_enqueued`, `inbox_delivered`
- `execution_claimed`, `execution_released`
- `assistant_message`, `tool_call`, `tool_result`, `approval_requested`, `approval_decided`
- `reminder_injected`, `retry_scheduled`, `todo_updated`, `goal_set`, `goal_updated`
- `compaction_started`, `compaction_applied`, `compaction_completed`, `compaction_cancelled`
- `agent_spawned`, `agent_completed`, `agent_failed`
- `task_created`, `task_updated`, `task_completed`
- `swarm_mode_enter`, `swarm_mode_exit`, `swarm_started`, `swarm_item`, `swarm_completed`
- `cron_created`, `cron_fired`, `cron_deleted`
- `automation_created`, `automation_updated`, `automation_deleted`, `automation_outcome`
- `memory_updated`, `hook_decision`
- `file_changed`, `turn_diff`, `file_restored`
- `instructions_updated`, `session_moved`, `note`

Each record is hash-chained with BLAKE3 over its canonical fields and the previous hash. The SQLite
projection (with FTS5 when available) is derived and rebuildable from the logs; corruption is
repaired to the valid prefix rather than panicking.

## Export, transfer, apply and revert

- **ZIP export** — `export_archive` writes `manifest.json` (format
  `omnicode.session.archive/1`, kind, session metadata, entries with size and
  BLAKE3 digest, blob list), `meta.json`, `state.json`, each agent's raw
  `agents/<agent>/wire.jsonl`, plan files under `plans/` and
  `agents/<agent>/plans/`, `history/turns.jsonl` and session/global logs.
  `include_blobs` bundles the history snapshot blobs referenced by
  `history/turns.jsonl`; `include_global_log` adds `<home>/logs/omnicode.log`.
  Output is written to a temp file and renamed atomically.
- **Encrypted export** — pass a password (`ExportOptions.password`; CLI
  `--encrypt` reads `OMNICODE_EXPORT_PASSWORD`) to wrap the ZIP in an
  `OMNICODE-ENC1` envelope: Argon2id key derivation plus random salt/nonce and
  XChaCha20-Poly1305 ciphertext. Import requires the password (`PasswordRequired`
  / `WrongPassword` typed errors).
- **ZIP import** — `import_archive` verifies path safety, the manifest's exact
  entry set, sizes and BLAKE3 hashes, required `meta.json`/`state.json`/
  `agents/main/wire.jsonl`, and every agent wire log's session/agent ids,
  sequence and hash chain. Validated blobs are re-added to the CAS; session
  files are staged in a temp directory and swapped atomically (backup/restore on
  failure), preserving the archived metadata, event bytes and hashes. An
  existing session id is a typed `ImportConflictError` (`kind:
  "session_id"`) unless `force` replaces it. Debug archives are rejected on
  import.
- **Debug ZIP** — `export_debug_zip` adds `debug/config.toml` (sensitive keys
  and hook `env` values replaced with `<redacted>`, token-shaped secrets
  redacted in all string values), `debug/environment.json` (version/OS/arch and
  filtered `OMNICODE_*`/shell env summary with secret-like values redacted) and
  redacted `debug/logs/{session,global}.log`; raw logs are omitted.
- **Portable transfer** — `export_transfer(id, sanitize)` produces
  `omnicode.session.transfer/1` JSON carrying session metadata, main-agent
  messages, tool call/error counts and skill activation counts (plus project
  `work_dir`). `sanitize: true` recursively redacts sensitive JSON keys and
  token-shaped secrets. `import_transfer` creates a new session (or an explicit
  target id; id conflicts are typed unless `force` replaces).
  `apply_transfer`/`import-apply` merges into an existing session: identical
  same-seq events are skipped, differing same-seq content raises
  `MessageConflictError` (`<session>:<seq>`), other messages append, and an
  empty target `work_dir` is filled from the transfer project. CLI:
  `session transfer-export` and `session transfer-import [--apply]`.
- **Revert staging** — `session.revert(RevertRequest {turn?, files, force})`
  (CLI `session revert <id> [--turn N] [--no-files] [--force]`) computes a
  boundary from the last successful `ExitPlanMode`/plan-exit note (or the
  explicit turn), captures CAS snapshots of affected files, restores
  pre-images across all undone turns atomically after missing-snapshot/drift
  preflight (force overrides drift), deletes files created in the undone range,
  emits bounded `files_diff` from the recorded turn diffs, then appends
  `session_undone` markers and a `note {kind: "session_reverted"}`. With
  `files: false` only the durable undo markers are written.

## Usage, budgets and fresh context windows

- **Usage accounting** — `session.usage_report()` aggregates durable
  `assistant_message` and `agent_completed` usage (input, output, cache read
  and cache write) into session totals, per-agent totals, per-turn totals
  (`usage_totals()`, `turn_usage(turn)`) and an optional `cost_usd` when
  `[budgets.pricing]` is configured. `/usage` displays the same totals plus a
  `Budgets` section when limits/pricing exist.
- **Hard budgets** — `[budgets.session]` and `[budgets.agent]` accept
  `max_tokens`, `max_turns` and `max_wall_clock_seconds`; absent or `0` means
  unlimited. Before a prompt the SDK checks prior session and main-agent
  totals; if a limit is already reached it records a durable `budget_reached`
  event (`{scope, limit, used, limit_value}`) and returns without calling the
  model. Remaining allowances are passed into the turn loop, which stops before
  further model/tool work when the turn crosses a token or wall-clock bound
  (`turn_outcome: "budget_reached"`). Subagent runs inherit the bound.
- **Context budget report** — `GetContextRemaining` reports
  `context_tokens`, `context_window`, `remaining_tokens`, the system/messages/
  tools/measured breakdown, and `session_budget_*` / `agent_budget_*` lines
  from configured limits.
- **Fresh context window** — `NewContextWindow` requests a fresh context
  segment. It records a `new_context_window_requested` event (optional
  `instruction`); when the turn ends the SDK runs a full compaction with
  `source: "new_context_window"` (summary + live state reminder/todos/recovery
  footer), so the next request starts from that summary instead of the
  pre-switch messages. Compaction failures are recorded as a note and never
  fail the turn.

## Transcript search

Session transcript search is a rebuildable SQLite FTS5 projection over durable event text. Only
conversation text is indexed: user prompts (`prompt_submitted`, `steer_delivered`), assistant
message text (`assistant_message`; thinking is not indexed) and bounded tool outputs
(`tool_result`, first 8,000 chars). Notes, tool calls and deltas are not indexed. The legacy
`events_fts` table is migrated on open (dropped and reindexed from the projected `events` table),
and when FTS5 is unavailable the projection falls back to `LIKE`.

- **Query filters** — `session_id`, `agent_id`, `project` (exact session `work_dir`), `kind`
  (`user|assistant|tool`), inclusive `since_ms`/`until_ms`, `offset`, `limit` (default 20, max
  100). Time bounds accept ISO dates (`YYYY-MM-DD`, `YYYY-MM-DDTHH:MM:SSZ`) or unix
  seconds/milliseconds.
- **Results** — every hit carries a stable `message_id` (`<session_id>:<seq>`), role, event kind,
  timestamp, optional session title/work_dir and a snippet with `[[...]]` highlight markers around
  matched terms. `SearchPage` reports `{hits, total, has_more, complete, reason?, offset, limit,
  live_tail}`; an empty query returns an empty complete page.
- **Honest limits** — scans above 5,000 indexed documents run on a worker thread with its own
  SQLite connection; above 50,000 documents the page is returned `complete: false, reason:
  "scan_budget_exceeded"` with `total: null`, and an expired wall-clock budget reports
  `reason: "time_budget_exceeded"`.
- **Live tail** — `SessionHandle` search merges unindexed wire records above the indexed watermark
  for the open session (read-only) and reports `live_tail`; results are sorted and deduplicated by
  `message_id`.
- **Browse around** — `Index::around` and the `SearchSessions` tool's `around` argument (a
  `message_id`, or a numeric seq in the current session) return the messages surrounding that
  point with a `window` (default 3, max 20).
- **Optional LLM recall** — `SearchSessions` with `summarize: true` sends the query and bounded
  hit excerpts through the `[auxiliary.search_summary]` route via the observer-only auxiliary funnel
  (`pre_auxiliary_call`/`post_auxiliary_call`, no main-loop hooks). Hits are always returned;
  missing configuration or model failures surface as `summary_note` instead of failing the tool.
- **CLI & rebuild** — `omnicode session search` uses the same SDK/kernel layer and prints
  `session_id<TAB>seq<TAB>role<TAB>kind<TAB>snippet`; `omnicode session rebuild-index` clears and
  rebuilds the projection (including search documents) from all wire logs.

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

## File history and restore

Mutating file tools (`Write`, `Edit`, `ApplyPatch`) capture content-addressed pre-images in the
shared blob CAS before changing a file. At the end of the turn, snapshots are recorded in
`sessions/<id>/history/turns.jsonl` as `{turn_seq, files: [{path, before_hash?, after_hash?, op}]}`
with identical hashes deduplicated (files over 4 MiB are skipped). Each recorded turn emits
`file_changed` per file and one `turn_diff` summary; retention keeps the newest 50 turns by default
and prunes oldest first.

Restore requires `[experimental] file_restore = true` (or
`OMNICODE_EXPERIMENTAL_FILE_RESTORE=1`). `RestoreFile` (`turn?`, `paths?`, `force?`) and
`/restore [turn] [--force]` put files back to their pre-turn content and delete files created in the
turn. Restore refuses files that drifted after the turn unless `--force` is set, validates all
needed snapshots before writing, and returns typed errors for missing turns or snapshots.
`SessionHandle::history_turns`, `history_status`, `history_diff` and
`restore_files` expose the same store; `SessionHandle::export_with_history(true)` (or
`Harness::export_session_with_history`) includes history records and referenced blobs.

## Export format

`session export` produces a JSON document containing metadata and the event records. `session import`
restores it into the store. Fork copies the session up to an optional sequence number and records
`session_forked` on the new session. SDK exports can optionally include file-history records and
hex-encoded snapshot blobs under `history`.

## Execution coordinator, claims & recovery

Execution is coordinated per session in-process (keyed only by session id):

- **Join and concurrency** — starting a prompt acquires a coordinator lease; a
  second prompt for the same session joins (waits for) the active execution,
  while different sessions run concurrently. `session.wake()` is the doorbell:
  repeated wakes while one is pending coalesce into a single follow-up busy
  period (`Woke` / `Coalesced`). `active()` is only a process-local snapshot.
- **Interrupt** — `session.cancel()` / `session.interrupt()` cancels the active
  local execution token; pending inbox items are left intact.
- **Write-ahead claims** — a provider-backed turn commits `execution_claimed`
  before orphan reconciliation and `prompt_submitted`, and releases
  `execution_released {claim_id, outcome}` on `success`, `failure` or
  `interrupted`. A crash leaves the claim active in the wire log.
- **Startup recovery** — `harness.recover_claimed()` scans sessions for active
  claims, claims a bounded recovery attempt (`attempt = 1..3`; beyond the bound
  the claim is released as `recovery_exhausted`), fails orphan tool calls
  (`tool_result` with `orphan: true`), commits instruction deltas, delivers a
  durable synthetic continuation (`source: "recovery"`) through the inbox, and
  resumes the turn when a provider is configured. Recovery is not exactly-once:
  provider requests and ambiguous tool effects may repeat; orphan calls are
  never replayed. Subagent jobs own their child agents' recovery.

## Session log follow

`session.log_after(after, follow)` is the durable session log surface:

- `SessionStore::events_after(session, after)` verifies the session and returns
  durable events with `seq > after`, excluding live-only delta kinds.
- With `follow: true`, the subscriber is registered before replay is read, the
  snapshot contains the durable replay followed by one `log_sync` marker at the
  captured watermark (`{after, watermark, replay_count, following}`), and live
  forwarding delivers later durable events plus live-only deltas (`seq = 0`).
  Events already in replay are never duplicated. There is no finite history
  endpoint; page with `after`.

## Instruction deltas before delivery

Visible inbox delivery first commits instruction value deltas
(`instructions_updated`) and then writes the visible message before its
`inbox_delivered` marker: `instructions_updated? -> prompt_submitted|steer_delivered
-> inbox_delivered`.
