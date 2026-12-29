# 0046 — Auxiliary model routes, credential pool & fallback ladder

Status: **0046a implemented 2026-12-29** — auxiliary task routes, pins, shared
observer funnel, title generation and compression routing complete.
**0046b planned** — credential pool, rotation/backoff, health, watchdog and
ordered fallback ladder.

Behavior reference: Hermes `agent/auxiliary_task_config.py`,
`agent/auxiliary_client.py::_resolve_auto_route`,
`agent/auxiliary_hooks.py` and `agent/title_generator.py` (rewritten in Rust,
not ported).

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
  `[auxiliary.<task>]` accepts only `provider`, `model`, `base_url`, `effort`
  (unknown fields and unknown task tables are rejected by
  `deny_unknown_fields`). Global/project layers merge per task and per set
  field (higher layer set values, including blank/`auto` placeholders, win);
  the managed layer replaces the whole section. Empty task tables are omitted
  when serializing.
- R3. SDK route resolution (`crates/sdk/src/runtime_config.rs`):
  `resolve_aux_runtime(config, home, task) -> ResolvedAuxRuntime {task, kind,
  runtime}` resolves the main provider/model/effort from `[model]` (splitting
  `provider/model` aliases), applies `[auxiliary.<task>]`, and resolves
  credentials/auth/wire/egress through the same rules as the main runtime.
  `base_url` overrides the provider endpoint (loopback/private override URLs
  get local egress policy; auth/key still come from the provider entry or
  preset). A pinned unknown provider with only `base_url` uses no-auth mode
  when no entry/preset exists; known providers still fail closed on missing
  keys. Main runtime resolution keeps its existing behavior.
- R4. Shared auxiliary call funnel (`crates/sdk/src/auxiliary.rs`):
  `call_aux(handle, task, route_kind, runtime, provider, request)` runs one
  complete provider request and emits observer-only ephemeral events
  (`seq = 0`, `on_event` subscribers) with exact kinds
  `pre_auxiliary_call` / `post_auxiliary_call`.
  - `pre` payload: `aux_task`, `request_id` (`aux-<pid>-<counter>`), `provider`,
    `model`, `base_url`, `route` (`pinned|auto`), `streaming`, `started_at`,
    `message_count`, `tool_count`, `max_tokens`.
  - `post` payload repeats the base fields plus `ended_at`, `duration_ms`,
    `error`/`error_type` (`null` on success, message/`provider_error` on
    failure), `finish_reason`, `response_model`, `usage`
    (`input_tokens`, `output_tokens`, `cache_read_tokens`,
    `cache_write_tokens`, `prompt_tokens`, `context_tokens`),
    `assistant_content_chars` and `assistant_tool_call_count`; the post event
    fires on every completed attempt (success or error).
  - Observer delivery is fail-open: a panicking subscriber is caught and never
    changes the call result. Auxiliary calls never run main-loop hooks or
    record `hook_decision` events (compaction's own `PreCompact`/`PostCompact`
    lifecycle hooks remain around the compaction run).
- R5. Title generation (`crates/sdk/src/auxiliary.rs`,
  `runtime_turn.rs`, `crates/session/src/meta_ops.rs`): when an explicit
  `[auxiliary.title]` block is present (pinned route or configured auto
  override), the first real user prompt triggers one title request through
  `call_aux` (`AuxTask::Title`, max 64 tokens, title-only system prompt).
  Modern route resolution applies (pinned provider/model/base_url/effort or
  auto main model). Output is normalized to one line (quotes/backticks/bold
  stripped, leading `Title:` removed, whitespace collapsed, capped at 200
  chars) and applied through `SessionStore::apply_generated_title` without
  marking the title custom; it records `session_renamed {title, source:
  "auxiliary", aux_task: "title"}`. Generation is idempotent (existing
  auxiliary rename or a custom title skips it), only runs for the first real
  prompt (`synthetic`/`hidden` prompts ignored), and fails open to the
  deterministic auto-title when config/route/provider/output fails. An absent
  `[auxiliary.title]` block keeps the deterministic instant auto-title with no
  extra model call.
- R6. Compression routing (`crates/sdk/src/compaction_summary.rs`): summary
  target precedence is pinned `[auxiliary.compression]` route → configured
  `[compaction].model` → per-session model override → auto route (main model
  with optional aux effort override). A non-empty session model different
  from the primary is the second fallback target; when it equals the primary
  the same route is resolved again for the existing in-place retry. If the
  pinned route fails to resolve (for example a missing key), the session/main
  model is tried before compaction errors. Every attempt goes through
  `call_aux` with `AuxTask::Compression`, so each retry/fallback emits its own
  `pre/post_auxiliary_call` pair with the actual provider/model/route.
  `compaction_applied.summary_model` records the winning target alias
  (`<provider>/<model>`); the existing shrink-once and deterministic fallback
  behavior is unchanged.
- R7. Other task slots (`search_summary`, `vision`, `curator`,
  `memory_consolidation`) resolve through the same config/resolver seam; their
  model callers land with their consuming features (search summary W2-08,
  vision/media, memory consolidation).
- Tests: `crates/config/src/auxiliary.rs` (parse fields, reject unknown
  fields/tasks, merge/reset), `crates/config/tests/config.rs` (layered merge
  and managed replacement), `crates/providers/src/auxiliary.rs` (task
  roundtrip, auto/pin/effort-only route rules),
  `crates/sdk/tests/auxiliary.rs` (route precedence/pin/auto and base_url
  override; pinned/auto title through mock providers with request-body model
  assertions and observer payload checks; one-shot/replacement title; hook
  isolation with configured main-loop hooks and panicking observer fail-open;
  pinned compression through aux provider with observer events and main
  provider unused; pinned compression failure falling back to main model with
  two observer pairs).

### 0046b — Credential pool, rotation, backoff, health, watchdog, ladder (planned)

- Multiple keys per provider (env/config list), key rotation, per-key cooldown
  on 429/5xx, rate-limit backoff, health probe, per-task/child key selection;
  keys never logged.
- Ordered fallback model chain per auxiliary task with optional main-model
  fallback; stream watchdog for stalled responses; typed exhaustion error.
- Tests with mock provider servers for rotation, cooldown/backoff, fallback
  order, watchdog and key redaction.
