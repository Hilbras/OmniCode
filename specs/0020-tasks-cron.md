# Background tasks, cron and automation

Status: complete — 0020a W1-05 (tasks process/registry/tools/config) and 0020b W1-06 (notifications, WaitFor/steer, TUI `/tasks`, print background) implemented 2026-12-26; 0020c W1-07 (`crates/cron`: schedules, jitter/coalescing/stale, durable store + executions ledger, at-most-once tick, watchdog, tick lock, protocol cron events) and 0020d W1-08 (cron/automation tools, automation entity/store/leader lease/actions/retries, `[cron]`/`[automation]` config, SDK `cron_runtime` + deterministic run sessions, TUI `/tasks` schedule/automation section, protocol automation events) implemented 2026-12-28.
Old/reference (behavior only): `.tmp/plan/archive/05-tasks-cron.md`,
`docs/en/reference/tools.md` (Background tasks), `docs/en/configuration/config-files.md`
(`[background]`).

## Requirements

### 0020a — `crates/tasks`: records/store, process supervision, registry, task tools, Bash config

- R1. Durable task model: `TaskKind` (`process|agent|question`) and `TaskStatus`
  (`pending|running|completed|failed|killed|stopped|timed_out`, `is_terminal`); `TaskRecord
  { id, session, agent, kind, status, description, started_at, ended_at, exit_code,
  output_path, command, detached, owner_turn, error }` serialized JSON under
  `<session_dir>/tasks/<id>.json` (atomic tmp+rename) with a sibling `<id>.log`; `TaskStore`
  provides `new/save/load/list` (sorted by `started_at` then id, ignoring `.tmp`/non-json),
  `recover(now)` (non-terminal rows from a previous process become `failed`,
  `ended_at=now`, `error="interrupted (process restarted)"` and are saved back), and
  `remove`; malformed records are skipped on list.
- R2. `TaskManagerConfig { tasks_dir, session, agent, max_running_tasks, keep_alive_on_exit,
  term_grace_ms, clock, event_sink, owner_turn }` with builders; `TaskManager::open`
  creates the store, recovers records into the registry and continues `task-<n>` ids after
  the restored maximum; `TaskManager::shared` returns one process-wide manager per
  `tasks_dir` (so SDK turns reuse live tasks); `records(active_only, limit)`, `record(id)`,
  `active_count`, `mark_detached`, `cleanup_terminal`, `shutdown()` (stops running tasks
  unless `keep_alive_on_exit`).
- R3. Process supervision (`process.rs`): closed stdin, piped stdout/stderr, reader threads
  tee raw bytes to the task log and append text to per-stream previews capped to the newest
  `32 KiB` (UTF-8 boundary safe) while forwarding live `ToolUpdate`s; child in its own
  process group; termination is SIGTERM → `term_grace_ms` (default 5000) → SIGKILL on the
  whole group (no orphan grandchildren); terminal statuses `completed` (exit 0), `failed`
  (non-zero/signal), `stopped` (user/TaskStop), `timed_out`; optional `done_tx` snapshot and
  `on_update` callback; timeout watchers use the injectable `Clock` (`deadline_from`/
  `deadline_expired`, 10 ms poll) so tests advance a fake clock; `set_timeout` re-arms or
  disarms via a generation counter.
- R4. Registry (`registry.rs`, implements tools `TaskPort`): `start` enforces
  `max_running_tasks` (error `max_running_tasks limit reached (<max>); wait for a running
  task to finish`), records `command` (Bash `-c` command unwrapped), `output_path` default
  `<tasks_dir>/<id>.log`, `detached`, `owner_turn` (spec or config); `snapshot`, blocking
  `wait`, `stop`/`stop_with_reason`, `set_timeout`, `mark_detached`, `list`; `wait_for
  (timeout_ms, task_id)` waits for one task or any task running at call time and returns
  terminal snapshots on completion or still-running snapshots on timeout (timeout is never
  an error; no running tasks returns empty); `TaskSnapshot` carries record metadata
  (`kind, started_at, ended_at, output_path, command, owner_turn, detached`).
- R5. Events: task lifecycle emits through the configurable sink and is persisted by the
  SDK: `task_created {task_id, kind, status, description, output_path, command, detached}`,
  `task_updated {task_id, status, change, detached}` (detached/timeout transitions), and
  `task_completed {task_id, kind, status, exit_code, description, output_path, error}`;
  protocol `EventKind` adds `TaskCreated`, `TaskUpdated`, `TaskCompleted`.
- R6. Config `[background]` (`crates/config/src/background.rs`, incremental global/project
  merge, managed wholesale, unknown-field reject): `max_running_tasks` (default no cap),
  `keep_alive_on_exit` (default false), `bash_auto_background_on_timeout` (default true),
  `bash_task_timeout_s` (default 600; `0` none; print-mode unset defaults to none → resolved
  `bash_task_timeout_ms: Option<u64>`), `print_background_mode` (`exit|drain|steer`, default
  steer), `print_wait_ceiling_s` (default 2147483), `print_max_turns` (default 100000);
  env overrides `OMNICODE_BACKGROUND_MAX_RUNNING_TASKS`, `_BASH_TASK_TIMEOUT_S`,
  `_PRINT_BACKGROUND_MODE`, `_PRINT_WAIT_CEILING_S`, `_PRINT_MAX_TURNS`,
  `_KEEP_ALIVE_ON_EXIT` (invalid values ignored; env wins).
- R7. Bash integration: background default timeout comes from the `bash_bg_timeout_ms` fact
  (`null` = no timeout, absent = legacy 600 s), explicit `timeout`/`timeout_ms` always wins
  (fg default 60 s max 5 min; bg max 24 h), `disable_timeout` clears it; auto-backgrounding
  on foreground timeout uses the `bash_auto_background` fact (default true; env
  `OMNICODE_BASH_AUTO_BACKGROUND` still honored), re-arms the configured background default
  and calls `mark_detached` preserving the same task id; TaskSpecs carry `kind=process`,
  `detached`, `owner_turn` from the `turn_id` fact; sandbox/hard-deny/shell-policy and
  cancellation behavior remain unchanged.
- R8. Builtin task tools registered in `builtins::registry()`:
  - `TaskList` (`active_only` default true, `limit` 1..100 default 20; errors outside range)
    renders `active_background_tasks: N`/`background_tasks: N`, `No background tasks
    found.`, and `---`-separated records with `Wall time`, `task_id`, `description`, `kind`,
    `status`, `pid`, `exit_code`, `output_path`, `command`, `detached`, `owner_turn`;
    returns snapshots as structured output.
  - `TaskOutput` (`task_id` required; non-blocking) returns status + `retrieval_status`
    (`success` terminal / `not_ready` running), reads the newest 32 KiB of the log file (or
    falls back to captured stdout+stderr), marks truncation with `[Truncated. Full output:
    <path>]` and the Read paging hint, or the complete-output hint; `[output]` shows the
    preview or `[no output available]`; unknown task errors `Task not found: <id>`.
  - `TaskStop` (`task_id`, optional `reason` default `Stopped by TaskStop`) is safe on
    terminal tasks (`reason: Task already in terminal state` in both cases), stops via
    `stop_with_reason`, waits briefly for the final snapshot, and reports wall time/id/
    status/reason; approval-gated (`read_only=false`, `destructive=true`,
    `side_effect=external`).
  - `WaitFor` (`timeout` required integer seconds 1..90, optional `task_id`): no running
    tasks → immediate `wait_status: no_tasks`; unknown `task_id` errors; waits in a blocking
    worker while honoring cancellation (`wait_status: interrupted`); timeout returns
    `wait_status: timed_out` with `still_running` list (not an error); completion returns
    `wait_status: completed`, `[finished]` record and `[output]` preview (≤32 KiB); lists/
    outputs are machine-returned too.
  - `TaskList`/`TaskOutput`/`WaitFor` are read-only auto-allow (`side_effect=none`);
    `WaitFor` is not concurrent-safe. Without an injected TaskPort they fall back to the
    inline global manager.
- R9. SDK runtime wiring: `task_runtime::task_manager_for` opens the shared per-session
  manager at `<home>/sessions/<id>/tasks` with resolved background config and an event sink
  appending durable task events to the session handle; `AgentConfig.task_port` is injected
  every turn; `add_extra_facts` exposes `bash_auto_background`, `bash_bg_timeout_ms`
  (`null` for none) and `turn_id` (prompt count) to tool contexts. Builtin registry now
  advertises 32 tools (prompt-surface fixtures regenerated).

### 0020b — task notifications, WaitFor/steer, TUI `/tasks`, completion cards, print mode

- R10. Notification formatting (`crates/tasks/src/notify.rs`): `task_output_preview(snapshot,
  max_bytes)` reads the newest bytes of the task log (dropping a partial first line/UTF-8
  scalar) and falls back to captured stdout+stderr; `build_task_notification(snapshot)`
  renders a `<notification id="task-<id>-<status>" category="task" type="task_completed"
  source_kind="background_task" source_id="<id>">` block with Title `Background task
  <status>`, Severity (`warning` for failed/timed_out, else `info`), `task_id`, `status`,
  optional `exit_code`/`description`/`output_path`, and `[output]` tail preview (≤4096
  bytes) or `[no output available]`.
- R11. Delivery + dedupe: `TaskRecord.reported` (serde default false) tracks whether a
  terminal result was already returned to the model; `TaskPort` gains
  `mark_reported(task_id)` and `take_unreported_terminal()`. `WaitFor` marks every terminal
  task it completes; `TaskStop` marks the stopped/terminal task reported. SDK
  `task_runtime::deliver_task_notifications(handle, manager)` takes unreported terminal
  snapshots (atomically marking them reported), appends durable synthetic
  `prompt_submitted {text, synthetic:true, source:"task", task_id, status, output_path}`
  events (ignored by session title/last_prompt metadata, replayed as a user message for the
  next turn) and returns them; a second call delivers nothing. `run_prompt` delivers pending
  notifications before the prompt and newly terminal tasks after the turn outside print
  mode (events included in the turn); print mode leaves delivery to the print loop.
- R12. WaitFor/steer: `SteerInbox` carries a `Notify` fired on `push` (`notify_handle()`);
  `AgentConfig.steer` propagates into `ToolContext.steer_signal`; `WaitFor` runs its blocking
  wait in a worker and selects between cancellation, steer signal, and the task wait. A
  steer ends the wait early with a non-error result:
  `wait_status: interrupted`, `reason: steer`, a note that new input ended the wait and
  background tasks keep running (no tasks stopped; completion still notifies). Cancellation
  returns `wait_status: interrupted`, `reason: cancelled`.
- R13. Restore interruption: when `TaskManager::open` recovers non-terminal durable records
  as `failed`/interrupted (existing `TaskStore::recover`), it emits one `task_updated
  {task_id, status:"failed", change:"interrupted", error}` per recovered task through the
  event sink; recovered records remain in list/records/store.
- R14. TUI `/tasks` page (`pages/tasks.rs`, `pages/tasks_render.rs`, `agent_activity_viewer.rs`):
  loads durable records for the current session (`<home>/sessions/<id>/tasks`), filters to
  background/detached tasks, renders two-column `TASK BROWSER` with `filter=ALL|ACTIVE`,
  running/completed/interrupted/total counts, `Tasks [filter]` frame and `Detail` +
  `Preview Output` frames (description, command, agent, timing, exit code, reason, tail);
  ↑↓/j/k select, Enter/O opens output detail or the `Agent activity` viewer for agent tasks,
  `S` asks `Y/N` stop confirmation and stops via the shared manager (refresh + notice),
  `R` refreshes, `Tab` toggles filter, `Q/Esc` closes; empty state
  `No background tasks in this session. Tab = show all.`; full-screen takeover.
- R15. Task completion cards: `task_completed` durable events project into
  `TranscriptKind::Task(TaskCard { task_id, kind, status, description, exit_code,
  output_path, preview })` in both live projection and session replay (updating existing
  cards in place); preview is the tail (≤2048 bytes) of `output_path`; rendering shows a
  status bullet (`✓ completed`, `✗ failed/timed_out`, `■ stopped/killed`, `●` other),
  `task-id kind — status (exit code)`, description, `log:` path and up to 3 preview lines.
  Replay skips synthetic task `prompt_submitted` rows so only the card appears.
- R16. Ctrl+B backgrounds a running `!` shell command: TUI shell commands now start through
  the session `TaskManager` (`TaskSpec` Process `/bin/bash -c`, detached=false, live
  `ShellMsg::Output` callback), tick polls terminal snapshots to emit `ShellOutput`; Ctrl+B
  calls `mark_detached` on the task, clears `active_shell`, hides activity, posts
  `Backgrounded <task-id>. Use /tasks to view output or stop it.` and drains one queued
  message; the task keeps running/durably recorded.
- R17. Print-mode background: `HarnessOptions.print_mode` (false for TUI, true for
  `omnicode prompt`) selects print defaults (`bash_bg_timeout_ms` none, subagent timeout
  default none). The CLI prompt loop resolves `[background]` with print defaults and after
  the main turn: `exit` ends immediately; `drain` waits for active tasks up to
  `print_wait_ceiling_ms` without new turns; `steer` takes completed unreported tasks and
  runs follow-up `handle.prompt(notification text)` turns until no pending tasks or
  `print_max_turns`/ceiling is reached; finally `shutdown()` stops leftovers unless
  `keep_alive_on_exit`. Existing `--session` global resume alias is normalized to `--resume`
  before subcommands (`cli_args`) so `prompt --session` does not conflict in clap.
- R18. Print-mode config matrix: `[background] print_background_mode` parses exit/drain/
  steer (env override, invalid ignored), wait ceiling/max turns positive defaults; tests
  cover defaults and explicit modes.

### 0020c — `crates/cron`: schedules, jitter, store, at-most-once tick service

- R19. Schedule parsing (`expr.rs`, `phrase.rs`, `schedule.rs`, `human.rs`): 5-field cron
  (`M H DoM Mon DoW`, local system tz by default or IANA `timezone` pin) supporting
  ranges/lists/steps, month/day names, Sunday `0|7`, and standard DOM/DOW OR semantics;
  duration (`30m`, `1h30m`, `2 days`, `45s`); every-phrase (`every minute|hour`, `every N
  minutes/hours/days/weeks`, `every day|weekday|<weekday> [at] <time>` with `9am`, `9:30pm`,
  `09:00`, `midnight`, `noon`); ISO one-shot (absolute `Z`/offset, date-only, naive datetime
  interpreted in the pin). `parse_cron`/`parse_schedule`/`ParsedSchedule
  {Cron,Duration,OneShot}` expose `raw`, `timezone`, `next_ideal_after(from, anchor)`
  (strictly after; duration anchored at creation), `period_ms_from`, `human_schedule
  (recurring)` with old `cronToHuman` copy and `once at <local iso>`; `next_after_in_tz`
  iterates civil minutes with jiff compatible DST resolution (spring gaps shift forward,
  fall folds pick the earlier offset), bounded to ~5 years; invalid tz/expressions are typed
  `CronError`s.
- R20. Jitter, catch-up, coalescing and stale (`jitter.rs`, `service_due.rs`): deterministic
  id-hash recurring jitter in `[0, min(10% period, 15 min))`; one-shot jitter forward ≤90 s
  only for local `:00`/`:30`; `no_jitter` disables both. Catch-up window is half the period
  clamped 120 s..2 h, or `grace_minutes` (`0` = never, hard limit), or fixed 120 s for
  one-shots. Lateness within the window is ordinary ticker slack and fires even when
  `catch_up_missed=false`; beyond the window recurring catch-up fires once with
  `coalesced_count` counting every due slot ≤ now (capped 10 000) unless `catch_up_missed`
  is off or an explicit `grace_minutes` elapsed, in which case it skips with a logged
  `SkipRecord` reason and fast-forwards; one-shots beyond 120 s skip/delete unless the job
  explicitly sets `catch_up_missed: true`; stale recurring jobs (>7 days since creation unless
  `no_stale`) fire one final time with `stale=true` and auto-delete.
- R21. Durable store, limits and lock (`store.rs`, `limits.rs`): per-session
  `<home>/sessions/<id>/cron.json` (`version`, `next_seq`, `jobs[]`; `CronJob { id, schedule,
  timezone, prompt, created_at, recurring, next_run_at, pending_slot, grace_minutes,
  catch_up_missed, last_fired_at }`), atomic `cron.json.tmp`+rename save, missing file = default
  document, unknown fields ignored, malformed JSON = typed error, sorted-by-next-run list,
  deterministic 8-hex BLAKE3 job ids with collision counter; max 50 jobs/session, prompt
  non-empty ≤8 KiB, typed `Disabled`/`NotFound`/`Invalid*` errors. `TickLock::acquire` creates
  `<home>/cron/.tick.lock` exclusively (owner/pid/time), returns `Locked(holder)` while held,
  removes on drop and reclaims a lock whose recorded PID is dead. `CronConfig` defaults and env
  overrides (`OMNICODE_DISABLE_CRON`, `OMNICODE_CRON_TIMEOUT` seconds `0`=unlimited,
  `OMNICODE_CRON_GRACE_MINUTES`, `OMNICODE_CRON_CATCH_UP_MISSED`, `OMNICODE_CRON_NO_JITTER`,
  `OMNICODE_CRON_NO_STALE`, `OMNICODE_CRON_TIMEZONE`; invalid/blank values ignored); disabled
  service refuses `add_job` and ticks empty; headless tick refuses before locking.
- R22. Executions ledger, at-most-once and watchdog (`occurrences.rs`, `service_tick.rs`,
  `service_finalize.rs`): `<home>/sessions/<id>/cron-executions.json` ledger keyed by `(job_id,
  scheduled_instant)` with `OccurrenceStatus::{Claimed,Fired,Failed,TimedOut}`; claim is
  write-ahead and an existing `Claimed` row is never reclaimed (returns `Held`; terminal rows
  return `AlreadyTerminal`). Tick order: expire watchdog orphans -> recover pending slots ->
  process due jobs. A due job advances `next_run_at` AND stamps `pending_slot` in one save
  BEFORE claiming/dispatching; a pending slot with no ledger claim (crash before claim) is
  restored once through the ordinary late/catch-up/stale policy; a pending slot with an
  existing claim is never replayed and is converged to `TimedOut` by the watchdog, clearing
  pending (and deleting timed-out one-shots); terminal pending rows clear pending (deleting a
  finished one-shot/stale job), repeated slots are blocked with a skip record, and dispatch
  errors mark `Failed` terminal with no retry for that slot. Claim TTL =
  `max(inactivity, 300 s) × 3 + 60 s`; heartbeat extends activity and the lease by the same TTL
  length; inactivity watchdog defaults to 600 s idle (`0` unlimited), script hard timeout
  3600 s; expired claims become `TimedOut` and report `watchdog_expired`.
- R23. Service, events and injection (`service.rs`, `protocol::event`): `CronService` binds
  home/session/config/injectable `Clock`/owner/dispatcher (`Fn(CronFire) -> Result<(),
  String>`) and event sink, exposing `add_job`, `list_jobs`, `get_job`, `delete_job`,
  `next_fire_at`/`next_fire_for`, `heartbeat`, `expire_watchdog`, `tick` and accessors. Emits
  `cron_created {job_id, schedule, recurring, next_fire_at, job}`, `cron_fired {origin,
  prompt, job_id, scheduled_instant, envelope}`, `cron_deleted {job_id, reason}` and the
  protocol `EventKind` adds `CronCreated`/`CronFired`/`CronDeleted`. Each `CronFire` targets
  its own session `cron-<job_id>` (owner session kept separately for audit), has
  `skip_memory=true`, camelCase `CronOrigin {kind:"cron", jobId, cron, recurring,
  coalescedCount, stale}`, and the old XML envelope `<cron-fire jobId="..." ...><prompt>...
  </prompt></cron-fire>` with escaped attributes.

### 0020d — Cron tools, automation entities/actions/leases and `/tasks` schedule section

- R24. Cron tools (`crates/tools/src/builtins/cron.rs` + `cron_copy.rs`): `CronCreate`
  (`cron` string normalized whitespace, `prompt` non-empty ≤8 KiB UTF-8, `recurring` default
  true; output `id: <8hex>`, `cron`, `humanSchedule`, `recurring`, `nextFireAt` local ISO with
  numeric offset or `null`; structured output mirrors those camelCase fields), `CronList`
  (`cron_jobs: N`, empty `No cron jobs scheduled.`, records `id/cron/humanSchedule/prompt`
  JSON-encoded 200-byte UTF-8-safe preview with `…(truncated)`/`nextFireAt/recurring/ageDays`
  2 decimals/`stale`, separated by `---`), `CronDelete` (`id` 8 hex validated before mutation;
  `Deleted cron job <id>.`; missing `No cron job with id <id>.`). Create/Delete are approval-
  gated (`SideEffect::External`; Delete destructive), List is read-only auto-allow, all
  blocked to subagents; Create and Delete are blocked in plan mode. Host port `CronPort`
  exposes typed `CronJobView`/`CronCreateRequest` create/list/delete/now_ms; SDK adapter maps
  disabled (`Cron scheduling is disabled (OMNICODE_DISABLE_CRON=1).`), cap (`Cron job cap
  reached (max 50 per session).`), prompt overflow, invalid cron (`Invalid cron expression:
  …`), no-fire (`Cron expression "…" has no fire within 5 years; refusing to schedule.`) and
  >350-day one-shot refusal copy; cron events are appended durably by the service sink.
- R25. Automation entity/config/store (`crates/cron/src/{automation.rs,automation_parse.rs,
  automation_store.rs}` + `crates/config/src/{cron.rs,automation.rs}`): `[cron]` section
  (`disabled`, `timeout_s`/alias `timeout`, `grace_minutes`, `catch_up_missed`, `no_jitter`,
  `no_stale`, `timezone`) and `[automation]` section (`enabled`, `timezone`,
  `max_parallel_jobs`) with env overrides (`OMNICODE_DISABLE_CRON`, `OMNICODE_CRON_TIMEOUT`,
  `_GRACE_MINUTES`, `_CATCH_UP_MISSED`, `_NO_JITTER`, `_NO_STALE`, `_TIMEZONE`,
  `OMNICODE_AUTOMATIONS_ENABLED`, `OMNICODE_CRON_MAX_PARALLEL_JOBS`; invalid values ignored)
  and incremental layer merge + managed wholesale. Durable `<home>/cron/automations.json`
  (atomic tmp+rename, version/next_seq, missing default, unknown fields ignored, malformed
  JSON typed error). Entity `aut_<8hex>`: name (non-empty ≤200 chars), `author_session_id`/
  `author_agent`, directory, trigger (`at` with instant/wall-clock-in-tz/`in <duration>` via
  jiff-safe schedule parsing, `every` duration, `cron` + optional tz with DST-safe next,
  `event` server/event/args subset matching), action (`prompt` with optional `to {session}` or
  `{subagent, model}` and model `provider/model[#variant]` validation, `shell` fixed command,
  `code` retained as typed `ActionUnavailable` until CodeMode W5-08), timezone pin,
  expires/timeout resolution, status `active|paused|done`, `next_due_at`, `retry_at`,
  attempts/run_count, last run/outcome/output, JSON state, timestamps. Outcomes
  `fired|late|skipped|disabled|failed|expired`. Author matching: mutations require the
  creating session/agent when a viewer context is supplied. `run_session_id(id, run)` =
  `ses_<aut>_<run>`.
- R26. Automation service, actions and leader lease (`automation_service.rs`,
  `automation_run.rs`, `automation_crud.rs`, `automation_shell.rs`, `leases.rs`): CRUD
  (`create/list/get/pause/resume/delete`) validates actions/timezones/triggers and emits
  `automation_created`, `automation_updated {change: paused|resumed}`, `automation_deleted`,
  `automation_outcome {automation_id, run, outcome, action, session_id, output, error,
  next_due_at}` (protocol `EventKind` adds `AutomationCreated/Updated/Deleted/Outcome`).
  `AutomationService::tick` requires the per-home leader lease
  (`<home>/cron/.leader.lease`, JSON record owner/host/pid/acquired/expires; exclusive
  create_new acquisition, same-owner renew preserves acquired_at, live other owner → report
  `leader_held` and no runs, expired/corrupt takeover, drop releases only when still owner),
  dispatches at most `max_parallel_jobs` due runs (default 4), expires past-due automations
  as `done`/`expired`, and settles runs: success increments run_count, stores bounded output,
  advances `next_due` (`at` → done, `every` skips missed slots keeping phase, `cron` next
  after now, `event` stays active) and marks `late` past 60 s; failures record attempts and
  retry after 30 s up to 3 attempts keeping the same run number/session, then settle and
  advance; `event` triggers run once per matching event with `prompt` data wrapped in an
  untrusted `External server/event event` JSON fence (`event_prompt_text`). Prompt actions
  call the `AutomationHost` seam with target session or deterministic run session/subagent/
  model; shell actions run `/bin/bash -c` in the fixed directory with closed stdin, bounded
  combined output (32 KiB) and optional timeout, non-zero exits failing; code returns typed
  unavailable. Disabled service refuses create and ticks empty.
- R27. SDK runtime, tools and TUI (`crates/sdk/src/{cron_runtime.rs,
  cron_runtime_automation.rs,runtime.rs,session.rs}`, `crates/tools/src/builtins/
  {automation.rs,automation_control.rs,mod.rs}`, `crates/tui/src/{schedule_rows.rs,
  pages/tasks*.rs}`, `crates/session/src/lib.rs`): `CronPort`/`AutomationPort` adapters are
  injected through `AgentConfig.cron_port`/`automation_port` into `ToolContext`; tools
  `AutomationCreate/List/Pause/Resume/Delete` validate nested trigger/action keys and shapes
  (strict unknown-field rejection) with External approvals (Delete destructive, List
  read-only) and plan-mode blocking. `cron_runtime::tick_session[_with_clock]` runs the
  due pass and its dispatcher appends a durable synthetic `prompt_submitted` event carrying
  `text = <cron-fire …>` envelope, `synthetic:true`, `source:"cron"`, camelCase origin,
  `job_id`, `scheduled_instant`, `coalesced_count`, `stale`, own `session_id` (`cron-<id>`),
  `owner_session_id`, and `skip_memory:true`; `[cron]`/`[automation]` section config maps
  into crate configs. `run_prompt` (and record-only `SessionHandle::prompt`) ticks cron and
  automations before delivering the user prompt; `tick_automations[_with_clock]` executes
  prompt/shell actions and emits durable lifecycle/outcome events; prompt actions queue
  synthetic `prompt_submitted {source:"automation", automation_id, run, subagent, model,
  event}` in existing sessions or deterministic run sessions created via
  `SessionStore::ensure_with_id_in` (retries adopt the same session);
  `trigger_automation_event_with_clock` dispatches event-trigger automations. TUI `/tasks`
  renders a `Schedule & Automations (N)` section (session cron jobs from `cron.json` with
  human schedule, prompt preview, next fire local ISO, recurring/one-shot and stale styling;
  home automations scoped by author session with name, trigger/action detail, status and
  next due; empty copy `No scheduled cron jobs or automations.`; refresh reloads both) and
  pins the Welcome/footer scheduling tip copy `ask Omnicode to schedule tasks, e.g. "remind
  me at 5pm"`. Transcript cron card parity (old `CronMessageComponent`, REA-checked; report `.tmp/analysis/24-cron-terminal-ui-rea-parity.md`): live `cron_fired` + replay project `TranscriptKind::Cron(CronCard)` with `● Scheduled reminder fired` / `Missed scheduled reminders`, `cron | job <id> | one-shot | N fires coalesced | N missed | final delivery` detail and wrapped prompt; replay skips synthetic cron/automation prompts (no raw `<cron-fire>` leak) and supports old `cron_job`/`cron_missed` origins.

## Tests

- `crates/tasks/src/{limits,record}.rs` unit tests: pinned limits/deadline math with clock;
  store roundtrip, sort, recovery.
- `crates/tasks/tests/tasks.rs`: short real process exit codes/stdout/stderr/log/record/
  events, SIGTERM→SIGKILL grace with no orphan grandchild, injected-clock background timeout,
  newest-32 KiB preview tail, max-running cap, shutdown keep-alive matrix, restore marks
  orphaned running tasks interrupted and continues ids, lifecycle events created/updated/
  completed.
- `crates/tools/tests/tasks.rs`: TaskList filtering/limits/format matrix, TaskOutput newest
  32 KiB/truncation/complete/stream-fallback/unknown/preview copy, TaskStop running and
  terminal safe copy, WaitFor no-tasks/timeout/completed/cancel/validation matrix, policy
  metadata flags, Bash background-timeout fact override and null (no timeout).
- `crates/sdk/tests/tasks.rs`: local SSE turn calling Bash `run_in_background` proves
  shared TaskManager wiring, durable task record/log, `task_created`/`task_completed`
  events, and task tools advertised in the parent request.
- `crates/config/src/background.rs` + `tests/config.rs`: defaults, limits, timeouts,
  print-mode defaults and exit/drain/steer parsing, env fields (resolver), unknown-field
  reject, layer merge.
- `crates/tasks/src/{notify,wait}.rs` unit tests: notification payload/tail preview and
  wait outcome classification.
- `crates/sdk/tests/task_notifications.rs`: terminal notification delivered once as durable
  synthetic user message with task_id/status/output_path/preview and history row; WaitFor
  suppresses the completion notification.
- `crates/tools/tests/tasks_wait.rs`: WaitFor ends early on a steer signal with
  `reason: steer` while the task keeps running; WaitFor marks completed tasks reported.
- `crates/tasks/tests/tasks.rs`: restore emits `task_updated` interrupted event.
- `crates/tui/tests/tasks_page.rs`: `/tasks` list render, detail output view and back/close,
  empty state, slash command; Ctrl+B backgrounds a running shell command and marks the
  durable record detached.
- `crates/tui/tests/task_cards.rs`: completion card projection with preview, replay card and
  synthetic prompt suppression.
- `apps/cli/tests/print_background.rs`: local SSE print-mode steer loop runs a follow-up
  turn after a background Bash task completes; `apps/cli/src/cli_args.rs` unit test for the
  `--session` → `--resume` rewrite before subcommands.

- `crates/cron/tests/parser_jitter.rs`: cron field table + invalid expressions, UTC/timezone
  next-fire strict-after, DST spring-forward/fall-back, DOM/DOW OR, duration/every-phrase/ISO
  parsing (including naive tz pin), human copy table, jitter bounds/determinism/no-jitter,
  catch-up/coalescing/stale math and duration anchoring.
- `crates/cron/tests/store_and_limits.rs`: store round-trip/atomic save/unknown-field
  tolerance/invalid JSON/upsert/remove/sorted order, deterministic 8-hex ids, pinned limits and
  config defaults, env overrides/invalid-ignore, tick lock exclusive/released/dead-pid reclaim,
  service prompt/cap/timezone/NotFound validation.
- `crates/cron/tests/ledger_watchdog.rs`: write-ahead claim Held/terminal matrix, failed/unknown
  mutation safety, heartbeat lease extension, inactivity/script/claim-expiry watchdog matrix,
  expire to TimedOut.
- `crates/cron/tests/service_crud.rs`: add/list/get/delete, cron_created/fired/deleted payloads,
  fire own-session/skip-memory/origin/envelope/XML escaping, schedule forms + timezone pin +
  one-shot deletion, disabled/headless/tick-lock controls, durable job/ledger advancement.
- `crates/cron/tests/service_ticks.rs`: ticker slack with catch-up off, skip-beyond-window
  reason, coalesced slot counts within/beyond grace, per-job grace extension/limit/zero,
  one-shot 120 s grace/opt-in catch-up, stale final fire + auto-delete, no-stale.
- `crates/cron/tests/crash_matrix.rs`: pending-without-claim restore once + skip policy,
  claimed-without-dispatch never replayed + watchdog clear, terminal ledger blocks double fire
  and cleans recurring/one-shot pending, one-shot watchdog delete, dispatch failure terminal
  no-retry, heartbeat keeps claim alive until idle.

- `crates/cron/tests/{automation_core,automation_runs}.rs`: trigger math/validation matrix, store round-trip/tolerant,
  leader lease exclusive/renew/takeover/release, service CRUD/events/author matching, prompt
  action retries sharing run number/run session, shell action directory/retry, event trigger
  matching/untrusted payload, leader lease blocking + parallel cap, expiry.
- `crates/config/src/{cron,automation}.rs` unit tests + `crates/config/tests/config.rs`:
  section defaults/aliases/unknown-field reject/merge.
- `crates/tools/tests/{cron_tools,automation_tools}.rs` + `cron_common.rs`: tool copy/schema/
  policy metadata, Cron create normalization/limits/errors/output, list records/separator/
  preview/age, delete id validation/missing copy, automation create nested validation/code
  unavailable, list copy, pause/resume/delete.
- `crates/sdk/tests/{cron,automation}.rs`: CronCreate/List/Delete through mock model + durable
  events + tool advertisement; cron tick fires prompt turn with envelope in mock model request
  and own-session/skip-memory payload; automation shell action fake clock/outcome events; code
  action typed unavailable; prompt action existing + deterministic run session; control tools.
- `crates/tui/tests/{schedule_section,cron_card}.rs`: `/tasks` schedule/automation section rows/scoping/
  next time + pinned Welcome scheduling tip; live cron card layout/flags/prompt, missed/stale warning
  copy + wrapping, replay envelope hiding/order, old `cron_job`/`cron_missed` origins; `crates/agent/tests/builtins_a.rs`: plan-mode
  blocks cron/automation mutations while list/read tools stay allowed.

## Out of scope

- Automation `code` action execution (CodeMode) is wired in W5-08; full server event bus
  subscriptions/event watch cursors remain deferred (basic event trigger matching is in
  0020d).
- Agent/question task lifecycle beyond process tasks (later waves consume TaskManager).
