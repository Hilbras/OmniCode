# Orchestration — Swarm execution (spec 0038b, implemented 2026-12-27)

Status: `0038b` (swarm mode + `AgentSwarm` + TUI panel) implemented. Teams (`W5-01`), arena
(`W5-03`), tower (`W5-04`) and workflow (`W5-05`) remain planned; this file records the
swarm contract and its tests.

## Swarm mode

- S1. Durable agent events: `swarm_mode_enter {trigger}` (`manual | task | tool`) and
  `swarm_mode_exit`. `SessionHandle::set_swarm_mode(enabled, trigger)` is idempotent
  (enter while active / exit while inactive is a no-op) and `swarm_mode_trigger()` replays
  the current trigger from the parent wire log.
- S2. Triggers: `manual` persists across turns until toggled off; `task` and `tool` auto-exit
  on every turn end (completed, failed, cancelled — old `TurnEnded`). A `tool` enter is a
  no-op when another trigger is already active; `AgentSwarm` enters `tool` when inactive.
- S3. TUI `/swarm on|off` / `/swarm` / `/swarm <task>` persist the same durable events;
  `/swarm <task>` while off arms the one-shot task entry locally, and any turn end or UI
  cancel emits `Swarm ended` once and exits durably.
- S4. Reminders (`sdk::session_swarm`): `manual`/`task` active states inject the old
  `Swarm Mode` enter guidance once per active state as durable
  `reminder_injected {source:"swarm_mode", swarm_state:"active"|"inactive", text}` wrapped in
  `<system-reminder>`. `tool` trigger injects nothing. Exit pops a trailing active reminder
  (no exit reminder); a non-trailing active reminder stays in history and gets the old
  `Swarm Mode Ended` exit reminder once. Swarm reminders are durable context memory across
  turns (not turn-scoped like todo/goal reminders).
- S5. Approval: `AgentSwarm` is auto-approved whenever swarm mode is active (tool-name rule
  only; hard denies stay denies). In `manual` outside swarm mode it asks normally.
- S6. Single-tool-call veto: a response with multiple `AgentSwarm` calls, or `AgentSwarm`
  mixed with any other tool call, is refused before admission/approval with the old
  guidance messages; no tool executes.

## `AgentSwarm` tool

- A1. Input (strict keys): `description` (required), `subagent_type` (default `coder`),
  `prompt_template`, `items`, `resume_agent_ids` (map agent id → prompt), `model`.
- A2. Validation before any child starts: ≥2 items unless `resume_agent_ids` is present;
  total items + resumes ≤128; `prompt_template` required with items and must contain exact
  `{{item}}`; duplicate expanded prompts rejected; resume entries launch before items.
- A3. Each task runs foreground with `parent_tool_call_id`, `swarm_index`, `swarm_item`,
  `timeout_ms` and the old child description `<description> #<index> (<profile|subagent>)`;
  resumes keep their original type/model. Swarm children use the runner's swarm-safe
  concurrency path and are exempt from the single-Agent 3–5 word description rule.
- A4. Scheduler: up to 5 launches immediately, then one every 700 ms; optional cap from
  `[swarm].max_concurrency` or `OMNICODE_AGENT_SWARM_MAX_CONCURRENCY` (positive integer,
  invalid fails prompt config resolution fast); waits for all tasks. Per-subagent timeout:
  `[swarm].timeout_ms` / `OMNICODE_SWARM_TIMEOUT_MS` (default 2h, 0 off, none in print
  mode). Timeout errors map to a failed row whose body is `Subagent timed out.`.
- A5. Result text is the old `<agent_swarm_result>` document: `<summary>` nonzero counts
  (`completed: N`, `failed: N`, `aborted: N`), conditional `<resume_hint>`, order-preserved
  `<subagent mode? agent_id? item? state? outcome? stop_reason?>body</subagent>` (body raw,
  attributes escaped). Metadata carries `total/completed/failed/aborted`.
- A6. Durable events: `swarm_started` (description/profile/model/members),
  `swarm_item` (`tool_call_id,index,item,agent_id,state,result_preview?,error?,stop_reason?`)
  and `swarm_completed` counts. Live tool output also emits status progress.

## TUI live progress panel (old `AgentSwarmProgressComponent` parity)

- P1. Layout is `blank / header / blank / [grid / blank] / status / blank` with a one-cell
  left indent and reserved right column; inside the transcript one-cell gutter the panel renders
  at `width - 2` plus the gutter prefix (same 2-cell left / 2-cell right reserve as old).
  Header `─ Agent Swarm ─ description ─ model · effort ───` uses the bold primary→accent
  gradient title, text-colored description and dim model/effort; overflowing lines use the old
  default three-dot `...` ellipsis (cell labels use `…`).
- P2. Total status follows the old derivation (`Aborted.` on force abort; terminal phases:
  `Aborted.`/`Completed.`/`Failed.`; active: `Failed.` force, `Rate limited…` for
  suspended-only, else `Working…`). Before input completes it renders `Orchestrating…` or
  `Prompting… <prompt preview>` (tail-truncated), or `Orchestrating…` once `items`/
  `resume_agent_ids` starts. `Working…` carries a proportional `━` pip bar ordered
  completed/working/suspended/queued/cancelled/failed. The moon spinner moves from the
  activity pane into the status line while an AgentSwarm tool call is active and mode is
  waiting/tool; an inactive panel reserves the two-cell placeholder or `✓`/`✗`/`⊘` mark.
- P3. Grid layout matches old `calculateAgentSwarmGridLayout`: preferred 30-cell text cells
  (2-cell gap), height-aware fallback columns, compact bar-only cells when text cannot fit,
  fixed 3+ digit ids and `(resumed)` pending rows. Cells use `[braille]` bars (7 levels per
  cell, up to 8 cells, `⣀` empty, `⢸` cycle separator) with the old tick estimator
  (decayed local rate, completed-sample prior, 85% unfinished cap, geometric boost), 360 ms
  completion/failure fill animation, and exact labels: `Queued…`, item/`Running`, latest
  streamed line, `✓ text`, `✗ text`, `Rate limited…`, `⊘ Cancelled.` for unstarted cancels
  and `⊘ <running label>` when a running member is cancelled; `Aborted.` for terminal-row
  cancellation. Appearance changes are batched on an 80 ms frame timer.
- P4. Agent-loop feed: provider adapters emit live `StreamEvent::ToolCallDelta`; parent
  `ProviderHooks` forwards `tool_call_delta` ephemeral events so the panel appears while args
  stream (`Prompting…`, partial items/resume rows), then durable `tool_call` completes args
  and queues pending rows. Child model streams `assistant_delta` (text/thinking) live and
  emits `child_event` ephemeral `{assistant_delta, turn_step, tool_call, tool_result}`.
  Parent-agent lifecycle events (`agent_spawned/completed/failed`, written by the subagent
  runner) are forwarded through `SubagentSettings.parent_event_sink` →
  `SessionHandle::emit_record` to the same live subscribers (main agent only), so child ids,
  model/effort and completions arrive in order with `swarm_item`/`child_event`; child wire
  events never enter the parent transcript.
  Panel appends text/thinking deltas, advances ticks on each `tool_call` id, ignores
  `turn_step` (does not clear text), and never writes child events to the parent wire log.
  `agent_spawned/completed/failed` with swarm metadata update the matching member instead of
  creating subagent cards.
- P5. `tool_result` parses XML (and legacy blocks) by row index: cancelled error → active
  cancelled; other error → apply rows else swarm failed; success → apply rows. Turn
  cancel/finish marks still-active members cancelled; replay rebuilds panels from durable
  `tool_call` + `swarm_started/item/completed` + subagent events.

## Tests

- `crates/tools/tests/swarm_tool.rs` (5): validation/no-spawn, execution metadata + events +
  XML, resume ordering/hint, timeout mapping, concurrency cap; `swarm_args.rs` unit tests.
- `crates/sdk/tests/swarm.rs` (5): manual enter/exit reminders, task auto-exit, e2e
  AgentSwarm tool + tool trigger + child ephemeral events, manual-mode auto-approval,
  mixed-batch veto; `session_swarm.rs` unit tests (trigger replay, reminder planning,
  idempotent session events).
- `crates/tui/tests/swarm_panel.rs` (6) + render/args/projection unit tests: replay render,
  queued rows, streamed `Prompting…`/partial items → durable tool_call, live child delta +
  tool-tick bar + spinner relocation, compact grid fit, terminal labels, error/cancel state;
  `slash.rs` argument completions; `swarm_ui.rs` exact markers/truncation/prompt/gating.
- `crates/providers` stream tests cover complete `ToolCall` assembly; live
  `ToolCallDelta` events are ignored by `assemble` and consumed by the SDK/TUI live feed.
- Orchestration follow-up analysis: `.tmp/analysis/22-swarm-panel-agent-loop-parity.md`.

## Deferred

- Teams/arena/tower/workflow orchestration (`W5-01`, `W5-03..05`), `AgentSwarm` `fork`
  (experimental old flag), and provider rate-limit requeue/adaptive concurrency in the batch
  scheduler remain future work.
