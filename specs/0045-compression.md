# 0045 — Compression thresholds, usage anchor & pluggable engine

Status: **0045a implemented 2026-12-29** — usage anchor, dual-layer thresholds,
small-window trigger math, per-model overrides and provider-overflow cooldown
complete. **0045b planned** — prune-before-summary, fallback summary, manual
`/compact` modes, pluggable `ContextEngine` and context-length cache.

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

### 0045b — Prune-before-summary, fallback summary, manual modes, context cache (planned)

- Order: prune old tool results first (no LLM call) → boundary selection using
  `protect_first`/`protect_last` → structured summary via chosen model; summary
  stream retries once on fallback chain; repeated stall ends with deterministic
  fallback summary; never commit prune outside fence; one overflow-triggered
  compaction before durable output.
- Minimal `ContextEngine` trait seam; manual `/compact` modes (`here [N]`,
  focus, `--preview`, `--aggressive`) across TUI/CLI; context-length cache with
  explicit override > provider-confirmed provenance > static table and failed
  probe cooldown.
