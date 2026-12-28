# TUI live turn runtime + motion (testable requirements)

Status: implemented 2026-12-22 (`crates/agent/src/{lib,turn}.rs`, `crates/sdk/src/{session,runtime}.rs`,
`crates/tui/src/{agent_turn_live,app,render,slash,motion,motion_tips}.rs`, `crates/tui/src/pages/approval.rs`).
Verified live in a PTY against a local streaming mock provider (`ev_fa4328bd…`).

## Runtime connection (agent → SDK → TUI)

- L1. `omnicode_agent::CancelToken` (atomic flag + tokio watch + `Notify`) is passed on `AgentConfig`;
  the turn loop checks it before each step, races model calls, approvals and tool batches against it
  with `tokio::select!`, and hands its `Notify` to every `ToolContext` so a running Bash child is killed.
- L2. `TurnHooks` gained `on_event(&AgentEvent)` (called synchronously for every event as it is emitted)
  and `streams_deltas_live()`. The SDK's `ProviderHooks` forwards `TextDelta`/`ThinkingDelta` as ephemeral
  `assistant_delta` events (`seq == 0`, written to the subscriber channel only, never to `wire.jsonl`) and
  returns `streams_deltas_live() == true` so the loop does not double-emit deltas.
- L3. `SessionHandle` is `Clone` (all state `Arc`-shared), exposes `emit_ephemeral(kind, payload)`,
  `set_active_cancel(Option<CancelToken>)`, and `cancel()` which flips the token and appends a
  `note { cancel_requested: true }`. `prompt()` installs the token, runs the turn on a blocking runtime,
  clears the token and returns `[prompt_submitted] + events`.
- L4. `on_event` in the SDK runtime appends durable events (`assistant_message`, `tool_call`,
  `tool_result`, `approval_requested`, `approval_decided`, `turn_outcome`, `note`, …) to the wire log as
  they happen and forwards `assistant_delta` / `turn_step` as ephemeral events; `approve` runs the blocking
  approval handler on `spawn_blocking`.
- L5. Permission policy aligned to UI language: `manual` = Always Ask (read-only runs, everything else
  asks), `auto` = Ask When Needed (read-only + `None`/`Session`/`Workspace` side effects run; `External`/`All`
  ask), `yolo` = Never Ask (everything runs). `/status`, `/yolo`, `/auto` copy and the command descriptions
  use these names.
- L6. TUI submission (`Enter` on a non-slash draft) spawns a worker thread running `SessionHandle::prompt`;
  events stream back over an `mpsc` channel as `TurnMsg::{Event, Ephemeral, ApprovalRequest, Finished}`.
  `App::tick(now_ms)` drains the channel: `assistant_delta` appends to `streaming_text`/`streaming_thinking`,
  `turn_step` clears the streaming buffers, durable events are projected into the transcript, `Finished`
  emits `Turn finished (N events)` or a typed error. `/new` is blocked while a turn is active.
- L7. Interactive approval page (`pages/approval.rs`) appears in the editor band when
  `ApprovalRequest` arrives: old copy (`Run this command?`, `Write this file?`, `Apply these edits?`,
  `Apply this patch?`, `Stop this task?`, `Ready to build with this plan?`, `Approve <tool>?`), detail
  text, four choices in old order `1 Approve once`, `2 Approve for this session`, `3 Reject`,
  `4 Reject with feedback` (default selection = Reject), `↑/↓` select, `1-4` quick choose, `Enter`
  confirm, `Esc` reject, feedback input row; the decision is sent on the worker's decision channel,
  recorded as a transcript notice (`Approved once`, `Approved for this session`, `Rejected`), and the
  turn continues. While waiting, the activity pane is hidden.
- L8. Cancellation: `Ctrl+C` or `Esc` during an active turn calls `App::cancel_turn` (sends a Deny to any
  pending approval, flips the cancel token, clears the turn, prints `Turn cancelled.`), and does not
  exit the app; `Ctrl+C` twice when idle still exits.

## Motion (old TUI animations)

- M1. Spinner styles from the old `rendering.ts`: moon `🌑🌒🌓🌔🌕🌖🌗🌘` every 120 ms, braille
  `⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏` every 80 ms; frame chosen deterministically from `now_ms`.
- M2. Activity pane above the editor while a turn runs: blank spacer line, spinner (moon, no label) in
  `Waiting`/`Tool`; braille + `Working…` in `Thinking`; followed by ` · Tip: <working tip>`; hidden when
  idle and while an approval is pending.
- M3. Live thinking block: streaming reasoning renders wrapped italic lines above the live answer text;
  after the turn it collapses to a `●` thinking block showing 2 preview lines and
  `… (N more lines, ctrl+o to expand)`; `Ctrl+O` toggles expansion for all thinking blocks.
- M4. 21 footer tips weighted by nginx smooth weighted round-robin (`WORKING_TIPS` are also the working
  tips), rotated every 10 s; the event loop computes the next frame/rotation boundary and polls with that
  timeout (`animation_timeout_ms`), redrawing only at boundaries, messages or key input (no idle storm).

## Live thinking lifecycle (old `streaming-ui.ts`)

- L9. A whitespace-only thinking delta (e.g. encrypted reasoning) does not switch the activity pane
  into thinking mode or create an empty live block (old `handleThinkingDelta` guard).
- L10. The first answer text delta finalizes the live thinking block into the transcript as a
  collapsed `●` block (old `flushThinkingToTranscript` before composing); the block starts with a
  blank row like the old `ThinkingComponent`. The durable `assistant_message` does not add the
  thinking a second time for that step.
- L11. `turn_step` and `tool_call` reset the live text/thinking buffers and the collapsed
  block index.
- L12. Late thinking deltas after the answer started (providers such as NVIDIA interleave
  `reasoning_content` and `content`) append to the same collapsed `●` thinking block instead
  of creating stray blocks; the durable `assistant_message` reconciles that block's text
  with the complete thinking.
- L13. Thinking text word-wraps like the old `Text` component (no mid-word breaks unless a
  single word exceeds the row width).
