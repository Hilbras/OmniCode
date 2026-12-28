# TUI modes — plan mode, shell `!` mode, swarm, tower

Status: implemented 2026-12-22 (`crates/tui/src/modes.rs`, `shell_mode.rs`, `chrome.rs`,
`footer.rs`, `pages/swarm_start.rs`; backend `crates/tools/src/builtins/exit_plan_mode.rs`,
`crates/agent/src/plan.rs`, `crates/sdk/src/plan.rs`). Verified with unit tests + PTY capture.

## Plan mode

- P1. State: `AppState.plan_mode` (initialized from `[permissions].default_plan_mode`).
  Toggle with `Shift+Tab` (`KeyCode::BackTab`) or `/plan [on|off]`; `/plan clear` truncates the
  plan file. Messages use the old copy: `Plan mode: ON`, `Plan will be created here:
  <path>`, `Plan mode: OFF`, `Plan mode is already on/off`, `Unknown plan subcommand: <x>`,
  `Plan cleared`, `Failed to set plan mode: <error>`.
- P2. The plan file lives at `<home>/sessions/<id>/agents/main/plans/plan.md`
  (`omnicode_sdk::plan::plan_file_path`).
- P3. Prompting: the SDK passes `plan_mode` to the agent loop and appends the old plan
  reminder to the system prompt with a `Plan file: <path>` footer
  (`omnicode_sdk::plan::system_prompt`).
- P4. Write guard (`omnicode_agent::plan::blocks_plan_write`): while plan mode is active, tool
  calls that write workspace files are vetoed with
  `Plan mode is active. You may only write to the current plan file: <path>. Call
  ExitPlanMode to exit plan mode before editing other files.` — except writes that target
  only the current plan file. Read-only tools and Bash follow the normal permission rules.
- P5. `ExitPlanMode` builtin (`crates/tools`): requires plan mode and a non-empty plan file,
  returns `Plan mode deactivated. All tools are now available.` + `Plan saved to: <path>` +
  `## Approved Plan:` + content, and stops the turn. Its permission is `Ask` in Always Ask and
  Ask When Needed, `Allow` in Never Ask (auto-approved). A successful tool result flips the
  SDK plan-mode flag off and appends a `note {"plan_mode": false, "plan_exited": true}` which
  the TUI projects as `plan_mode = false`.
- P6. Editor: plan mode turns the border `primary` even on an empty draft, and the footer
  shows the `plan` badge (primary, bold).

## Shell `!` mode

- S1. Typing `!` at the start of an empty prompt enters bash mode without inserting `!`;
  pasting `!cmd` into an empty prompt enters bash mode and strips the leading `!` (paste into
  a non-empty prompt keeps it literal).
- S2. While in bash mode: the editor top border label is ` ! shell mode ` (shellMode hue,
  replacing the leading dashes, full width preserved), the prompt symbol is `!`, the border
  is the `shellMode` colour (dark `#BD93F9`, light `#7C3AED`).
- S3. `Backspace` or `Esc` on empty bash input exits to prompt mode. `Enter` submits the
  command, exits bash mode (`!` is consumed) and runs `bash -c <cmd>` in the workspace.
- S4. Transcript: `$ <command>` echo in shellMode colour; while running a live tail card
  (`Running…` or last 5 dim rows + `+N lines`, elapsed `(Xs)`); on finish the sanitized
  stdout (dim) and stderr (dim on success, error red on failure) with a 10-row collapsed
  preview and the `… (N more lines, ctrl+o to expand)` hint (Ctrl+O expands shell output too).
  Control sequences are stripped (`shell_mode::sanitize_shell_output`).

## Swarm mode

- M1. `/swarm on|off` toggles manually; `/swarm` with no args flips; `/swarm <task>` enables
  swarm mode (with the one-shot `task` entry) only when off and sends the task as a normal
  prompt. If swarm mode is already on, `<task>` sends the prompt without changing the entry and
  still renders the active marker. In Always Ask (`manual`) mode `/swarm on`, bare `/swarm`, and
  `/swarm <task>` open the old start-permission prompt (`Start a swarm task with approvals on?`,
  notice lines/one-column indent, `  ❯ ` labels, four-space descriptions; three options: switch
  to Never Ask / switch to Ask When Needed / start in Always Ask; Esc cancels and restores the
  exact command into the draft). `/swarm` is idle-only: while streaming or compacting it is
  refused with the old `Cannot /swarm while …` error and the draft is restored.
- M2. Transcript markers `● Swarm activated`, `● Swarm deactivated`, `● Swarm ended` (no
  leading space; success bold; deactivated textDim bold). Manual swarm mode stays on across
  turns. A one-shot task entry (`/swarm <task>` while off, or a task choice from the prompt)
  ends on any turn end — completed, failed, cancelled, or blocked — and emits `Swarm ended`
  once. Already-on manual mode is not auto-ended.
- M3. Footer badge `swarm` (accent bold).
- M4. Backend contract (`specs/0038-orchestration.md`): `/swarm` toggles persist durable
  `swarm_mode_enter/exit`, the runtime injects enter/exit reminders and auto-exits task/tool
  triggers on turn end, `AgentSwarm` runs through the builtin tool, and the TUI renders its
  live progress panel/replay; `/swarm` and `/tower` argument completions use the old leading
  token rules.

## Tower mode

- T1. `/tower` / `/tower status` reports `Tower mode: ON` (+ `Tower is not initialized.`) or
  `Tower mode: OFF`; `/tower on|off` toggles with `Tower mode: ON/OFF` (or `Tower mode is
  already on/off.`); `/tower <base>` turns it on and records the base (`Tower mode: ON (base:
  <base>)`, `Tower base: <base>` when already active); `/tower teardown` submits the old
  teardown prompt as a normal prompt.
- T2. Footer badge `tower` (accent bold).

## Footer + editor mode styling

- F1. Footer mode slot is a composite group joined with single spaces in old order:
  permission badge (`Ask When Needed`/`Never Ask`, warning bold), `plan` (primary bold),
  `swarm` (accent bold), `tower` (accent bold).
- F2. Editor border: `shellMode` in bash mode, else `primary` when plan mode or the draft
  starts with `/`, else `border`.

## Mode panels parity (2026-12-28)

- M5. **Updates panel** (`notify_panel.rs` + `notify_panel_render.rs`): `notify_user` durable
  events and child `notify_user` ephemeral events feed one channel per agent (main first);
  `Ctrl+N` focuses, `←/→` channel, `↑/↓` page, `Esc` blurs; unread dots, follow latest while
  unfocused, turn-end collapsed stub, cleared on next turn, markdown rendering.
- M6. **`/btw` panel** (`btw_panel.rs`): streams answer/thinking deltas from a worker thread
  (`sdk::btw::ask_side_question_streaming`) into `╭ BTW ─ Esc close ┅╮` above the editor;
  follow-up prompts while open (busy notice while running), thinking preview, error copy,
  `↑↓/PgUp/PgDn` scroll, `Esc` close.
- M7. **Loop confirmation** (`loop_confirm.rs`): `reminder_injected` with `text_loop` /
  `repeat_breaker` opens ` Agent looks stuck ` dialog with Continue/Stop and kind copy;
  `↑↓`/j/k select, Enter choose, Esc continues; Stop cancels the running turn.
- M8. **Shell live hint**: running `!` card ends with dim `(ctrl+b to run in background)` after
  the elapsed timer.
- M9. **`/status`** (`status_panel.rs`): old report panel — `>_ Omnicode (vX)`, Model
  (`Pretty (thinking effort)`), Directory, Permissions, Plan mode, Tower mode, Session, Title
  (when known), Warning (when present), and `Context window` 20-cell bar `%` `(used / max)` or
  no-window note.
- M10. **`/help`** (`pages/help.rs`): old help layout with `Keyboard shortcuts` (11 entries)
  and sorted `Slash commands` (aliases/descriptions), `Esc/Enter/q` close, `↑↓`/PgUp/PgDn
  scroll window sized to terminal height.

## Tests

- `crates/tui/tests/modes.rs` (7): plan toggle/badges/copy, shell entry/exit/label/paste,
  shell run output, composite footer badges, swarm manual prompt, tower status/base/off.
- `crates/tui/tests/swarm_ui.rs` (4): exact marker bullet/tones/truncation, start-permission
  prompt layout/copy/cancel restore, idle-only gating while compacting + draft restore.
- `crates/tui/src/swarm_mode_tests.rs` (4): manual mode persistence, task-entry arm/end-once,
  already-on task, manual prompt task vs mode choices.
- `crates/agent/tests/plan.rs` (5): write guard + plan file allowance, ExitPlanMode
  yolo/auto/manual, errors, permission table.
- `crates/sdk/tests/plan.rs` (2): full plan flow (blocked write, plan file write,
  ExitPlanMode note) + system prompt reminder.
