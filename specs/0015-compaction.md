# Full compaction system

Status: implemented 2026-12-25 (`crates/config`, `crates/protocol`,
`crates/providers`, `crates/agent`, `crates/sdk`, `crates/tui`).

Old reference: `packages/engine/src/agent/fullCompaction/*` (`fullCompactionService`,
`strategy`, `compactionHandoff`, `recentContext`, `stateReminder`, `contextRecovery`,
`fileRestoration`, `touchedFilesTracker`, `subagentSnapshot`, `configSection`,
`compactionInstruction`, `compaction-instruction.md`, `context-recovery-footer.md`,
`compaction-summary-prefix.md`), `contextMemory/microcompaction.ts`,
`llmRequester/toolResultClearing.ts`, `llm-adapter/contract/tokens.ts`, and the TUI
`components/dialogs/compaction.ts` + `commands/config.ts::handleCompactCommand` +
`controllers/session-event-handler.ts` compaction lifecycle + `commands/resolve.ts`
busy gating.

## Event model + config

- E1. Protocol event kinds: `compaction_started` (`{source, instruction?}`),
  `compaction_applied` (the handoff payload), `compaction_completed`
  (`{summary, compacted_count, tokens_before, tokens_after}`),
  `compaction_cancelled` (`{error?}`). `compaction_applied` payload carries
  `summary`, `context_summary`, `recent_context`, `compacted_count`,
  `tokens_before`, `tokens_after`, `kept_user_message_count`,
  `kept_head_user_message_count`, `dropped_count`, `instruction?`, `prefix`,
  and (auto) `source`; a legacy summary-only payload still rebuilds the old
  one-message history.
- E2. Config `[compaction]` table (`crates/config/src/compaction.rs`):
  `auto` (default true), `model` (summary model alias, default session model),
  `keep_tokens` (default 30000), `tool_output_max_chars` (default 4096),
  `clear_tool_results` (default true). Env overrides win:
  `OMNICODE_COMPACTION_AUTO`, `OMNICODE_COMPACTION_MODEL`,
  `OMNICODE_COMPACTION_KEEP_TOKENS`, `OMNICODE_COMPACTION_TOOL_OUTPUT_MAX_CHARS`,
  `OMNICODE_COMPACTION_CLEAR_TOOL_RESULTS`; blank/malformed env values are
  ignored. The section merges through the config layers (managed wins).
- E3. `Message` gained `origin: MessageOrigin` (`user` default, `injection`,
  `compaction_summary`, `compaction_recent_context`) so the handoff shape can
  tell real user prompts from reminders/summaries. `Message::injected` builds an
  injection; `is_real_user()` is the old `isRealUserInput`.

## Compaction engine (`crates/sdk/src/compaction.rs` + modules)

- C1. `compaction_core.rs`: old token estimation (ASCII/4 ceil + non-ASCII;
  message role + text/thinking/tool call args; tool specs), and
  `CompactionStrategy` (trigger ratio 0.85, block ratio 0.85, reserved 50000,
  `should_compact`/`should_block`, `compute_compact_count` manual/auto with
  split-safety `canSplitAfter` incl. parallel tool-exchange protection,
  `reduce_compact_on_overflow`, window fitting, `recent_context_token_budget`).
- C2. `compaction_handoff.rs`: `build_context_compaction_shape` — keep bounded
  real user messages (`select_compaction_user_messages`: 20k token budget,
  2k head, head/tail truncation + `<system-reminder>` elision note), append the
  summary message (`compaction_summary` origin, prefixed with
  `COMPACTION_SUMMARY_PREFIX`), the recent-context message, and the
  continuation note (`Context compaction is complete — continue the work that
  was in progress when it began.`). `build_compaction_summary_text` uses
  `(no summary available)` for an empty summary.
- C3. `compaction_recent.rs`: `truncate_tool_output` (`\n[truncated]`),
  `message_to_text` (`[User]:` / `[Assistant]:` / `[Assistant reasoning]:` /
  `[Assistant tool call]:` / `[Tool result]:`), `build_recent_context_text`
  (newest non-user exchanges within budget, never user messages, bounded by the
  last user boundary), `flatten_and_drop_oldest` (`[N older exchange(s)
  omitted]`).
- C4. `compaction_footer.rs`: `render_state_reminder` (`## State at Compaction`,
  goal line with one-line clipped objective + turn count, todo counts line,
  background tasks line, 2000-char cap with `(state reminder truncated)`),
  `render_context_recovery_pointer` (`## Context Recovery` template with
  wire path + window line ranges + next-window start), `render_subagent_snapshot`
  (`## Subagents Before Compaction`, 8 entries / 120-char descriptions /
  4000-char cap, resume note), `one_line` heading-forgery guard.
- C5. `compaction_files.rs`: `RecentlyTouchedFilesTracker` (Read/ReadMediaFile →
  read, Write/Edit/NotebookEdit/ApplyPatch → write; failures ignored; write
  wins over a later read; bounded 64; most recent first), `select_restorable_files`,
  `fence_for` (backtick fence longer than any run), `render_restored_files`
  (`## Files Touched Before Compaction`, `### path (truncated)`, omission note),
  `restore_recently_touched_files` (per-file/total char caps, per-path failure
  budget).
- C6. `compaction_clear.rs` + `compaction_micro.rs`: `ToolResultClearer` (old
  stale tool-result clearing before a request: 0.5 trigger ratio, keep 20k /
  15% min, min keep 3 results, min 250 tokens/result, 10k / 5% batch floor,
  `[Earlier tool result cleared to save context: Name(args) returned about N
  tokens. Run the tool again if you need this output.]`), and
  `microcompact_context` (evict old tool results to the target while
  protecting the newest 12 messages + newest 4 user messages; per-tool
  placeholder `[older Read result evicted by microcompaction: re-read path if
  needed]`, custom placeholder supported; reports `evicted_reads`; age-gated
  `stale_message_indices`).
- C7. `compaction_instr.rs`: the full old `compaction-instruction.md` template
  with `${custom_instruction_block}`; `render_compaction_instruction` appends
  `Optional user instruction:`; `summary_has_required_headings`.
- C8. `compaction.rs` engine: `compact_session_with` runs the summary request
  loop — pre-shrink to the window budget, retry on empty/failed response
  (max 5 attempts) with overflow shrink → flatten → drop-oldest, then
  post-processes (appends the live todo list as `## TODO List`), builds the
  recovery footer (extra sections + state reminder + journal pointer with wire
  ranges from the previous `compaction_applied`), builds the recent context
  and the handoff shape, and records `compaction_applied` +
  `compaction_completed` (or `compaction_cancelled` on failure). Token
  accounting includes request overhead (system prompt + inline tool specs).
  `tokens_before`/`tokens_after` use the old request basis.
- C9. `compaction_env.rs`: `model_window_for_alias` (models.dev cache lookup:
  exact provider/model, `:suffix` stripping, suffix match, any-provider
  fallback), `journal_path`, `request_overhead`, `build_recovery_sections`
  (restored touched files + subagent snapshot), `should_auto_compact`.
- C10. `compaction_runtime.rs`: `touched_files_from_events` (replay
  `tool_call`/`tool_result` pairs), `request_projector` (microcompaction +
  stale tool-result clearing applied to a clone of the request history; the
  durable history is unchanged), `window_tokens`, `auto_compaction_due`
  (auto enabled + over trigger + new activity since the last compaction),
  `maybe_auto_compact` (runs the engine before a turn with `source: "auto"`).
- C11. Runtime wiring (`runtime.rs`): auto-compaction before each prompt;
  `AgentConfig.project_request` (new `RequestProjector` type alias) runs the
  request projection in `turn.rs` on a clone before each model call.
- C12. `runtime_history.rs`: `compaction_applied` with `compacted_count`
  rebuilds the handoff shape from the pre-compaction history; legacy payloads
  keep the summary-only message. Real user prompts survive compaction verbatim.

## TUI compaction

- U1. `CompactionView` transcript kind (phase running/complete/cancelled,
  instruction, summary, tokens before/after) + `compaction_ui.rs` rendering
  (old `CompactionComponent`): `● Compacting context…` with a 500ms blink and
  ` · Tip: <tip>` while running, `● Compaction complete (X → Y tokens)`
  (success) with `(Ctrl-O to show|hide compaction summary)` when a summary
  exists, `● Compaction cancelled` (warning); the instruction renders dim under
  the header; the summary renders dim only when expanded (Ctrl+O).
- U2. `/compact [instruction]` (`compaction_live.rs`): refuses while a turn is
  streaming (`Cannot /compact while streaming — press Esc or Ctrl-C first.`) or
  already compacting (`Cannot /compact while compacting — wait for compaction
  to finish first.`); adds the running block and runs the SDK compaction on a
  worker thread; `tick_compaction` settles the block from the durable events
  (complete with tokens + summary, or cancelled/failed), updates
  `context_tokens` to `tokens_after`, and drains one queued message.
- U3. Esc / Ctrl+C cancel a running compaction (block becomes cancelled).
- U4. Busy semantics: while compacting, input queues with the old hint
  `↑ to edit · will send after compaction`; idle-only commands (`/new`,
  `/clear`, `/sessions`, `/resume`, `/fork`, `/undo`, `/swarm`, `/plan clear`)
  report `Cannot /<name> while compacting — wait for compaction to finish
  first.`; the activity pane is hidden while compacting.
- U5. Auto-compaction events project a visible block: `compaction_started`
  adds a running block (when no manual run is active) with the working tip,
  `compaction_applied` updates it to complete and updates the context meter,
  `compaction_cancelled` marks it cancelled. An auto block also counts as
  `is_compacting()` (old `isCompacting` covers both sources): activity pane
  hidden, blink redraw, idle-only commands gated. Session replay hydrates
  completed/cancelled compaction blocks from `compaction_applied` /
  `compaction_cancelled` (the instruction is carried from the preceding
  `compaction_started`) and restores `context_tokens` from the latest
  `tokens_after`.
- U6. Old `CompactionComponent` parity details: the block omits the global
  footer `ctrl+o expand` hint (`omitsExpandHint` — the block has its own
  inline `(Ctrl-O to show compaction summary)` hint); the running bullet blinks
  every 500 ms and the event loop wakes for the blink boundary
  (`animation_timeout_ms`); with `toolOutputExpanded` already on, the block
  renders expanded (v2 shares `expand_thinking`); the header repaints with the
  active palette on every render.

## Tests

- `crates/config/src/compaction.rs` (3 unit): defaults, per-field overrides,
  blank model/zero keep fallback.
- `crates/sdk/tests/compaction_core_units.rs`, `compaction_handoff_units.rs`,
  `compaction_files_units.rs`, `compaction_footer_units.rs`,
  `compaction_clear_units.rs`, `compaction_units.rs`: the old unit cases
  (strategy, handoff shape/elision, recent context/flatten, state reminder,
  recovery pointer, subagent snapshot, touched files/restoration, tool-result
  clearing, microcompaction, instruction/pre-shrink/auto trigger).
- `crates/sdk/tests/compaction.rs` (4 integration): manual handoff flow
  (events, todo append, footer, instruction, history shape), overflow retry
  with shrunk history, auto-compaction before a turn, auto disabled in config.
- `crates/tui/tests/compaction.rs` (6): block rendering phases + Ctrl+O
  summary, replay hydration, compacting refusals + Esc cancel, queue hint,
  auto-compaction event projection (complete + cancelled).
- `crates/tui/src/compaction_ui.rs` (4 unit): header copy per phase.

## Not carried over

- Speculative/prepared compaction helpers from the old tree had no production
  callers (background compile/install state machine) and are not ported; the
  wire log rebuild + trigger-based auto compaction covers the behavior.
- Subagent snapshots render from an empty list until subagents exist in v2;
  the renderer and caps are in place.
