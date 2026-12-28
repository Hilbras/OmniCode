# Queued messages + mid-turn steer

Status: implemented 2026-12-23 (`crates/tui`, `crates/sdk`, `crates/agent`).

## Behavior

- Q1. **Queue while busy**: submitting text (Enter) while a turn or a `!` shell
  command is running enqueues it instead of dropping it. Usually `Enter` still
  refuses while a turn runs (old behavior), but shell commands queue as bash
  items (`mode: bash`). Slash commands still dispatch immediately except `/new`
  which clears the queue.
- Q2. **Queue pane** above the editor band (old `QueuePaneComponent`): dim
  `─` rule spanning the width, one row per item (`  ❯ text` accent, single-line
  whitespace-collapsed, clipped with `…`; bash items `  ❯ $ cmd` in shellMode),
  and a dim hint row: `  ↑ to edit · ctrl-s to steer immediately` when the
  turn is running with a steerable item, else `  ↑ to edit · will send after
  current task`.
- Q3. **Drain**: when a turn finishes (or is cancelled) or a `!` shell command
  ends, one queued item is released: prompts start a new turn with the `❯` user
  line added then; bash items run as `!` commands. (Old `finalizeTurn` /
  `drainOneQueuedMessage`.)
- Q4. **↑ recall**: `↑` on an empty draft while busy pops the last queued item
  back into the editor (bash items restore `!` mode). (Old
  `recallLastQueued`.)
- Q5. **Ctrl+S steer**: while a turn is running, `Ctrl+S` steers the prompt-only
  queue prefix and the editor draft into the running turn immediately; a bash
  item stops the prefix. Failed steers stay queued in order. (Old `editor.onCtrlS`
  + `steerQueuedMessagesIntoRunningTurn`.)
- Q6. **Durable + model injection**: `SessionHandle::steer(text)` records a
  durable `prompt_steered` event, pushes to the turn's `SteerInbox`; the agent
  loop drains the inbox at the top of each step as a user message (and a steer
  arriving during the final model response keeps the turn running). Steered
  texts are folded into the returned `Turn.events` and reconstructed into
  history by `history_from_events`. `session.steer` is exposed on the JSON-RPC
  wire (`Method::SessionSteer`), schema regenerated.
- Q7. Steering with no active turn returns the typed `prompt_not_found` error
  (`no active prompt to steer into`). Bash items are never steered.
- Q8. `prompt_steered` renders as a `❯` user message in the TUI transcript and in
  session replay.

## Tests

- `crates/agent/tests/steer.rs`: injection at the next step boundary; steer
  during the final response keeps the turn running.
- `crates/sdk/tests/steer.rs`: steer during a running turn reaches the model
  and records `prompt_steered`; steer with no active turn → typed error.
- `crates/tui/tests/queue.rs`: queue-while-busy, bash queueing, ↑ recall,
  Ctrl+C cancel keeps queue, clipping, drain after shell finishes.
- `crates/tui/tests/live_queue.rs`: queued message drains after a live turn;
  Ctrl+S steers queue + draft into the running turn.
