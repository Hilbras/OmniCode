# Message-shape invariants

Status: implemented 2026-12-26 (`crates/agent/src/message_shape.rs`,
`crates/agent/src/{lib,turn}.rs`, `crates/sdk/src/{runtime_history,runtime}.rs`,
`crates/protocol/src/event.rs`).
Old/reference (behavior only): `.tmp/plan/archive/23-hermes-harvest.md` (M1/M2/M3),
`.tmp/plan/archive/24-opencode-harvest.md` (steer boundaries).

## Requirements

- R1. `normalize_message_shape` drops empty messages, merges adjacent same-role messages
  (User/System text joined with `\n\n`, tool results grouped into one Tool message, Assistant
  blocks appended) and `assert_message_shape` panics on any remaining violation (adjacent
  same-role, empty message, tool_result outside Tool, non-tool_result in Tool)
  (`normalize_merges_same_roles_and_groups_tool_results`,
  `assert_message_shape_panics_on_adjacent_same_roles`).
- R2. `build_request` normalizes the canonical history and asserts the shape; the turn loop also
  normalizes/asserts after `project_request` so projected requests stay alternating
  (`normalize_merges_same_roles_and_groups_tool_results`,
  `long_turn_with_steer_reminders_alternates_and_matches_history`).
- R3. `/steer` drains are appended as one standalone user row after the previous tool result (or
  final answer); multiple steers merged; the loop emits a durable `steer_delivered {text}` event
  at delivery time. `history_from_events` reconstructs steer rows from `steer_delivered` (and
  ignores `prompt_steered` when any delivery exists; legacy logs without it still replay
  `prompt_steered`) (`history_normalizes_reminders_steer_and_compaction_requests`,
  `long_turn_with_steer_reminders_alternates_and_matches_history`).
- R4. Injection matrix: date, todo and goal reminders are persisted as durable
  `reminder_injected {source, text}` events before the instruction sync and ride user messages
  (merged with the promoting user row by shape normalization); todo keeps its `note` event for
  stale-reminder counting; plan reminders remain in the system prompt built before delivery
  (spec 0017); skill activation rides the Skill tool result. No synthetic user message is
  injected mid-loop other than the standalone steer row.
- R5. Turn-scoped reminders: `history_from_events` renders only `reminder_injected` events at or
  after the latest `prompt_submitted`, so an earlier turn's reminder never repeats in a later
  request (`history_normalizes_reminders_steer_and_compaction_requests`,
  `date_reminder_is_not_repeated_within_the_same_day`).
- R6. Compaction handoff rows stay verbatim in `history_from_events` (spec 0015 handoff shape);
  request assembly normalizes them into a strictly alternating shape before the model call
  (`history_normalizes_reminders_steer_and_compaction_requests`).
- R7. For a scripted long turn with steer + date/todo/goal reminders, every captured provider
  request has no adjacent same-role messages, the last request equals
  `history_from_events(events before the final assistant response)` (persisted history == live
  request), and no extra user row appears mid-loop (`long_turn_with_steer_reminders_alternates_and_matches_history`).

## Tests

- `crates/sdk/tests/message_shape.rs`: normalization/grouping/assert helper, history replay for
  reminders/steer/compaction shape, reminder turn scope.
- `crates/sdk/tests/message_shape_long_turn.rs`: mock-provider long turn with steer + durable
  reminders; role alternation on every request, request == reconstructed history, no synthetic
  mid-loop user row.

## Out of scope

- Cron deliveries own their session (documented; implemented with `crates/cron` in W1-07).
- Compaction handoff message selection changes (spec 0015 preserved).
