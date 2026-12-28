# Prompt-cache discipline

Status: implemented 2026-12-25/26 (W0-01 0042a, W0-02 0042b, W0-03 0042c, W0-04 0042d).
Old/reference (behavior only): Hermes prompt-cache notes (`.tmp/plan/archive/23-hermes-harvest.md`),
opencode tool contract laws (`.tmp/plan/archive/24-opencode-harvest.md`).

## Requirements

### 0042a — Cache plan, stable tool schemas, final-step tool choice

- R1. `providers::cache_plan::plan_for` returns an active plan only for the Anthropic wire when
  enabled and the request is not one-shot; other wires get a disabled plan and unchanged bodies
  (`other_wires_are_unchanged_and_unsupported`, `cache_plan_module_is_exported`).
- R2. With a static system prefix (`\n\n# Environment` split), breakpoints are: both system halves
  (prefix end + system end) and the last 2 eligible messages, max 4 total; the split is lossless
  (`anthropic_static_prefix_marks_system_halves_and_last_two_messages`).
- R3. System without a static prefix: 1 system breakpoint + last 3 eligible messages; no system
  prompt: last 4 eligible messages (`anthropic_without_static_prefix_marks_one_system_and_last_three`,
  `anthropic_no_system_marks_last_four_messages`).
- R4. Shared TTL config (`5m` default, `1h` optional; env `OMNICODE_PROMPT_CACHE_TTL`, master switch
  `OMNICODE_PROMPT_CACHE=off`) is applied to every breakpoint; 1h adds the Anthropic extended-TTL
  beta header (`one_hour_ttl_is_shared_by_every_breakpoint`; header asserted by unit/type check).
- R5. One-shot requests (no tools, ≤1 user message, no assistant/tool messages) skip all markers
  (`one_shot_requests_skip_markers`).
- R6. LiteLLM-style routes (`litellm` in base URL or `:4000`) omit `role: tool` / `tool_result`
  part markers and exclude tool-result-only messages from breakpoint selection
  (`litellm_route_omits_tool_result_markers`).
- R7. Anthropic message breakpoints map canonical request indices onto rendered Anthropic messages
  (assistant blocks, user text, merged/orphan tool results) and mark the last markable content block
  (`anthropic_static_prefix_marks_system_halves_and_last_two_messages`,
  `litellm_route_omits_tool_result_markers`).
- R8. Tool schemas are emitted in canonical name-sorted order on every wire and across two builds the
  serialized bodies are byte-identical (`tool_schema_json_is_byte_identical_across_builds`,
  `schema_order_is_sorted_regardless_of_registration_order`,
  `builtin_registry_schema_is_byte_identical_across_builds`).
- R9. `ModelRequest.tool_choice = None` (auto/omit) keeps existing wire shapes; `Some(None)` keeps
  tools advertised and encodes `tool_choice: "none"` (OpenAI Chat/Responses),
  `{"type":"none"}` (Anthropic) and `toolConfig.functionCallingConfig.mode: "NONE"` (Google)
  (`tool_choice_none_is_encoded_on_every_wire`).
- R10. The agent marks the final step (`steps + 1 >= max_steps`) with `ToolChoice::None`, keeps the
  same non-empty sorted tool list, and discards tool calls returned by a provider that ignores the
  constraint (`final_step_advertises_tools_with_tool_choice_none`,
  `final_step_never_executes_tools_when_provider_ignores_tool_choice`).

### 0042b — Prompt-surface snapshot gate

- R11. `prompt_surface::matrix()` yields 30 unique cases: surfaces `cli|tui|web|acp|cron` × families
  `anthropic|openai|google` × `code-workspace` bool, with directory names
  `<surface>.<family>` / `<surface>.<family>-code`
  (`matrix_has_30_unique_cases_with_expected_names`).
- R12. Rendering goes through production prompt + tool-spec code (`prompt_runtime::prompt_input` →
  `assemble`, builtin registry → `visible_tool_specs`) with pinned clock (`1798200000000`),
  synthetic nonexistent cwd/home, pinned OS/shell, no network, and skills/plugins/memory absent;
  two renders of every case are byte-identical (`render_twice_is_byte_identical_and_pinned`,
  `render_all_is_stable`).
- R13. Fixtures live at `specs/prompt-surface/<case>/{system.md,tools.json,meta.json}` and match a
  fresh render (`committed_fixtures_match_production_render`); `tools.json` is canonical compact
  sorted tool specs, `meta.json` records case + pinned values + hashes/counts.
- R14. `write_or_check(dir, --check)` and `scripts/prompt_surface.mjs --check` fail non-zero with a
  compact diff summary (missing/differing file, first diff line, byte sizes) when a fixture is
  tampered or missing, and regenerate cleanly otherwise
  (`write_check_and_tampered_fixture_drift`, `script_writes_checks_and_reports_tampered_fixture_drift`).
- R15. The hidden CLI `omnicode sdk prompt-surface [--out DIR] [--check]` drives the renderer; the
  script wraps it (binary from `--bin`/`OMNICODE_BIN`/debug build, else `cargo run`) and the gate is
  wired into `AGENTS.md`, `package.json` (`prompt-surface`), and the execution-protocol wave gate.

### 0042c — Subdirectory AGENTS.md hints + SOUL.md style

- R16. `tools::hints::HintCache` collects `AGENTS.md` from a file's directory up to the workdir
  root only; paths outside the workdir are rejected (no hints, no parent reads); new hints are
  appended to successful Read/Write/Edit results and leave error results untouched
  (`hints_append_within_workdir_and_skip_startup_unchanged`,
  `hints_outside_workdir_are_rejected_and_write_edit_use_hints`).
- R17. Files already rendered in the startup prompt are skipped while their hash matches; each
  delivered hint is cached per session and skipped while unchanged; a content/mtime change
  invalidates the cached entry and delivers the updated hint once
  (`hints_append_within_workdir_and_skip_startup_unchanged`).
- R18. The combined hint block is capped head+tail at 32 KiB with a truncation marker and never
  splits a UTF-8 character (`hint_cap_keeps_head_tail_and_truncation_marker`,
  `cap_keeps_head_and_tail_without_splitting_utf8`).
- R19. `$OMNICODE_HOME/SOUL.md` (≤4 KiB, lossy UTF-8) feeds `PromptInput.reply_style_guide` in
  `prompt_runtime::prompt_input` / `system_prompt_for`; absent/blank yields an empty guide; invalid
  UTF-8 never panics; the default prompt-surface fixtures are unchanged
  (`soul_absent_yields_empty_guide`, `soul_injected_into_reply_style_guide`,
  `soul_is_capped_at_4k_and_lossy`, `committed_fixtures_match_production_render`).
- R20. The session owns a shared `HintCache` (`SessionHandle`), the SDK runtime seeds it with
  startup-prompt AGENTS.md hashes each turn and passes it to `AgentConfig`/`ToolContext`; the TUI
  provider discovery test no longer mutates the shared skip-discovery env var (uses the online
  refresh path instead), removing a parallel-test flake.

### 0042d — Instructions as value deltas + epochs

- R21. Durable event `instructions_updated` (EventKind + wire string) carries `delta` mapping
  stable source keys (`identity`, `agents`, `skills`, `plugins`) to a 64-hex BLAKE3 content hash or
  `"removed"`; changed/new/removed keys produce a sorted delta and reordering alone produces none
  (`delta_hash_removed_and_reordered_noop`).
- R22. The first sync emits one atomic baseline event (`"initial": true`, no `text`) and stores
  values in the CAS blob store; unchanged syncs emit nothing; later changes emit one delta with
  `text` frozen once into the event, `removed` when a source disappears, replayed by
  `history_from_events` as a chronological system-role message (`baseline_from_store_then_chronological_update`,
  `event_serialization_is_stable`).
- R23. Request assembly renders the baseline from stored blob values (`baseline_values` →
  `prompt_runtime::system_prompt_for_with_baseline` → `PromptInput.agents_md_override` / identity /
  skills / plugins), so live source changes do not alter the cached system prefix until an epoch
  reset (`baseline_from_store_then_chronological_update`).
- R24. `compaction_completed` starts a new epoch at its end (baseline = current, `epoch_start` =
  compaction seq); before compaction the baseline remains the original value
  (`epoch_resets_at_compaction_end`).
- R25. Fork adopts the parent's newest values as baseline at `session_forked` and copies messages
  through the boundary; move (`session_moved`, `SessionStore::move_to`) retains instruction state;
  undo/revert restores the pre-turn checkpoint, keeps state when the removed turn had no update,
  drops the turn's update when it had one, and clears state only when it removed the baseline
  (`fork_move_and_revert_rules`, `fork_adopts_parent_newest_baseline_through_store`,
  `move_to_updates_metadata_and_records_event`).
- R26. Canonical `Role::System` messages are serialized by every provider wire (OpenAI Chat/Responses
  system role, Anthropic/Google chronological message content), estimated by compaction helpers, and
  excluded from one-shot cache detection; event payload serialization is byte-stable across runs
  (`event_serialization_is_stable`).

## Tests

- `crates/providers/tests/cache_plan.rs`: breakpoint shape/placement (static prefix, plain system,
  no system), TTL, one-shot skip, LiteLLM tool-result rule, unsupported wires unchanged.
- `crates/providers/tests/tool_choice.rs`: `tool_choice: none` encodings on all four wires,
  canonical sorted tool schemas, byte-identical body snapshots across builds.
- `crates/tools/tests/schema_snapshot.rs`: registration-order-independent sorted schema and
  byte-identical builtin registry snapshots.
- `crates/agent/tests/final_step.rs`: final step advertises the same tools with `ToolChoice::None`;
  provider-ignored tool calls on the final step are never executed.
- `crates/sdk/tests/prompt_surface.rs`: matrix count/naming, deterministic pinned render, write/check
  + tampered/missing fixture drift, committed fixtures match production render.
- `apps/cli/tests/prompt_surface.rs`: script gate against the real binary in a temp dir (write,
  pass, tamper → non-zero with compact summary).
- `crates/tools/tests/hints.rs`: workdir-only AGENTS.md hints, startup/unchanged skip, change
  invalidation, outside-workdir rejection, Write/Edit append, 32 KiB head+tail cap.
- `crates/sdk/tests/prompt_soul.rs`: SOUL.md absent/injected/4 KiB cap/lossy UTF-8 through the
  production prompt path.
- `crates/sdk/tests/instruction_delta.rs`: delta hashes/removed/reorder no-op, baseline vs
  chronological update, CASt baseline render, epoch reset at compaction.
- `crates/sdk/tests/instruction_delta_epochs.rs`: fork/move/revert rules, fork baseline adoption
  through the store, payload serialization stability.
- `crates/session/tests/session.rs`: `move_to` metadata + `session_moved` event.

## Out of scope

- Non-Anthropic cache markers (wires stay unchanged until they expose a capability).
- Mid-turn instruction changes during a live model call (sync runs once before delivery).
