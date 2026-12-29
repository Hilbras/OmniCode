# 0046 — Auxiliary model routes, credential pool & fallback ladder

Status: **0046a–0046b implemented 2026-12-29** — auxiliary task routes, pins,
observer hooks, multi-key credential pool, rotation/cooldown/backoff, health
probe, stream watchdog and ordered fallback ladders complete.

Behavior reference: Hermes `agent/auxiliary_task_config.py`,
`agent/auxiliary_client.py`, `agent/auxiliary_hooks.py`,
`agent/auxiliary_stream_watchdog.py`, `agent/auxiliary_rate_limit_backoff.py`,
`agent/auxiliary_health.py`, `agent/credential_pool.py` and
`agent/title_generator.py` (rewritten in Rust, not ported).

## Requirements

### 0046a — Task routes, pins & observer hooks

- R1. Task identity and route rule (`crates/providers/src/auxiliary.rs`,
  re-exported from `omnicode_providers`): `AuxTask` has six slots —
  `compression`, `title`, `search_summary`, `vision`, `curator`,
  `memory_consolidation` (`ALL`, `as_str`, `parse`, snake_case serde).
  `AuxRouteOverride {provider, model, base_url, effort}` resolves to
  `ResolvedAuxRoute {task, kind, provider, model, base_url, effort}` via
  `resolve_aux_route`. `kind` is `Pinned` when the block pins a non-empty
  non-`auto` provider, a non-empty model or a non-empty base URL; otherwise
  `Auto`. Pinned fields travel as a unit: omitted provider/model/effort fields
  fill from the main model, `provider = "auto"` or blank placeholders mean
  "follow main", and an effort-only override stays on the auto route with the
  task's effort.
- R2. Config (`crates/config/src/auxiliary.rs` + `Config.auxiliary`):
  `[auxiliary.<task>]` accepts `provider`, `model`, `base_url`, `effort`,
  `fallback_chain` (`[[auxiliary.<task>.fallback_chain]]` entries with
  `provider`, `model`, optional `base_url`/`effort`) and `fallback_to_main`
  (bool, default true). Unknown fields and unknown task tables are rejected by
  `deny_unknown_fields`. Global/project layers merge per task and per set
  field (higher layer set values, including blank/`auto` placeholders, win;
  fallback chains replace as a list); the managed layer replaces the whole
  section. Empty task tables are omitted when serializing.
- R3. SDK route resolution (`crates/sdk/src/runtime_config.rs`,
  `crates/sdk/src/auxiliary_ladder.rs`):
  `resolve_aux_runtime(config, home, task) -> ResolvedAuxRuntime {task, kind,
  runtime}` resolves the main provider/model/effort from `[model]` (splitting
  `provider/model` aliases), applies `[auxiliary.<task>]`, and resolves
  credentials/auth/wire/egress through the same rules as the main runtime.
  `base_url` overrides the provider endpoint (loopback/private override URLs
  get local egress policy; auth/key still come from the provider entry or
  preset). A pinned unknown provider with only `base_url` uses no-auth mode
  when no entry/preset exists; known providers still fail closed on missing
  keys. `resolve_aux_ladder` applies the fallback plan (R11);
  `resolve_aux_explicit_route` resolves one fallback entry; re-exported from
  `runtime_config` for callers and tests.
- R4. Shared auxiliary call funnel (`crates/sdk/src/auxiliary.rs`):
  `call_aux(handle, task, route_kind, runtime, provider, request)` runs one
  complete provider request through a task-scoped provider (`aux:<task>`) and
  emits observer-only ephemeral events (`seq = 0`, `on_event` subscribers)
  with exact kinds `pre_auxiliary_call` / `post_auxiliary_call`.
  - `pre` payload: `aux_task`, `request_id` (`aux-<pid>-<counter>`), `provider`,
    `model`, `base_url`, `route` (`pinned|auto`), `streaming`, `started_at`,
    `message_count`, `tool_count`, `max_tokens`.
  - `post` payload repeats the base fields plus `ended_at`, `duration_ms`,
    `error`/`error_type` (`null` on success; `provider_error` for general
    provider failures, `credential_pool_exhausted` when every key is cooling
    or failed, `stream_stalled` for watchdog timeouts), `finish_reason`,
    `response_model`, `usage` (`input_tokens`, `output_tokens`,
    `cache_read_tokens`, `cache_write_tokens`, `prompt_tokens`,
    `context_tokens`), `assistant_content_chars` and
    `assistant_tool_call_count`; the post event fires on every completed
    attempt (success or error).
  - Observer delivery is fail-open: a panicking subscriber is caught and never
    changes the call result. Auxiliary calls never run main-loop hooks or
    record `hook_decision` events (compaction's own `PreCompact`/`PostCompact`
    lifecycle hooks remain around the compaction run).
- R5. Title generation (`crates/sdk/src/auxiliary.rs`,
  `runtime_turn.rs`, `crates/session/src/meta_ops.rs`): when an explicit
  `[auxiliary.title]` block is present (any field set), the first real user
  prompt tries the title ladder candidates in order through `call_aux`
  (`AuxTask::Title`, max 64 tokens, title-only system prompt). Output is
  normalized to one line (quotes/backticks/bold stripped, leading `Title:`
  removed, whitespace collapsed, capped at 200 chars) and applied through
  `SessionStore::apply_generated_title` without marking the title custom; it
  records `session_renamed {title, source: "auxiliary", aux_task: "title"}`.
  Generation is idempotent (existing auxiliary rename or a custom title skips
  it), only runs for the first real prompt (`synthetic`/`hidden` prompts
  ignored), and fails open to the deterministic auto-title when every
  candidate fails. An absent `[auxiliary.title]` block keeps the deterministic
  instant auto-title with no extra model call.
- R6. Compression routing (`crates/sdk/src/compaction_summary.rs`): summary
  target precedence is primary (pinned `[auxiliary.compression]` route →
  configured `[compaction].model` → per-session model override → auto route),
  then configured `[[auxiliary.compression.fallback_chain]]` entries in
  declared order, then the main/session model when `fallback_to_main` is true
  (default true). Duplicate provider/model/base_url targets are skipped; when
  only one target exists it is rebuilt for the existing in-place retry. If the
  primary route fails to resolve, fallback entries and the session/main model
  are still tried before compaction errors. Every attempt goes through
  `call_aux` with `AuxTask::Compression`, so each retry/fallback emits its own
  `pre/post_auxiliary_call` pair with the actual provider/model/route.
  `compaction_applied.summary_model` records the winning target alias
  (`<provider>/<model>`); up to 8 candidates are attempted, each failure still
  shrinking the summary request once before the deterministic fallback
  summary.
- R7. Other task slots (`search_summary`, `vision`, `curator`,
  `memory_consolidation`) resolve through the same config/ladder seam; their
  model callers land with their consuming features (search summary W2-08,
  vision/media, memory consolidation).

### 0046b — Credential pool, rotation, backoff, health, watchdog, ladder

- R8. Multiple credentials per provider (`crates/egress/src/creds.rs`,
  `crates/config/src/lib.rs`, `crates/sdk/src/runtime_config.rs`):
  `ProviderEntry.api_key_envs` lists additional env variables after
  `api_key_env` (when both are unset the preset key variable is used).
  Environment values may hold comma/newline separated lists; values are
  deduplicated in order. `CredentialStore` reads legacy single-string values
  and string arrays (`get_keys`); `set_keys` writes a single string for one
  key and an ordered array for multiple; `resolve_api_keys` resolves env keys
  first, then store keys. `ResolvedRuntime.provider` carries `api_keys` (the
  ordered pool) plus `api_key` (first key); `ProviderConfig` Debug redacts
  both key fields and `redact`/`ProviderError::redact` scrub every key value
  from messages and HTTP/egress error bodies.
- R9. Credential pool state (`crates/providers/src/credential_pool.rs`,
  `pool_policy.rs`): process-global pool scoped by `provider@base_url`.
  `sync_keys` preserves cooldown/failure state for retained keys. Selection is
  round-robin per `(provider scope, call scope)` so aux tasks (`aux:<task>`),
  children (`child:<id>`), `main` and `btw` rotate independently while sharing
  key health; first selection per scope starts at the first key. Redacted
  `PoolSnapshot`/`KeySnapshot` expose availability, cooldown remaining,
  failures and timestamps, never key values. `PoolPolicy` defaults:
  rate-limit cooldown 30s, server cooldown 10s, auth cooldown 5m (capped 5m),
  in-call retry-after cap 5s, backoff base 1s capped 4s, one same-key
  rate-limit retry, health TTL 60s; env overrides
  `OMNICODE_RATE_LIMIT_COOLDOWN_MS`, `OMNICODE_SERVER_COOLDOWN_MS`,
  `OMNICODE_RETRY_AFTER_CAP_MS`, `OMNICODE_RATE_LIMIT_BACKOFF_BASE_MS`,
  `OMNICODE_RATE_LIMIT_BACKOFF_MAX_MS`. `record_failure` applies cooldown for
  RateLimit (uses provider retry-after when present), ProviderInternal and
  Auth; `record_success` clears cooldown/failures.
- R10. Provider streaming rotation & typed exhaustion
  (`crates/providers/src/stream_pool.rs`, `adapter.rs`): every `Provider`
  streams through the pool. Failures before any emitted event rotate to the
  next healthy key for 429/5xx/auth; failures after partial output return
  immediately (no duplicate output). 429 rotates when another key is healthy;
  when all keys are cooling, one same-key backoff retry is allowed using
  `rate_limit_wait_ms` (declared retry-after ≤ cap, else exponential backoff
  base×2^(n-1) capped) before giving up; declared retry-after above the cap is
  never waited out. 5xx/auth rotate without waiting. Exhaustion returns typed
  `ProviderError::CredentialPoolExhausted {provider, attempts,
  retry_after_ms, last_error}` (retry class RateLimit; error redacted, keys
  never included). Non-key errors (invalid request/content filter/schema)
  return immediately; transport/incomplete-stream failures mark provider
  health and return for outer retry/fallback. Anonymous/no-key providers keep
  a single no-key attempt. `RetryClass`/`ProviderError::redact`/Error
  display remain the source of truth.
- R11. Ordered fallback ladder (`crates/providers/src/fallback.rs`,
  `crates/sdk/src/auxiliary_ladder.rs`): `FallbackEntry {provider, model,
  base_url?, effort?}`, `FallbackPlan {entries, include_main}`;
  `candidate_routes` preserves primary → entries → optional main route,
  skipping empty/invalid entries and deduplicating identical
  provider/model/base_url pairs. Config maps `fallback_chain` +
  `fallback_to_main` (default true) per task. `resolve_aux_ladder` returns
  resolved candidates in order, skipping unresolvable ones and erroring only
  when none resolve; title generation and compression use this ladder
  (compression keeps its legacy `[compaction].model` primary precedence and
  shrink-retry behavior, R6). `FallbackExhausted` is the typed all-candidates
  failure for ladder callers.
- R12. Health probe & stream watchdog (`crates/providers/src/health.rs`,
  `watchdog.rs`, `crates/egress/src/{client.rs,sse_stream.rs}`):
  `HealthTracker` records `mark_success`/`mark_failure` with TTL and exposes
  redacted `HealthSnapshot`s; the pool records provider endpoint health on
  successful/failed attempts. `probe(provider, timeout_ms)` (and
  `Provider::probe_health`) calls the models endpoint under a bounded timeout
  and returns `HealthProbe {healthy, latency_ms, error?}` with redacted
  errors. `EgressClient::with_stream_timeout` configures a per-stream idle
  watchdog (`SseStream`); comment/blank keepalive chunks do not extend the
  idle deadline. Timeout yields `EgressError::StreamStalled {timeout_ms}`,
  mapped to `ProviderError::StreamStalled {timeout_ms}` (retry class
  IncompleteStream, `error_type = "stream_stalled"`). Default idle window
  120s, env `OMNICODE_STREAM_IDLE_TIMEOUT_MS` (compat alias
  `OMNICODE_STREAM_WATCHDOG_MS`).
- R13. SDK scopes: `Provider::scoped` is applied per call: aux tasks
  `aux:<task>` (including `call_aux`), subagent children `child:<agent_id>`,
  main turn `main`, side questions `aux:btw`; per-scope cursors are keyed by
  provider endpoint scope so all callers share cooldowns/health without
  sharing rotation position.
- R14. Tests: `crates/egress/src/creds.rs` (legacy string + array keys, env
  list expansion/order, key redaction), `crates/config/src/auxiliary.rs` +
  `crates/config/tests/config.rs` (fallback_chain/fallback_to_main parse and
  merge, api_key_envs parse), `crates/providers/src/{auxiliary,fallback,
  health}.rs` (route rules, fallback ordering/dedupe + typed exhaustion,
  health windows), `crates/providers/tests/{credential_pool,pool_live,
  health_probe,errors}.rs` (rotation/cooldown/429 backoff/long retry-after/
  watchdog/health probe/redaction), `crates/sdk/tests/auxiliary_routes.rs`
  (env+store multi-key resolution, key-list Debug redaction, ladder order),
  `crates/sdk/tests/auxiliary_fallback.rs` (title fallback chain → main,
  `fallback_to_main=false`, compression fallback chain before main),
  `crates/sdk/tests/auxiliary.rs` (pinned/auto title, observer hooks, hook
  isolation + panicking observer, compression routing/fallback).
