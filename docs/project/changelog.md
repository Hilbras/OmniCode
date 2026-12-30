---
title: Changelog
description: Release history and notable changes.
---

# Changelog

## v0.1.0 — Wave 0 and runtime foundation

### Core runtime

- Protocol, kernel (BLAKE3 wire chain, blob CAS, SQLite/FTS5 index), sessions (fork, undo, export,
  import, replay), layered config.
- Agent loop with retries, loop guards, message-shape invariants, durable tool identity and
  settlement.
- 43 builtin tools, provider adapters (OpenAI Chat/Responses, Anthropic, Google GenAI) and 17
  provider presets over a rustls egress broker.
- Sandbox (bubblewrap), tree-sitter-bash shell policy, permission modes and approvals.
- Skills, MCP client (stdio + in-process), compaction, prompt context and prompt-surface snapshots.

### Runtime services

- **Subagents** — profiles, agent files, batch delegation, background runs, live control, model
  pool, compaction snapshots.
- **Tasks & cron** — supervised background processes, notifications, WaitFor, cron schedules with
  jitter/coalescing/staleness, durable automations.
- **Memory** — scoped records with trust algebra, evidence staleness, review queue, curated
  snapshot, retrieval and prompt injection, `/memory` page.
- **Hooks** — 20 lifecycle events, config rules, runner, decisions, `hook_decision` events.
- **Plugins** — declarative manifests, atomic local install/upgrade/uninstall, skills/agents/MCP/hooks/commands/instructions contributions, `/plugins` manager and plugin slash commands.
- **Durable inbox** — `inbox_enqueued`/`inbox_delivered` events, rebuildable SQLite projection, idempotent admission with typed conflicts, steer/queue/control delivery boundaries, durable steer mapping and step-allowance reset.
- **Execution coordinator & recovery** — process-local per-session coordinator (join, wake coalescing, interrupt), write-ahead `execution_claimed`/`execution_released` claims, bounded startup recovery with orphan tool-call reconciliation and durable continuation, and session log follow with one `log_sync` marker at the watermark.
- **Usage anchor & compression thresholds** — persisted provider usage anchors with content fingerprints and appended-message deltas, dual-layer agent/hygiene triggers with per-model ratios, small-window trigger math, deferral to real usage when unanchored, and provider-overflow failure cooldown.
- **Compaction pipeline** — prune-before-summary with protected boundaries and deterministic stubs, one fallback-chain summary retry with shrunk history, deterministic fallback summary on repeated stalls, `ContextEngine` seam, manual `/compact` modes (`here [N]`, focus, `--preview`, `--aggressive`) across TUI/CLI/SDK, overflow-triggered single compaction retry, and provenance-preserving context-length cache with probe cooldown.
- **Auxiliary model routes** — six side-task slots (`compression`, `title`, `search_summary`, `vision`, `curator`, `memory_consolidation`) with `[auxiliary.<task>]` provider/model/base_url/effort pins or auto main-model routes, fail-open `pre_auxiliary_call`/`post_auxiliary_call` observer events isolated from main-loop hooks, aux-model title generation for the first prompt, and compression summary routing.
- **Credential pool & fallback ladder** — multi-key provider pools (`api_key_envs` env lists, credential-store arrays), per-endpoint/per-caller round-robin rotation, per-key cooldowns on 429/5xx/auth, bounded rate-limit backoff, redacted key handling and typed pool exhaustion, provider health probe, SSE stream watchdog with `stream_stalled`, and ordered per-task `fallback_chain` ladders with optional main-model fallback across title and compression calls.
- **Permission policy algebra** — composable `Rules`/`Override`/`Fallback` policy layers with last-match-wins rules, ask-only session-approval fallback, explicit-only `artifact_publish`, `*`/`?` wildcards, and case-aware path matching for Windows paths, POSIX workspace sandboxes and machine case-sensitivity hooks; `decide_call` and `preview_call` compose through the algebra.
- **Policy statements & managed/org delivery** — ordered `[policy]` `{effect, action, resource}` statements for provider, tool, integration connect/use, MCP, skill, plugin and web search gates; wildcard last-match evaluation; repo < user < org < managed precedence; legacy `enabled_providers`/`disabled_providers` migration; gate-only `tool.use` that refuses calls without ever turning ask into allow; provider resolution, tool admission, MCP connect, skill catalog, plugin contribution and web search port gates.
- **File history & restore** — `crates/history` with content-addressed before/after file snapshots in the shared blob CAS, `history/turns.jsonl` turn records, dedupe and bounded diffs; drift-checked restore with `--force`, created-file deletion and typed missing-snapshot errors; oldest-first retention, store lock/maintenance, dev/ino-corroborated orphan pruning and optional shared-ref git checkpoints; SDK per-turn recording (`file_changed`/`turn_diff`/`file_restored`), history-backed `RestoreFile` behind `[experimental] file_restore`, `/restore` and `/add-dir` TUI commands, workspace `additional_dirs` path-policy/prompt inclusion, and optional history export.
- **Session transcript search** — rebuildable FTS5 projection over user prompts, assistant messages and bounded tool outputs with legacy `events_fts` migration and LIKE fallback; filtered session/global queries (`session_id`, project, role, time range), `[[...]]` snippets, pagination and honest incomplete metadata (`reason`, `total: null`), large-scan worker, live tail merge for unindexed open-session events, browse-around by message id, the read-only `SearchSessions` tool, optional `[auxiliary.search_summary]` LLM summarization through the auxiliary observer funnel, and CLI `session search` on the same layer.
- **Media reads** — new `crates/media` for PNG/JPEG/WebP/GIF-first-frame decoding, max-edge resizing, region crops, full-resolution reads and budget-bounded re-encoding (PNG/JPEG ladders), 100 MB media cap, media type sniffing, video first-frame extraction via optional ffmpeg (typed unsupported fallback), `[image]` config with `OMNICODE_IMAGE_*` overrides, model `image_in`/`video_in` capability metadata with optional cache, and the `ReadMediaFile` tool with CAS blob storage, typed error guidance and registry/capability gating in main and subagent turns.
- **Session archives, transfer & revert** — ZIP export/import with a BLAKE3 entry manifest, per-agent raw wire logs, plans, history records, optional history blobs and global log, atomic temp+rename; Argon2id + XChaCha20-Poly1305 encrypted export envelopes; redacted debug ZIP (config, logs, environment summary); portable `omnicode.session.transfer/1` documents with recursive sanitization, typed import conflicts and apply/merge message conflicts; staged revert with plan-boundary detection, CAS snapshots, composite multi-turn restore, drift preflight and `session_undone` markers; CLI `session export-zip`/`export-debug`/`import-zip`/`transfer-export`/`transfer-import`/`revert`.
- **Usage accounting, budgets & fresh context windows** — `[budgets.session]` and `[budgets.agent]` token/turn/wall-clock limits with typed durable `budget_reached` events (pre-turn refusal and mid-turn agent stops with `turn_outcome: "budget_reached"`); per-session, per-turn and per-agent usage accounting including cached tokens, optional `[budgets.pricing]` cost and `SessionHandle::usage_report()`; `GetContextRemaining` budget status lines; `/usage` `Budgets` section; and `NewContextWindow` end-of-turn full compaction (`source: "new_context_window"`) that starts the next request from a fresh summary and live state.
- **MCP list changes, elicitation & surfaces** — `notifications/*/list_changed` pool refresh (`Pool::refresh_changed`) and SDK registry refresh (`McpConnections::refresh_registry`), fail-closed elicitation policy (`elicitation` + `elicitation_allowlist` config; capability advertised only when enabled+allowlisted; server requests queued without blocking), typed verified resources/prompts result shapes and client methods, TUI `/mcp` real connect/list/ping with OAuth token state and background OAuth login trigger, CLI `mcp` add/list/remove/test/enable/disable administration, and MCP conformance fixtures (config matrix, resources/prompts shapes, elicitation, known gaps).
- **MCP remote transports & OAuth** — `crates/mcp/src/transport_sse.rs` legacy SSE transport (GET event stream, `endpoint` event, JSON-RPC POSTs, reconnect with exponential backoff and `Last-Event-ID`, typed bad-stream errors); interactive OAuth 2.0 authorization-code + PKCE flow (protected-resource/AS metadata discovery, dynamic client registration, loopback callback listener, token exchange, expiry refresh once, revoke, `OAuthStatus`, 0600 atomic store keyed by canonical server URL, endpoint admission on every OAuth URL); `ServerConfig::Sse` wired and `auth = "oauth"` bearer injection for HTTP/SSE in `McpClient`; egress `get_streaming` and SSE event ids.
- **MCP Streamable HTTP transport** — `crates/mcp/src/transport_http.rs` with JSON and SSE response modes, `Mcp-Session-Id` session persistence and best-effort `DELETE` on close, `Accept: application/json, text/event-stream` + `MCP-Protocol-Version` headers, custom headers and `bearer_token_env_var` auth, request/startup/tool timeouts, 8 MiB response caps, endpoint policy and typed error mapping through the rustls egress broker; `ServerConfig::Http` is now wired in `McpClient::connect`.
- **Provider parity** — Vertex AI wire adapter (`vertex-ai`, `vertex` preset, project/location resolution, Gemini publisher streaming URL and model listing), `OMNICODE_MODEL_*` in-memory provider/model with startup validation and `-m` precedence, `[models.<alias>]` metadata overrides (context window, max output, thinking effort, capabilities, reasoning key, adaptive thinking, display name) resolved override > catalog > preset and propagated to compaction windows, request limits, effort and media gating, `OMNICODE_CUSTOM_HEADERS`/per-provider `custom_headers` applied only to provider requests (auth wins), endpoint admission (no credentials in URLs, no public plaintext HTTP unless `OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP=1`), per-wire conformance request/SSE fixtures, and reasoning replay (Anthropic signed/unsigned thinking policy and signatures, OpenAI Chat reasoning dialect observation, Responses reasoning/compaction items, Google thought signatures).
- **Managed account & auth** — new `crates/auth` with the OAuth 2.0 device-code flow (`device_authorization` / `token` form endpoints, `authorization_pending`/`slow_down` interval bumps, expired/denied/cancel/timeout handling), `mainland-cn`/`global` region profiles and `OMNICODE_OAUTH_HOST`/`OMNICODE_BASE_URL` overrides, a 0600 atomic token store with refresh threshold (`max(300s, 50%)`), refresh retry/revocation, managed `managed:omnicode` provider provisioning and API-key login, logout cleanup, userinfo/usage decoding, egress form POST, SDK managed-provider bearer resolution, CLI `login`/`logout`, and TUI `/login`/`/logout`.

### Interfaces

- Full-screen ratatui TUI (trust gate, transcript, pages, panels, streaming).
- CLI: `version`, `doctor`, `session`, `tools`, `skills`, `sdk`, `prompt`.
- SDK: `Harness`/`SessionHandle`, JSON-RPC 2.0 over stdio, generated schema and TypeScript
  contract.
- Docs site (Astro + Starlight) consuming `docs/`.

### Stats

- 24 workspace crates, 1276 tests, clippy/fmt/guards/schema/prompt-surface clean.
