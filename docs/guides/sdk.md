---
title: SDK
description: Embed OmniCode in Rust or drive it over JSON-RPC 2.0.
---

# SDK

`crates/sdk` exposes OmniCode as a library and as a JSON-RPC server. The same dispatcher serves
both an in-process channel and stdio.

## Rust facade

```rust
use omnicode_sdk::{Harness, harness::HarnessOptions};

let harness = Harness::open("/home/user/.omnicode")?;
let session = harness.create_session_in("My task", "/path/to/project")?;
let turn = session.prompt("Explain the build layout")?;
for event in &turn.events {
    println!("{} {}", event.seq, event.kind);
}
```

`HarnessOptions` controls `home`, `cwd`, `skills_enabled`, `plan_mode`, `trusted`, `print_mode`,
and optional `web_search` / `fetch_url` host ports.

### SessionHandle

| Method | Purpose |
| --- | --- |
| `id()`, `meta()`, `home()`, `trusted()` | Identity and workspace facts |
| `prompt(text)` | Run a turn (full agent loop when a provider is configured) |
| `steer(text)` | Queue a follow-up into the running turn |
| `cancel()` | Cancel the active turn |
| `events()`, `events_after(seq, filter)`, `last_seq()` | Event log and cursor replay |
| `on_event(cb)` | Live durable + ephemeral events |
| `set_approval_handler`, `set_question_handler` | Interactive callbacks |
| `set_model_override`, `set_model`, `set_permission`, `permission_mode` | Per-session settings |
| `set_plan_mode`, `plan_mode`, `plan_file_path`, `clear_plan` | Plan mode |
| `compact()`, `compact_with_instruction` | Compaction |
| `rename`, `undo`, `export`, `delete`, `end_session` | Lifecycle |
| `bind_agent_profile`, `main_agent_profile` | Main-agent profile binding |
| `set_swarm_mode`, `swarm_mode_trigger`, `auto_exit_swarm_mode` | Swarm mode |
| `goal`, `create_goal`, `pause_goal`, `resume_goal`, `block_goal`, `cancel_goal`, `set_goal_budget`, `clear_goal` | Goals |
| `events_after` cursor replay | Resume a stream after a sequence number |
| `log_after(after, follow)` | Durable session log replay with one sync marker at the watermark and live follow |
| `inbox_admit`, `inbox_pending`, `deliver_inbox` | Durable inbox admission, pending view and instruction-synced delivery |
| `wake`, `interrupt`, `is_executing`, `active_claim` | Execution doorbell, local interrupt, active state and write-ahead claim |
| `history_store`, `history_turns`, `history_status`, `history_diff` | File-history store, recorded turns, stats and bounded diff |
| `restore_files(turn?, paths?, force)` | Restore pre-turn contents (gated by `[experimental] file_restore`) |
| `export_with_history(include)` | Export with optional history records and snapshot blobs |
| `search_sessions(&SearchQuery)`, `search_sessions_with(&SearchQuery, SearchLimits)`, `search_sessions_text(text, limit)` | Session-transcript search over the FTS projection with live-tail merge for unindexed open-session events |
| `export_zip(&ExportOptions)`, `export_debug_zip(&ExportOptions)`, `export_transfer(sanitize)` | Session archive/transfer export (ZIP, debug ZIP, portable transfer document) |
| `revert(RevertRequest)` | Staged revert to a plan/turn boundary: snapshot, composite file restore, files diff (`files:false` skips files), durable undo markers |
| `usage_report()`, `usage_totals()`, `turn_usage(turn)` | Usage accounting from durable events (session, per-agent, per-turn totals with cached tokens) and optional pricing cost |

### Harness

`create_session`, `create_session_in`, `get_session`, `list_sessions`, `fork_session`,
`export_session`, `export_session_with_history`, `import_session`, `delete_session`,
`export_session_zip`, `export_debug_zip`, `import_session_zip`/`import_session_zip_bytes`,
`export_session_transfer`, `import_session_transfer`, `apply_session_transfer`, `revert_session`,
`tools_catalog`, `skills_catalog`, `recover_claimed` (bounded startup recovery for active execution
claims), `search_sessions(&SearchQuery)` / `search_sessions_with(&SearchQuery, SearchLimits)`
(global search over the index).

### Archive, transfer & revert

`ExportOptions {output, include_blobs, include_global_log, password}` controls
ZIP/debug export; `ImportOptions {force, password}` controls ZIP import.
`SessionTransfer` transfer documents carry `session`, `messages`, `tools`,
`skills` and `project` metadata; `export_session_transfer(id, sanitize)` and
`import_session_transfer`/`apply_session_transfer` cover portable transfer and
merge-with-conflicts (`ImportConflictError`, `MessageConflictError` typed error
codes `import_conflict`/`message_conflict`). `RevertRequest {turn, files, force}`
and `RevertReport` (`SessionHandle::revert` / `Harness::revert_session`) stage a
revert: plan boundary detection, CAS snapshots, composite multi-turn restore,
bounded files diff and `session_undone`/`session_reverted` markers.

### Usage, budgets & fresh windows

`omnicode_sdk::usage` exposes `UsageTotals`, `UsageReport`, `usage_totals`,
`usage_for_agent`, `turn_usage`, `usage_report` and `SessionHandle::usage_report`
(`[budgets.pricing]` cost included). `omnicode_sdk::usage_budget` (re-exported
from `usage`) adds `check_budget`, `BudgetBreach`, `turn_budget`, `budget_facts`
and `budget_lines` for the `[budgets.session]` / `[budgets.agent]` limits
(tokens/turns/wall clock) and typed `budget_reached` events.
`omnicode_sdk::context` handles `new_context_window_requested` at turn end with
a full compaction (`source: "new_context_window"`) so the next request starts
from the fresh summary and state.

### Search layer

`omnicode_sdk::search` exposes `SearchQuery` filters (`text`, `session_id`, `agent_id`, `project`,
`kind`, `since_ms`, `until_ms`, `offset`, `limit`), `SearchKind`, `SearchLimits`, `SearchPage`
(`hits`, `total`, `has_more`, `complete`, `reason`, `offset`, `limit`, `live_tail`), `search_store`,
`search_port` (the host `SearchPort` injected into `SearchSessions`) and `parse_time_bound`.
`search_summary::summarize` calls the configured `[auxiliary.search_summary]` route through the
auxiliary observer funnel. `SearchSessions` also supports browse-around via `Index::around` or the
tool's `around` argument.

### Media

`omnicode_sdk::media_runtime` exposes `media_port(&session)` (the host
`MediaPort` used by `ReadMediaFile`: decode/resize/crop via `omnicode-media`,
shared CAS blob storage, video frame extraction fallback),
`capabilities_for(home, provider, model)` (optional
`<home>/cache/models-dev-capabilities.json` metadata first, then built-in model
family metadata), `filter_registry_for_media(registry, capability)` and
`image_config(config)`. `ReadMediaFile` is hidden from the main turn registry
when the model accepts neither images nor video; direct or subagent calls
return typed capability errors.

### LSP

`omnicode_sdk::lsp_runtime` wires the default per-session stdio LSP pool:
`SessionHandle::lsp_port()` returns the `LspPort` injected into main and
subagent `ToolContext`s (`AgentConfig.lsp_port`); `HarnessOptions::with_lsp_port`
overrides it for embedders/tests, and `lsp_port_for(workspace)` builds a port
for a specific workspace. `Lsp` operations resolve servers and roots from
project markers plus `.omnicode/lsp.toml` (rust-analyzer,
typescript-language-server, pyright-langserver defaults), send `didOpen`/
`didChange` full-text sync, wait for `publishDiagnostics` with bounded
timeouts, and map failures to typed unavailable/timeout/config errors.
`omnicode-lsp` (`LspPool`) is usable directly without the SDK.

### Memory control

`omnicode_sdk::memory_control` exposes `list_memories`, `get_memory`, `confirm_memory`,
`forget_memory`; `memory_review_export` exposes `pending_reviews`, `approve_review`,
`export_memories`. These are the user/host-only paths; agent tools cannot promote trust.

### Runtime helpers

`usage_anchor` persists provider usage anchors; `compaction_thresholds` / `compaction_cooldown`
expose dual-layer trigger math and overflow cooldown; `compaction_modes` parses manual `/compact`
requests + preview; `context_lengths` resolves cached context windows; `auxiliary` resolves
`[auxiliary.<task>]` routes (`resolve_aux_runtime`, `ResolvedAuxRuntime`), runs auxiliary calls
through the observer-only `pre_auxiliary_call` / `post_auxiliary_call` funnel (`call_aux`), and
generates aux-model titles (`generate_title_if_configured`); `auxiliary_ladder` resolves ordered
fallback chains (`resolve_aux_ladder`, re-exported from `runtime_config`); `execution::ExecutionCoordinator` (process-local per-session join/wake/interrupt) and
`recovery::RecoveryReport` (crash recovery outcome) live alongside
`runtime::run_prompt`, which runs a turn with explicit interactions; `runtime::history_from_events`
rebuilds the model history; `prompt_runtime` builds system prompts; `compaction_runtime` wires
auto-compaction and request projection; `hooks_runtime` and `hooks_runtime_turn` fire lifecycle
hooks; `task_runtime`, `cron_runtime`, `subagent_runtime`, `memory_runtime`, `swarm_runtime`,
`history_runtime` and `workspace` connect the runtime services. `workspace::add_dir` /
`local_dirs` / `additional_dirs` manage `/add-dir` and `[workspace] additional_dirs` entries;
`history_runtime` wires per-turn snapshots and the `HistoryPort` seam.

## JSON-RPC over stdio

```bash
omnicode sdk serve
```

The server reads line-delimited JSON-RPC 2.0 requests on stdin and writes responses on stdout until
EOF. Methods:

| Method | Params | Result |
| --- | --- | --- |
| `capabilities` | — | protocol version, features, capability flags |
| `session.create` | `{title?, work_dir?}` | `{meta}` |
| `session.list` | — | `{sessions}` |
| `session.get` | `{id}` | `{meta, last_seq}` |
| `session.rename` | `{id, title}` | `{meta}` |
| `session.fork` | `{id, at?}` | `{meta}` |
| `session.export` | `{id}` | `{document}` |
| `session.import` | `{document}` | `{meta}` |
| `session.undo` | `{id}` | `{seq}` |
| `session.delete` | `{id}` | `{deleted}` |
| `session.event` | `{id, kind?, payload?}` | `{event}` |
| `events.after` | `{id, after?, kinds?}` | `{events}` |
| `session.set_model` | `{id, provider, model, effort?}` | `{event}` |
| `session.set_permission` | `{id, mode}` | `{event}` |
| `session.compact` | `{id}` | `{event}` |
| `session.prompt` | `{id, text}` | `{turn}` |
| `session.steer` | `{id, text}` | `{event}` |
| `session.cancel` | `{id}` | `{event}` |
| `approval.respond` | `{decision, reason?}` | `{accepted, decision}` |
| `tools.list` | — | `{tools}` |
| `skills.list` | `{cwd?}` | `{skills}` |
| `skill.activate` | `{name, args?, cwd?, trigger?}` | `{activation, text}` |

Errors use a structured envelope with `code`, `message`, `category` and optional `details`.

### In-process channel

```rust
use std::sync::Arc;
use omnicode_sdk::{Harness, MemoryChannel, Channel};

let harness = Arc::new(Harness::open(home)?);
let channel = MemoryChannel::new(harness);
let caps = channel.call("capabilities", serde_json::json!({})).await?;
```

## Contract generation

```bash
omnicode sdk schema --out specs/sdk            # write JSON Schema + TypeScript types
omnicode sdk schema --out specs/sdk --check    # drift gate
```

The generated `specs/sdk/sdk-contract.json` and `specs/sdk/sdk-types.ts` are the single source for
typed clients (schema types come from the Rust types via `schemars`).
