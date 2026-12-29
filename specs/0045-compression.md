# 0045 — Compression thresholds, usage anchor & pluggable engine

Status: **0045a–0045b implemented 2026-12-29** — usage anchor, dual-layer
thresholds, prune-before-summary, fallback summary, manual `/compact` modes,
`ContextEngine` seam, overflow single-retry and context-length cache complete.

Behavior reference: Hermes `agent/usage_anchor.py`,
`agent/context_compressor.py` trigger math and `gateway/run_turn_hygiene.py`
(rewritten in Rust, not ported).

## Requirements

### 0045a — Usage anchor + dual-layer compression thresholds

- R1. Usage token helpers (`crates/providers/src/types.rs`):
  `Usage::prompt_tokens()` = `input_tokens + cache_read_tokens +
  cache_write_tokens`; `Usage::context_tokens()` = prompt + completion.
- R2. Usage anchor (`crates/sdk/src/usage_anchor.rs`): `UsageAnchor
  {prompt_tokens, completion_tokens, content_fingerprint, message_count, ts}`
  persisted as `note {usage_anchor: {...}}` after provider turns (latest
  `assistant_message` with non-zero usage; `persist_from_events` is a no-op for
  an identical anchor or a response without usage). An anchor is also derived
  from the latest assistant response with usage when no persisted note exists.
  The fingerprint is BLAKE3 over canonical JSON of the priced history prefix;
  a persisted anchor is authoritative and fails closed when the prefix no
  longer matches (no fresh derived anchor is substituted). Anchored tokens =
  `prompt_tokens + completion_tokens + estimate_tokens(messages appended after
  message_count)`. Survives restart/reload because it lives on the wire log.
- R3. Clear boundaries: `compaction_applied`, `compaction_completed`,
  `compaction_reset`, `native_compaction`, `session_undone`, `session_forked`,
  and `note {usage_anchor: null}`. `clear_usage_anchor(handle)` appends the
  explicit null note for reset/native-compaction paths.
- R4. Dual-layer gate (`crates/sdk/src/compaction_thresholds.rs`):
  - Agent compressor layer: default ratio `0.50`; per-model overrides under
    `[compaction.models]` (key is a model substring, optionally
    `"<provider>:<substring>"`; longest match wins, provider-scoped breaks
    ties, scope filters other providers, invalid ratios are rejected).
  - Gateway/session hygiene layer: ratio `0.85` (safety net), only when the
    history has at least 4 messages (`HYGIENE_MIN_HISTORY`), using the same
    anchor-or-heuristic token figure.
  - Token sources: `TokenSource::Anchor` when the anchor is valid, else
    `TokenSource::Heuristic` (whole-history estimate). Anchor figures never
    defer. Heuristic figures at/over the agent threshold defer one request for
    provider evidence via `should_defer_preflight_to_real_usage` unless:
    right after compaction with no assistant response yet (wait one request),
    the provider was proven to omit usage (heuristic fallback stays), or the
    last real usage reading already met the threshold.
  - `evaluate_gate` returns one `CompressionGate {due, layer, tokens, source,
    agent, hygiene, deferred, cooldown}`; a deferred agent layer still lets the
    hygiene layer fire at its higher threshold.
- R5. Trigger math and small-window rules: `effective_trigger_ratio` raises the
  ratio to at least `0.75` for windows under `512_000`; `threshold_tokens` =
  `floor(window * effective_ratio)` floored at `min_context` (default
  `64_000`), with the floor capped at 85% of the window when binding; a ratio
  resolving at/above the window maps to the 85% cap. Config defaults:
  `protect_first = 3`, `protect_last = 20` (surfaced on `TriggerThreshold` and
  `protected_bounds(message_count, first, last)` for boundary selection).
  `[compaction]` adds `trigger_ratio`, `hygiene_ratio`, `models`,
  `protect_first`, `protect_last`, `min_context`, `overflow_cooldown_secs` plus
  env overrides `OMNICODE_COMPACTION_TRIGGER_RATIO` /
  `OMNICODE_COMPACTION_HYGIENE_RATIO`; invalid values fall back to defaults.
- R6. Provider-overflow failure cooldown (`crates/sdk/src/compaction_cooldown.rs`):
  when a turn fails with a provider context-overflow error signature
  (`is_context_overflow_error`), `record_overflow_cooldown` appends
  `note {compaction_cooldown: {until_ms, seconds, reason: "provider_overflow",
  provider_proven: true, error}}` (default 300s; `0` disables).
  `active_overflow_cooldown(events, now)` returns only unexpired records;
  `evaluate_gate` blocks automatic compression while a cooldown is active and
  resumes after expiry; `compaction_completed` clears it;
  `clear_overflow_cooldown` appends an explicit null note when one is recorded.
- R7. Runtime wiring (`crates/sdk/src/compaction_runtime.rs`,
  `runtime_turn.rs`): `auto_compaction_due_for` evaluates the gate with the
  provider/model split from the session model alias and the current clock;
  `maybe_auto_compact_for` passes that alias; `record_turn_compaction_state`
  appends the overflow cooldown note on failed overflow turns and persists the
  usage anchor at turn end. Compaction boundaries clear the anchor; manual and
  auto compaction share the engine. `compaction_env::should_auto_compact` uses
  the default agent threshold math.
- Tests: `crates/config/src/compaction.rs` (defaults, overrides, invalid
  fallbacks, TOML parse of ratios/models/cooldown),
  `crates/sdk/tests/compaction_thresholds.rs` (anchor persist/reload/delta/
  clear/fingerprint fail-closed; defer-then-use-usage + provider-omits-usage +
  post-compaction latch; hygiene safety-net ≥4 messages; small-window trigger
  table + ratio precedence + protected bounds; overflow cooldown block/expiry/
  clear/disabled), existing `crates/sdk/tests/compaction.rs` flow (mock usage
  realistic for the anchor).

### 0045b — Prune-before-summary, fallback summary, manual modes, context cache

- R8. Prune-before-summary order (`crates/sdk/src/compaction_prune.rs`,
  `compaction_engine.rs`): before any summary model call, the engine's
  `prepare` deterministically replaces old middle tool results with compact
  stubs (`[tool result pruned: <name> returned <chars> chars (~N tokens, M
  lines); first line: "..."]`) using protected head/tail boundaries
  (`protected_bounds`, with one trailing message kept readable on small
  histories) and `PRUNE_MIN_TOKENS` (aggressive mode prunes down to 1 token
  with a 2-message tail and shorter preview). The input history is never
  mutated and pruning never emits events or calls a model; raw tool results
  are only shaped for the summary request, and pruning is committed only
  through the `compaction_applied` fence. `compaction_started`/`applied`
  payloads carry `pruned_tool_results`, `pruned_tokens` and `engine`.
- R9. Summary retry + deterministic fallback (`crates/sdk/src/compaction_summary.rs`,
  `compaction_fallback.rs`): the local fallback chain is the configured
  `[compaction].model` (or session model) then the session model when
  different (same model is retried once in place); each failure shrinks the
  request once (`pre_shrink_history`, then `reduce_compact_on_overflow` /
  `flatten_and_drop_oldest` / oldest-drop) before the single fallback retry.
  Repeated failure/stall/empty summary ends with a deterministic structured
  fallback summary (`## Objective`, `## Requirements`, `## Decisions`,
  `## Work State`, `## Next Move`, `## Relevant Files`, `## Important
  Context`) derived from preserved history instead of erroring;
  `compaction_applied` records `fallback: true`, `summary_attempts`,
  `summary_error`, or `summary_model`.
- R10. Pluggable `ContextEngine` trait seam
  (`crates/sdk/src/compaction_engine.rs`): `name()`, `prepare(history,
  config, aggressive) -> PreparedCompaction`, `fallback_summary(history,
  instruction, reason) -> String`; `DefaultContextEngine` composes pruning
  and deterministic fallback; `compact_session_with_engine` accepts a custom
  engine and records its name in the lifecycle payloads (plugin selection
  later).
- R11. Manual `/compact` modes (`crates/sdk/src/compaction_modes.rs`,
  `session_context.rs`, TUI `compaction_live.rs`, CLI `session compact`):
  one parser handles flags anywhere (`--preview`/`--dry-run`/`--dryrun`,
  `--aggressive`), boundary form `here [N]` / `up to here [N]` (default 2
  exchanges, clamped 1..=100) and focus text. `here N` splits history at the
  earliest of the newest N real-user exchanges (`tail` kept verbatim; empty
  tail falls back to full compaction) and rejoins compressed head + tail by
  merging same-role user/assistant seams. Manual requests carry
  `partial`/`keep_last`/`aggressive`/`instruction` through
  `SessionHandle::compact_request`; `compact_session(handle, config,
  instruction)` remains the full-request compatibility wrapper. `--preview`
  returns `CompactPreview` lines (no worker, no events, history untouched);
  `--aggressive` omits recent context and uses stronger pruning. Partial
  compaction records `verbatim_tail` in `compaction_applied`; history
  reconstruction slices the head by `compacted_count` and rejoins the tail.
  TUI keeps the running/cancel/busy gates, renders preview lines as an info
  entry, and dispatches non-preview requests through the worker. CLI
  `omnicode session compact <id> [here N ... | --preview | --aggressive |
  focus ...]` uses the same parser.
- R12. Context-length cache (`crates/sdk/src/context_lengths.rs`):
  `<home>/cache/context-lengths.json` version 1 holds `entries` (tokens,
  source `explicit|provider|static`, provenance, updated_at_ms) and `probes`
  (failed_at_ms, error). Resolution precedence: config
  `[model].context_window` / explicit cache entry (`source = explicit`) >
  provider-confirmed entry with provenance > static table (models.dev limits
  cache, then built-in substrings such as `claude-sonnet-4` 200K,
  `gpt-4.1` 1M). Writes are atomic (`tmp` + rename) and preserve explicit
  entries and other entries/provenance; `record_provider_confirmed` never
  downgrades an explicit entry and clears the probe failure.
  `probe_with(home, alias, now_ms, probe)` enforces a 5-minute failure
  cooldown (`PROBE_COOLDOWN_MS`) without calling the closure while active,
  records failures, and stores successful probes as
  `source = provider, provenance = provider:probe`. Compaction
  `window_tokens`, manual compaction window lookup and TUI context-meter
  refresh resolve through this cache.
- R13. Overflow-triggered compaction (`crates/sdk/src/compaction_overflow.rs`,
  `runtime_turn.rs`): when a turn fails before any durable model/tool output
  (`assistant_message`/`tool_call`/`tool_result`) with a provider
  context-overflow error, the runtime performs exactly one compaction
  (`source = "overflow"`), rebuilds history from the compacted events and
  retries the turn once. A second overflow in the same turn is terminal (no
  second compaction) and records the provider-overflow cooldown note from
  0045a; successful retry completes without cooldown.
- Tests: `crates/sdk/tests/compaction_modes.rs` (parser flags/here/focus/
  clamp/display, partial split/rejoin, preview pure + lines),
  `crates/sdk/tests/compaction_pipeline.rs` (prune-before-summary order +
  raw output not sent + no model call for prune, deterministic fallback +
  epoch reset, custom `ContextEngine`, partial tail rejoin + aggressive),
  `crates/sdk/tests/compaction_overflow.rs` (single overflow retry with
  compacted history, second overflow terminal + cooldown),
  `crates/sdk/tests/context_lengths.rs` (precedence/provenance/atomic
  writes, probe 5-minute cooldown), `crates/tui/tests/extra_cmds.rs` (preview
  no mutation, here+aggressive modes), `apps/cli/tests/session_compact.rs`
  (shared parser preview/apply), existing compaction flow tests.
