# TodoList + todo panel, goal mode, and the remaining mode commands

Status: implemented 2026-12-25 (`crates/tools`, `crates/agent`, `crates/sdk`,
`crates/tui`; protocol event kinds `todo_updated`, `goal_updated`).

## TodoList tool + todo state

- T1. One `TodoList` tool (old `TodoListTool`) replaces the old v2
  `TodoRead`/`TodoWrite` stub. Arguments: optional `todos: [{title, status}]`
  (`title` non-empty, `status` `pending|in_progress|done`, `additionalProperties:
  false`). Aliases keep `TodoRead`/`TodoWrite`/`todo_list` resolving.
  - Query (omit `todos`): `Current todo list:` + `  [status] title` rows, or
    `Todo list is empty.` No event emitted.
  - Clear (`todos: []`): `Todo list cleared.`
  - Write: `Todo list updated.\n<list>\n\n<write reminder>` where the reminder
    is the old `todo-list-write-reminder.md` text.
- T2. The tool reads the current list from `ToolContext::facts["todos"]` and
  returns the new list through `ToolResult.note`:
  `{"kind":"todo_updated","todos":[…]}`. The agent loop applies the note in
  `turn_batch` (`turn_facts.rs`) and emits a durable `todo_updated`
  `{todos:[…]}` event; `AgentConfig.todos` seeds the turn state from the
  session's durable events; the context facts are rebuilt before each batch.
- T3. Durable replay: `sdk::todo::items_from_events` rebuilds the latest list
  from `todo_updated` events. Before each prompt the SDK runtime seeds
  `AgentConfig.todos`, and when ≥1 assistant turn passed since the last
  TodoList write (and, after a reminder, ≥10 turns) it injects the old
  `todoListStaleReminder` text wrapped in `<system-reminder>` into the model
  history and records `note {todo_reminder:true}`.
- T4. Malformed todo entries are filtered (`title: string`, status enum).

## Todo panel (TUI)

- P1. `App.todos: Vec<TodoItem>` + `App.todo_expanded`; rendered above the
  queue/editor band in the one-cell gutter (old dock order: transcript →
  activity → todo → queue → editor → footer). Empty list → no lines.
- P2. Render: border `─` rule in `border`, header `  Todo` (primary bold),
  rows `  <marker> <title>`: in_progress `●` (primary bold) + bold title,
  done `✓` (success) + textDim strikethrough title, pending `○` (textDim).
- P3. `select_visible_todos` (old `selectVisibleTodos`): all in_progress
  (capped 5); fill remaining with earliest pending while reserving one slot
  for the latest done when both exist; expand one side when the other runs
  out; preserve original order. Collapsed footer `  … +N more (<counts>) ·
  ctrl+t to expand` with `format_hidden_counts` order done / in progress /
  pending; expanded footer `  all N items · ctrl+t to collapse`.
- P4. `Ctrl+T` toggles expansion only when the list overflows
  (`has_todo_overflow`).
- P5. Projection: `todo_updated` sets the panel; a successful `TodoList` tool
  result body is suppressed in the transcript card (panel is authoritative);
  error results still show. Turn end auto-clears a list whose items are all
  `done` (`maybe_clear_finished_todos`); session replay hydrates the panel
  from `todo_updated` events and applies the same all-done clear. `/new`
  clears the panel.

## Goal mode

- G1. Goal model in `crates/tools/src/goal.rs`: `GoalState`/`GoalSnapshot`/
  `GoalBudgetLimits`/`GoalBudgetReport`, status `active|paused|blocked|complete`,
  actors `user|model|runtime|system`, budget report (turns/tokens/wall-clock
  remaining + reached + over_budget), `format_goal_elapsed`,
  `format_badge_elapsed`, continuation prompt, active/paused/blocked reminder
  texts (untrusted-objective wrap), durable event payload helpers.
- G2. Goal tools (`CreateGoal`, `GetGoal`, `UpdateGoal`, `SetGoalBudget`) are
  main-agent-only (error `Goals are unavailable for subagents` when
  `facts["goal"]` is absent — the agent loop always inserts it for the main
  agent, null when unset). `CreateGoal` refuses when a live goal exists unless
  `replace`; `GetGoal` returns `{"goal":null}` or the model-facing snapshot
  (no `goalId`); `UpdateGoal` resumes a paused/blocked goal, and
  `complete`/`blocked` stop the turn with the old summary/blocker prompt;
  `SetGoalBudget` merges limits, rounds turn/token values (min 1), converts
  time units to ms (≥1s), and stops the turn when already over budget.
- G3. Durable events: `goal_set` (create) and `goal_updated` (lifecycle,
  budget, completion, clear) with `{goal:{…}|null, actor}` payloads; the
  agent loop applies `goal_updated` notes from tools; `SessionHandle` adds
  `goal`, `has_live_goal`, `create_goal`, `pause_goal`, `resume_goal`,
  `block_goal`, `cancel_goal`, `set_goal_budget`, `record_goal`. Turning
  turns account usage: `sdk::goal::account_turn` increments turns/tokens/
  settles wall clock, blocks with `Blocked after goal budget reached (…)` when
  over budget, and pauses with `Paused after interruption` on cancellation.
  Runtime records the updated goal after each turn.
- G4. SDK runtime injects the active/paused/blocked reminder (in
  `<system-reminder>`) into the model history before each prompt. A hidden
  prompt flag marks goal continuation turns: `prompt_submitted` carries
  `hidden:true`, TUI replay skips it (no `❯` line).
- G5. `/goal [status|pause|resume|cancel|replace|next] | <objective>` with
  the old deterministic grammar: empty/`status` → status box; `pause`/`resume`/
  `cancel` (single token) control; `next <objective>` queues an upcoming goal
  (`sessions/<id>/upcoming-goals.json` via `sdk::goal_queue`), `next manage`
  opens the interactive queue manager page (`GoalQueuePage`: `↑↓` navigate, Space select
  then `↑↓` reorder, `E` edit objective dialog, `D` delete, `Esc` cancel/close; empty
  `No upcoming goals.` state); `replace` prefix; `--` escape; objective max 4000 chars (rejected
  with restore-input error, live length warning while typing). In Always Ask
  and Ask When Needed, creating a goal opens the goal-start permission prompt
  (switch to Never Ask / switch to Ask When Needed / start in Always Ask /
  do not start; Esc restores the command); Never Ask starts immediately. In
  Ask When Needed the prompt is `Start a goal in Ask When Needed mode?`.
- G6. Transcript UI: `● Goal set` marker; status box (`GoalStatusMessageComponent`
  in the `UsagePanel` box, title ` Goal · <status> `, objective `▌ …`
  blockquote, `✓ criterion`, Status/ Running / Turns / Tokens / Stop rows or
  `No stop condition — runs until evaluated complete.`); lifecycle markers
  (`● Goal paused …`, `Goal resumed by the user.`, `Goal blocked`) and the
  deterministic completion card (`✓ Goal complete — <reason>.` + `Worked N
  turns over X, using Y tokens.`). Footer badge `[goal ● active · 4m · 7
  turns]` for live goals (`used/limit turns` with a turn budget; hidden for
  complete/none; active elapsed continues live from
  `wall_clock_resumed_at`).
- G7. Continuation loop: when a turn ends normally with an active goal and no
  queued user message, the TUI launches a hidden continuation turn
  (`submit_hidden_prompt`); repeated idle continuations (no tool call, same
  final text) pause the goal after 3 turns with `Paused after 3 goal turns
  with no new evidence`. Budget overruns block the goal before continuing;
  completion promotes the next queued goal. Goal state hydrates on replay.
- G8. Replay: `goal_set`/`goal_updated` hydrate `AppState.goal`; lifecycle
  markers are not repeated during replay (live projection renders them).
- G9. `ExitPlanMode` results render `PlanBox` (`plan_box.rs`): the approved plan parsed from
  `## Approved Plan:` with `Plan saved to:` path into a bordered Markdown box titled
  `plan: <basename> · <status>` (2-space margin, fallback ` plan ` title when narrow); the
  generic ExitPlanMode tool card is suppressed in live projection and replay.

## Other mode commands

- C1. `/usage`: `UsagePanel` box (`╭ Usage ─…╮`) with `Session usage`
  (input/output/total + cache hit rate), `Session stats` (turn count, cancelled
  when >0) and `Context window` (20-cell `█`/`░` bar, % + `(used / max)` or
  the no-window note), computed from durable events.
- C2. `/compact [instruction]`: with a configured model, makes a summarization
  call with the old compaction instruction + summary prefix, records
  `compaction_applied {summary, tokens_before, tokens_after, prefix,
  instruction?}`; `history_from_events` replaces history with `prefix +
  summary`; without a model it records `note {compact_requested:true}`. The
  TUI prints `● Compaction complete (X → Y tokens) (Ctrl-O to show compaction
  summary)` + the summary, or `Compaction requested`.
- C3. `/undo [count]`: refuses while streaming; validates a positive integer;
  counts undoable (non-hidden) prompts since the last undo/compaction and
  reports `Nothing to undo.` / `Nothing to undo after the last compaction.` /
  `Cannot undo N prompt(s); only M can be undone in the active context.`;
  records `session_undone` per prompt, truncates the local transcript at the
  removed user lines, and refreshes the todo panel from durable state.
- C4. `/btw <question>`: requires a question and a model; answers a side
  question synchronously with the session history + old
  `SIDE_QUESTION_SYSTEM_REMINDER` and only `Read`/`Grep`/`Glob` exposed
  (`sdk::btw::ask_side_question`), records `note {btw:{prompt, answer,
  thinking, tool_calls}}`, and prints `● BTW` + `❯ question` + answer
  (thinking and a side tool call note when present) as a transcript card.
  `AgentConfig.allowed_tools` + `turn_checks` enforce the read-only allowlist
  with the old disabled message.
- C5. Slash popup now lists 27 commands (goal, usage, compact, undo, btw
  appended after version), with the old argument hints.

## Tests

- `crates/tools/tests/todo.rs` (5): registry/aliases/schema, validation errors,
  query/write/clear copy + note, malformed filtering.
- `crates/agent/tests/todo.rs` (2): durable `todo_updated`, query after write,
  seeded facts, clear.
- `crates/sdk/tests/todo.rs` (2): write flow + stale reminder into the model
  request; query-only turn emits no event.
- `crates/tui/tests/todo.rs` (9) + `crates/tui/tests/todo_selector.rs` (10):
  panel render, overflow + Ctrl+T, projection/replay hydration, all-done
  auto-clear, body suppression, selector cases.
- `crates/tools/tests/goal.rs` (4), `crates/agent/tests/goal.rs` (3),
  `crates/sdk/tests/goal.rs` (4): goal tools, loop events, lifecycle,
  accounting/reminders.
- `crates/tui/tests/goal.rs` (2) + `crates/tui/tests/goal_panel.rs` (7): parser,
  status box, badge, completion copy, lifecycle markers, projection, start
  permission prompt, graceful errors.
- `crates/tui/tests/extra_cmds.rs` (7): `/usage` box + empty, `/undo` flow and
  errors, `/compact` request note, `/btw` validation, hidden prompt replay.
- `crates/sdk/src/goal_queue.rs` + `crates/sdk/src/todo.rs` + `crates/sdk/src/btw.rs`
  unit tests.
