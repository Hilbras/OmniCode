# Loop resilience: retries, guards, dedupe and settlement

Status: implemented 2026-12-25/26 (W0-06 0018a, W0-07 0018b, W0-08 0018c).
Old/reference (behavior only): `.tmp/plan/archive/03-loop-resilience.md`,
`.tmp/plan/archive/24-opencode-harvest.md` (retry taxonomy).

## Requirements

### 0018a — Retry taxonomy & events

- R1. `providers::RetryClass` classifies failures into retryable (`rate_limit`,
  `provider_internal`, `transport_unsent`, `transport_unknown_delivery`, `incomplete_stream`)
  and terminal (`auth`, `invalid_request`, `schema`, `content_filter`, `unknown`);
  `ProviderError::retry_class`/`retry_after_ms` map HTTP status/body, egress errors and
  `IncompleteStream`; egress captures the `Retry-After` header
  (`classifies_http_errors_and_retry_after`, `egress_http_retry_after_header_is_parsed`).
- R2. `ModelCallFailure` encodes class/message/retry_after/partial events over the string
  `TurnHooks::model_call` error channel and decodes them losslessly (plain strings fall back to
  message classification) (`encodes_and_decodes_structured_failures`).
- R3. `RetryPolicy` = initial attempt + at most 4 retries; jittered exponential backoff
  (base 500 ms, cap 8000 ms, 50–100% jitter when enabled) raised to any longer provider retry
  delay (`backoff_is_exponential_jittered_and_respects_provider_delay`,
  `backoff_respects_provider_retry_delay`).
- R4. Pre-durable retryable failures retry in the same logical step: one `turn_step`, no extra
  step allowance (`max_steps` still counts logical steps), no assistant message before success;
  every retryable class succeeds after one retry (`pre_durable_retry_classes_keep_logical_step_and_succeed`).
- R5. Post-durable incomplete streams preserve partial output: a partial assistant message
  (`partial: true`, own `id`) is emitted and pushed to history, a synthetic continuation user
  message is appended (durable `reminder_injected {source:"continuation"}`), and the retry
  continues under the same step/retry budget with a new assistant message id
  (`post_durable_incomplete_stream_preserves_partial_and_continues`,
  `incomplete_sse_stream_is_preserved_continued_and_retried`).
- R6. A provider rejection of the continuation triggers one immediate full-context rebuild
  (partial + continuation removed, original request retried) with no `retry_scheduled` event;
  history ends clean on success
  (`continuation_rejection_rebuilds_full_context_once_without_scheduled_retry`).
- R7. `retry_scheduled` is a durable event kind; payload is
  `{attempt, at, error_class, delay_ms, step, durable}`. Budget exhaustion makes 5 attempts and
  4 events (attempts 1..4). Successful activity resets the retry budget for the next logical step
  (`retry_budget_is_initial_plus_four`, `later_activity_clears_retry_state_for_the_next_step`).
- R8. Terminal classes never retry: one request, no `retry_scheduled`, note with
  `phase:"model"` + `error_class`. A content-filter finish maps to `StopReason::ContentFilter`,
  keeps partial assistant text visible, and settles as `TurnOutcome::ContentFilter`
  (`terminal_classes_do_not_retry`, `content_filter_finish_is_terminal_and_keeps_partial_text`).
- R9. Adapters detect incomplete streams (OpenAI Chat/Responses, Anthropic, Google) when output
  arrived without a terminal marker and return `ProviderError::IncompleteStream` after streaming
  partial deltas; content-filter finish reasons map across wires.

### 0018b — Loop guards & `[loop_control]`

- R10. `[loop_control]` config section (`crates/config/src/loop_control.rs`) carries `max_steps`,
  retry knobs, stall/repeat/text-loop caps and `max_output_tokens`; absent fields fall back to
  pinned defaults, TOML parsing rejects unknown fields, and non-blank env overrides
  (`OMNICODE_MAX_STEPS`, `OMNICODE_RETRY_*`, `OMNICODE_STALL_GUARD`, `OMNICODE_REPEAT_BREAKER`,
  `OMNICODE_TEXT_LOOP_*`, `OMNICODE_MAX_OUTPUT_TOKENS`, …) win; blank/malformed values are
  ignored; section merges through config layers (`defaults_are_pinned`,
  `section_values_override_defaults`,
  `env_overrides_win_and_blank_or_malformed_values_are_ignored`,
  `toml_table_parses_and_unknown_fields_are_rejected`).
- R11. `agent::limits` pins all defaults in one table (`limits_table_is_pinned`) and mirrors the
  config defaults; the SDK runtime maps `ResolvedLoopControl` onto `AgentConfig.max_steps`,
  `RetryPolicy` and `GuardConfig`.
- R12. Stall guard: conservative intent-ack detection (finalized markers suppress; >1200 chars
  ignored) nudges a tool-less open progress note at most `stall_cap` (2) times by injecting a
  durable `reminder_injected {source:"stall"}` row and continuing the turn; disabling
  (`stall_guard=false` / `OMNICODE_STALL_GUARD=0`) makes the first response complete
  (`detects_open_progress_notes_but_not_final_answers`,
  `stall_guard_nudges_intent_ack_at_most_twice_then_completes`).
- R13. Repeat breaker fingerprints `name + args`: a streak of 2 injects a `repeat_breaker`
  reminder (after the tool result, keeping alternation), a streak of 4 hard-stops before
  executing the repeated call with `TurnOutcome::GuardStopped`, a `guard_stopped
  {guard:"repeat_breaker"}` event and no extra tool execution; disabling the breaker lets the
  turn hit `MaxSteps` (`reminder_then_hard_stop_on_repeated_fingerprint`,
  `repeated_tool_call_reminds_then_hard_stops`, `repeat_breaker_can_be_disabled`).
- R14. Text-loop detector: bounded n-gram window detects identical assistant text across steps or
  a phrase repeated ≥3 times inside one response; first signal injects a `text_loop` reminder,
  second hard-stops with `GuardStopped` (`detects_repeated_phrase_and_identical_steps`,
  `repeated_text_loop_reminds_then_stops`).
- R15. Runaway output: warns once at ≥80% of `max_output_tokens` with a `runaway` reminder and
  hard-stops at 100% with `GuardStopped` (`escalates_remind_then_stop_once`,
  `runaway_output_reminds_at_80_percent_then_stops_at_cap`).
- R16. Stagnation counter tracks consecutive no-progress turns toward a 3-turn limit and resets on
  progress (`counts_no_progress_turns_and_resets_on_progress`); progress tools reset it in the
  loop.
- R17. `TurnOutcome::GuardStopped` (`guard_stopped`) settles guard stops; `guard_stopped` event
  payload `{guard, reason}` lives in the turn events.

### 0018c — Dedupe, truncation, settlement & durable tool identity

- R18. Read-only tool calls with the same canonical `(name, args)` are deduped within a batch and
  across steps of one turn, returning the cached result with `cached: true`; mutating tools are
  never deduped; the scheduler locks conflicting calls in consistent index order (no deadlock)
  (`caches_by_canonical_name_and_args`, `dedupe_read_only_across_steps_never_mutating_and_event_identity`).
- R19. Per-tool output overrides truncate head+tail with a middle omission marker to at most the
  tool's `max_output_bytes` (default 50k chars); the full output spills to managed storage
  (`<home>/tool-spills/<blake3>`) and the `tool_result` event carries `output_path`/`truncated`;
  spill write failure becomes an operational error result; native media payloads are untouched;
  metadata fields are bounded independently; blocks carry the truncated output
  (`long_output_keeps_head_and_tail_with_spill`, `writes_and_reads_content_addressed_spill`,
  `write_failure_is_an_error`, `truncation_spills_head_and_tail_to_managed_path_and_fails_loudly`).
- R20. `TurnOutcome` is `Completed|MaxTokens|ContentFilter|MaxSteps|GuardStopped|StoppedByTool|
  Cancelled|Failed`; every turn emits exactly one settlement note with `turn_outcome` for
  completed, failed, cancelled, max-steps, max-tokens, guard-stopped and stopped-by-tool
  (`exactly_one_settlement_for_completed_failed_cancel_max_steps`,
  `exactly_one_settlement_for_guard_stopped_and_stopped_by_tool`).
- R21. Durable tool identity: the `tool_call` event is persisted before side effects; `tool_call`
  and `tool_result` events carry `assistant_message_id` + `call_id`; results publish in request
  order after batched eager/concurrent execution
  (`dedupe_read_only_across_steps_never_mutating_and_event_identity`).
- R22. Drain-start orphan reconciliation appends a failed `tool_result` (`orphan: true`,
  `is_error: true`, original `assistant_message_id`) for every durable `tool_call` without a
  matching result, is idempotent, and runs at `run_prompt` entry
  (`stale_calls_are_marked_failed_and_resolved_calls_ignored`,
  `stale_tool_calls_are_reconciled_as_failed_once`, `completed_calls_are_not_reconciled`).
- R23. `ToolResult` gains `cached: bool` (serde default); existing truncation wrapper remains for
  legacy callers while agent paths use the strict spill-checked variant.

## Tests

- `crates/providers/src/error.rs` unit tests: classification, retry-after parsing, encode/decode.
- `crates/providers/src/cache_plan.rs`, etc.: existing wire tests stay green with incomplete
  stream detection.
- `crates/agent/src/retry.rs` unit tests: backoff/jitter/provider delay, partial detection.
- `crates/agent/tests/retry.rs`: pre-durable classes, terminal classes, budget, provider delay,
  post-durable continuation, continuation rejection rebuild, content filter, per-step reset.
- `crates/sdk/tests/retry.rs`: mock SSE incomplete stream preserved + continued + durable
  `retry_scheduled`.
- `crates/session/src/meta.rs`: same-millisecond session id uniqueness fix (counter-mixed suffix)
  keeps parallel test runs deterministic.
- `crates/agent/src/{limits,stall,repeat,text_loop,runaway,stagnation}.rs` unit tests: pinned
  limits, intent-ack detector, repeat decisions, bounded n-gram detector, runaway escalation,
  stagnation counter.
- `crates/agent/tests/loop_guard.rs`: repeated tool call reminder→GuardStopped, repeat breaker
  disabled, repeated-text stop, stall nudge cap + disable, runaway 80%/cap escalation.
- `crates/config/src/loop_control.rs` unit tests: defaults, section overrides, env override matrix
  with blank/malformed handling, TOML parse/unknown-field rejection.
- `crates/tools/src/{spill,dedupe,truncate}.rs` unit tests: content-addressed spill/read, canonical
  dedupe key, head+tail truncation with spill and native-media passthrough.
- `crates/agent/tests/tool_results.rs`: cross-step/read-only dedupe vs mutating execution, event
  identity (`assistant_message_id` + `call_id`, tool_call before result), head+tail spill path +
  read-back, spill failure operational error, media untouched.
- `crates/agent/tests/settlement.rs`: exactly one settlement note for completed/failed/cancelled/
  max-steps/max-tokens/guard-stopped/stopped-by-tool.
- `crates/sdk/tests/orphan.rs`: drain-start orphan reconciliation idempotence and history result.

## Out of scope

- Full durable inbox/execution claims and recovery (spec 0050, W1-16); W0-08 reconciles stale
  durable tool calls only.
- Read's own bounded read budgets (managed by the Read tool, not re-truncated).
