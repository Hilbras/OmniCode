---
title: Changelog
description: Release history and notable changes.
---

# Changelog

## Unreleased — CLI subcommands parity (W3-11 / 0027a)

- New `provider` family (`apps/cli/src/{provider_args,provider_cmd}.rs`): `list [--json]`,
  `add`, `add-manual`, `add-builtin`, `catalog list|add`, `edit`, `remove`, `auth` (status /
  `--api-key KEY|-` stdin / `--remove`). Delegates to the daemon provider services
  (`providers_edit::{add,update,remove}`, `providers_view::list`) so config.toml entries,
  validation and the 0600 credential store match the HTTP API and TUI.
- New `auth status|login|logout` family (`auth_cmd.rs`) reporting region/endpoints/token/API-key
  and `managed:omnicode` configuration.
- `mcp edit <name>` (`mcp_edit.rs`): edit stdio args or remote URL/transport/auth while
  preserving unrelated fields (stdio↔HTTP↔SSE switching with validation).
- Top-level session aliases (`session_ops.rs`): `fork`, `export` (ZIP or `--debug`; `-o`, `-y`
  overwrite guard, `--include-blobs`, `--no-include-global-log`, `--encrypt`), `import`
  (auto-detects ZIP / transfer JSON / legacy JSON), `apply` (transfer merge into `--target`),
  `import-apply`.
- `web` and hidden `daemon` accept `--log-level error|warn|info|debug|trace` (clap `value_parser`,
  exit 2 on invalid; prints `log_level:`; `debug`/`trace` emit `debug:` startup lines).
- Future-wave parity stubs (`rc`/`remote`, `acp`, `app`, `install-desktop`, `migrate`,
  `upgrade [-y]`, `vis`, `channels`) parse their arguments and exit 1 with a clear "planned for
  W4-…" message instead of an unknown-subcommand error.
- Command definitions moved to `cli_commands.rs` (main.rs is back to the parse/dispatch entry);
  new `mcp_edit.rs`, `provider_args.rs`, `provider_cmd.rs`, `session_ops.rs`, `stub_cmd.rs`.
- Tests: CLI 23 (+10: `provider_cli` 3, `subcommands_cli` 5, `session_ops_cli` 2); spec
  `specs/0027-cli-parity.md` (0027a); CLI reference updated. 0027b (main flags, prompt modes,
  stream-json, json-schema) remains next.

## Unreleased — web i18n, files panel, a11y/responsive, lazy xterm chunk, Playwright e2e (W3-10 / 0026c)

- i18n: en + zh dictionaries (`apps/web/src/i18n/{en,zh,index}.ts`) with a key/placeholder parity
  test, reactive `t(key, vars)`, language switch in Settings, `<html lang>` update and
  `omnicode.locale` persistence (`lib/prefs.ts`, restored before mount). Shell, chat, dialogs and
  panels are translated.
- Files panel (`features/panels/FilesPanel.vue`, dock panel `files`): browse the session workspace
  through the policy-checked FS routes, enter directories/go up, read-only file preview, sensitive
  badges and `truncated`; `forbidden_path` refusals show the daemon message plus the verdict
  (`Blocked by path policy (sensitive)`), binary/404 errors show the message.
- Theme persistence (`omnicode.theme`), xterm theme re-colour on switch, reduced-motion cursor
  blink off, dialog `aria-labelledby`, rail `aria-pressed`, `role="status"` connection indicator,
  labelled sidebar reopen control, tablet-width sidebar breakpoints, responsive dialog widths.
- Terminal panel lazy-loaded (`defineAsyncComponent`): xterm splits into a `TerminalPanel` chunk
  (337 kB / 85 kB gzip); initial shell 133 kB / 47 kB gzip. Fixed the panel's double attach on
  create and added error-frame/reconnect handling.
- Search panel: session scope filter, incompleteness reason, open a hit's session.
- Daemon client: reconnect resumes from the last applied `seq` and reports connection state;
  chat store drops its previous frame listener; `DaemonError` carries error `details`.
- Playwright e2e (`apps/web/playwright.config.ts`, `e2e/mock-daemon.ts`, `e2e/chat.spec.ts`,
  `npm run web:e2e`, 3 specs): streamed chat turn + dropped-socket reconnect from the cursor,
  persisted theme/locale across reload, files preview + policy refusal, against a scripted
  HTTP + WS daemon; CI installs Chromium and runs it. `web:lint` covers `e2e` and the config.
- Tests: web 36 (+12: i18n 4, ui/theme/a11y 4, files/search 4) plus 3 e2e specs. Spec 0026 R15–R19
  and docs updated.

## Unreleased — wave-3 recheck: W3-06..W3-09 audit, docs and CI fixes

- Fixed `npm run web:typecheck`: `vue-tsc` is hoisted to the root workspace where TypeScript 7
  no longer exports `typescript/lib/tsc`; `apps/web/scripts/typecheck.mjs` now hands vue-tsc the
  web-local TypeScript 5.9.3 `tsc` path (18 `.vue` files checked).
- CI runs `omnicode daemon schema --check` in the Rust job and a new `web` job with
  `web:test`, `web:typecheck`, `web:lint` and `web:build` (previously only `site:build` ran).
- Docs corrected to match the implementation: `specs/0026-web-ui.md` test count (12 → 24),
  bundle size (445 kB / 124 kB gzip), the stale "out of scope (0026b–c)" section and test list
  order; README crate count (25 → 27, `crates/auth` row, `daemon`/`PTY` in the core row) plus
  web and daemon-schema commands; `AGENTS.md` crate table completed (all 27 crates,
  `apps/web`/`apps/site`), stale planned lists removed and web commands added; daemon reference
  `[daemon].debug` row, uploads/GUI state files and the WebSocket table/binary-frame layout;
  `docs/guides/web.md` guard names (`isApprovalResolved`/`isQuestionRequest`/`isQuestionResolved`)
  and typecheck command; `docs/architecture/security.md` terminal grants/tickets/controller-only
  input; roadmap `0025a–e` and the stale "planned terminal routes" line removed.

## Unreleased — web panels: terminal, search, usage, MCP, skills/plugins, memory (W3-09 / 0026b part 2)

- Terminal panel with xterm.js on the daemon PTY over `/ws` binary frames; the frame codec is a
  byte-exact mirror of the Rust one, unit-tested (`tests/terminalFrames.test.ts`).
- Search (index + kind filter), usage/context (`/runtime` flags), MCP manager (add stdio,
  enable/disable, remove, test, OAuth start), skills & plugins catalog (enable/disable,
  diagnostics), memory (status filter, confirm, forget), plus the existing tasks and settings
  panels — all reachable from the sidebar rail with typed empty/error states.
- Design tokens now mirror the reference UI package (palette + 12-step grey ramp + semantic
  background/text/icon/border/surface groups, 13/14/16/20 px type, 440/530/670 weights, Inter,
  2–10 px radii plus the 12 px dock) and the shell follows its dock layout.
- web 24 tests, tsc/Biome clean, build 445 kB JS (124 kB gzip — xterm is the bulk; chunk
  splitting is a 0026c item).

## Unreleased — web approval/question/plan-review dialogs (W3-09 / 0026b part 1)

- Approval dialog with the TUI's four choices (Reject preselected), keys 1–4/Enter/Esc,
  reject-with-feedback textarea, action preview (double-click to expand) and the TUI titles;
  decisions go to `POST /api/v1/approvals/{id}`.
- Question dialog: one tab per question plus review/submit, single/multi select, implicit
  "Other" free text, answers as `{question: answer}` sent to `POST /api/v1/questions/{id}`.
- Plan review pane with approve / request-changes (feedback required).
- `stores/interactions.ts` tracks `approval_request`/`question_request` and
  `*_resolved` frames, refreshes the pending lists over HTTP and answers through REST; the shell
  mounts one dialog at a time via `InteractionHost`. The generated frames carry `type: string`
  (not literals), so the client exposes runtime guards.
- Tests: web 21 (dialogs +9); build 96.9 kB (36.5 kB gzip); tsc and Biome clean.

## Unreleased — web shell: generated client, stores, reducer, sidebar/chat/composer (W3-08 / 0026a)

- `apps/web` is now a working shell over the daemon: it imports the generated contract
  (`specs/daemon` copies, pinned by a test), talks through one thin client (envelope,
  `DaemonError`, identity headers, WS ticket + reconnect with backoff, token from the URL
  fragment kept in memory only), and renders a session sidebar with search, a streaming chat
  transcript (user/assistant/tool cards, thinking blocks, escaped markdown, token counter) and
  a composer (Enter/Shift+Enter, error, seq).
- One pure `applyEvent` reducer is shared by replay and live events (copy-on-write, forward-only
  `seq`, unknown kinds surface as notices): Pinia stores `sessions`, `chat`, `config`, `tasks`,
  `ui`; tasks and settings panels; dark/light tokens with a gold accent.
- Gates: 12 Vitest tests (reducer determinism/replay prefix, stores, generated-contract pin,
  shell smoke without a browser), `tsc`/`vue-tsc` clean, Biome clean, Vite build ~88 kB
  (34 kB gzip). Playwright against a live daemon is deferred to 0026c (no browser here);
  `tests/shell.test.ts` drives the same flow against a fake client.
- Spec `specs/0026-web-ui.md` (R1–R8).

## Unreleased — WS binary terminal frames (W3-07 / 0054b part 2)

- Fixed the workspace test total (README badge/status, roadmap): 1341 → **1473** as measured by
  `cargo test --workspace`; per-crate counts were updated each commit but the workspace figure was not.

- Fixed: attach tickets now fail closed when the RNG fails (previously a RNG error
  would have produced an all-zero, predictable ticket); `crates/pty` added to the README
  crate list.

- `/ws` now carries terminals: JSON `terminal_attach` (single-use ticket) replies
  `terminal_attached {terminal_id, role, snapshot}` and replays the raw tail from `offset` as a
  binary frame (`seq 0`), then forwards live PTY events as binary frames; `terminal_detach` /
  `terminal_detached`; client binary input (`0x10`) and resize (`0x11`) are controller-only;
  malformed binary frames answer `invalid_request` and keep the connection open. New contract
  frames in client/server/AsyncAPI/TypeScript, specs/daemon regenerated.
- Tests: daemon +3 (`ws_terminal` unit, `tests/terminals_ws.rs` 2). TUI attach not built (no
  terminal pane in the TUI yet).

## Unreleased — PTY roles, attach tickets, daemon terminal routes (W3-07 / 0054b part 1)

- `crates/pty`: controller/observer role table (one controller, promotion demotes the previous
  controller to observer without detaching it), `BurstBudget` (a burst that does not fit asks
  for the observer to be disconnected), single-use 30 s `AttachTickets` (opaque 64-hex,
  expiry, purge).
- Daemon `/api/v1/terminals`: create/list/get/rows/replay/input/resize/title/tickets/attach/
  promote/detach/close over the persistent PTY service on `DaemonState`; reconnect is snapshot
  + `replay?offset=`; ticket reuse `401`, ticket for another terminal `400`, full writer queue
  `409`.
- Tests: pty +3 (roles, burst budget, tickets), daemon +3 (`tests/terminals.rs`). WS binary
  terminal frames and TUI attach remain for 0054b part 2.

## Unreleased — persistent PTY service core (W3-06 / 0054a)

- New leaf crate `crates/pty` (`omnicode-pty`): one `PtyService` owning multiple terminals
  (`portable-pty` + `vt100`), each with an actor, reader, writer and waiter thread; the VT
  state lives on the actor thread only.
- Byte-bounded queues (`writer` 64 KiB with explicit `Backpressure`), output coalescing
  (8 KiB / 1 ms / before the next non-output command) with contiguous `seq`, raw replay tail
  (256 KiB, absolute byte offsets, explicit truncation), OSC 0/2 titles with user-rename
  precedence, ordered resize returning the post-resize VT checkpoint, distinct child-exit and
  PTY-EOF events, owned snapshots and bounded row reads, idempotent `close`/`shutdown`.
- Spec `specs/0054-pty-service.md` (0054a); 11 tests (4 unit in `queue`/`replay`/`vt` + 7
  real-PTY integration in `tests/service.rs`). 0054b (controllers, observers, tickets, daemon
  routes, TUI attach) remains TODO.

## Unreleased — daemon plugins, GUI state, connections, gated debug (W3-05 part 3)

- Plugins: `GET/POST /api/v1/plugins`, `PATCH|DELETE /api/v1/plugins/{id}` over
  `sdk::plugins::sources` (install from a local directory, enable/disable, uninstall) with
  diagnostics and the engine host version.
- GUI client state: `<home>/gui/state.json` (atomic 0600, ≤128 keys / 256 KiB) with whole-object
  and per-key `GET|PUT|DELETE /api/v1/gui/state`.
- Connections: `GET /api/v1/connections` composes providers (configured/has_key/denied), MCP
  servers and the managed account from the existing readers.
- Debug: `/api/v1/debug/{subsystems,paths,interactions,models,sessions/{id}/events,sessions/{id}/transcript}`
  are admin-only and answer the new `403 debug_disabled` unless `[daemon].debug = true` (live
  through `PUT /config`) or `OMNICODE_DAEMON_DEBUG=1`.
- Fixed `known_sections()` (config patch validation) to read the `Config` JSON schema so
  sections skipped when default (`daemon`, `models`, …) accept a patch.
- Tests: daemon +6 (`gui_store` unit, `tests/plugins_gui_debug_routes.rs` 5); contracts
  regenerated.

## Unreleased — daemon memory, tasks, cron, history (W3-05 part 2)

- Memory routes per session (`GET /memory`, `GET /memory/{id}`, `POST …/confirm`,
  `POST …/forget`) over the same `sdk::memory_control` helpers the `/memory` TUI uses, so
  confirm/forget keep their durable session events; the list reports `enabled` from the layered
  config and a disable takes effect on the next request.
- Tasks (`GET /tasks`, `POST /tasks/{task}/stop`) over the shared task manager, cron
  (`GET|POST /cron`, `DELETE /cron/{job}`) over the `CronPort` schedule parser, history
  (`GET /history`, `GET /history/{turn}`, `POST /history/{turn}/restore` gated by the
  file-restore flag) and `GET /runtime` for the live session flags.
- Tests: daemon +3 (`tests/surfaces_routes.rs`); contracts regenerated.

## Unreleased — daemon FS, workspaces, uploads, search (W3-05 part 1)

- Filesystem routes under the agent's own `PathPolicy`: `GET /sessions/{id}/fs`,
  `GET|PUT /sessions/{id}/fs/file`; outside/hard-denied/sensitive paths answer the new
  `403 forbidden_path` with `details.verdict`. Writes are atomic (temp + rename).
- Workspaces: `GET|POST|DELETE /sessions/{id}/workspaces` reusing `sdk::workspace::add_dir`
  (`/add-dir`), so a new root immediately counts for the FS routes.
- Uploads: `POST/GET /sessions/{id}/uploads` and a byte download, base64 in, bounded by
  `[daemon].max_body_bytes` (≤ 8 MiB decoded), content-addressed and 0600 under
  `<home>/uploads/<session>/`.
- Search: `GET /api/v1/search` over the kernel index with the session live tail for
  session-scoped queries, filters and honest completeness metadata.
- Tests: daemon +7 (5 unit, `tests/fs_routes.rs` 2, `tests/workspaces_routes.rs` 1,
  `tests/search_routes.rs` 1); test helper tolerates early body-limit refusals.

## Unreleased — daemon settings, providers, models, skills, tools, MCP (W3-04)

- Layered config (`crates/config/src/layered.rs`): `read_layered` merges the user
  `config.toml` with a managed document (`OMNICODE_MANAGED_CONFIG`, default
  `/etc/omnicode/config.toml` when present); a section the managed document mentions replaces
  the user's wholesale, managed policy statements append after the user's, `write_toml_atomic`
  writes 0600 via rename. The SDK's effective reads (`SessionHandle::prompt`, `Harness`,
  `attach_servers`) and the CLI's `[daemon]` section load through it, so the managed tier is
  enforced at runtime, not only displayed.
- Settings routes: `GET /api/v1/config` (effective sections, secrets `[redacted]`, locked
  `managed` sections, paths) and `PUT /api/v1/config` (admin `{set?, unset?}` over the user
  document; unknown sections `400`, managed sections `403 managed_policy` — new pinned error
  code); typed models in `settings_models.rs`.
- Providers/models: `GET /api/v1/providers`, `POST /api/v1/providers`, `PATCH`/`DELETE
  /api/v1/providers/{id}`, `GET`/`POST /api/v1/providers/{id}/models` (offline / live discovery),
  `POST /api/v1/providers/{id}/check` (SDK runtime resolution, key-free errors),
  `GET /api/v1/models` (offline catalog), `POST /api/v1/models/refresh`. Keys go only to the
  credential store, never `config.toml` or a response body.
- Skills/tools: `GET /api/v1/skills?cwd=`, `GET /api/v1/skills/{name}`, `POST
  /api/v1/skills/{name}/activate` (user-slash rendering, via `Harness::skills_catalog`),
  `GET /api/v1/tools` (builtin registry with parameter schemas).
- MCP (`/api/v2/mcp`, `mcp_models.rs`): `GET`/`POST /mcp`, `PATCH`/`DELETE /mcp/{name}`,
  `POST /mcp/{name}/test` (always 200 `{ok, error?, tools, latency_ms, oauth?}`, 20 s),
  `GET`/`POST`/`DELETE /mcp/{name}/auth` (loopback OAuth login with background token storage,
  409 while pending). `mcp.json` now has one shared atomic 0600 reader/writer
  (`omnicode_mcp::config_file`) used by the CLI too.
- Contracts/tests: routes joined `openapi_routes_settings.rs` (`SETTINGS_ROUTES`), `specs/daemon/*`
  regenerated; daemon 80 tests (16 unit + 64 integration, incl. `tests/settings.rs`,
  `settings_managed.rs`, `catalog.rs`, `mcp_routes.rs` and a second `models.rs` test),
  config 76, mcp 41, CLI 13, SDK 238, tools 152.

## Unreleased — daemon event feed, generated contracts, cassette harness (W3-03)

- Encode-once event feed (`crates/daemon/src/feed.rs`): every session publishes through one
  bufferless SDK log listener (`SessionHandle::add_log_listener`); an event is filtered, JSON-encoded
  once and the shared frame is offered without blocking to each connection's bounded queue (4,096),
  nothing is encoded without subscribers, catch-up (`subscribe` → replay → `log_sync` → `release`)
  is gap-free, and a slow subscriber is evicted alone with `subscriber_overflow` after draining its
  accepted frames. Pongs, acks, replay and approval broadcasts use a control path; the per-thread
  forwarder per subscription is gone.
- Typed wire contract (`contract/{mod,client,server}.rs`): server frames serialize from `ServerFrame`, client frames
  parse into `ClientFrame`, unknown keys are rejected with the offending key's JSON pointer
  (`{"type":"error","code":"invalid_request","path":"/bogus"}`), and the allowed-key table is
  pinned against the struct schemas.
- Generated contracts: hidden `omnicode daemon schema [--out DIR] [--check]` renders
  `specs/daemon/openapi.json` (OpenAPI 3.1, every route with grant/body/query/response models and
  the error-code table), `asyncapi.json` (AsyncAPI 2.6, both frame directions), `client.ts` and
  `client-http.ts` (TypeScript) from the Rust types via `schemars`; the unused `utoipa`
  dependency was removed. `models.rs` holds the typed response models and a contract test
  deserializes every live response into its model.
- Recorder/simulation harness: `tests/common/{cassette,sim}.rs` record scripted HTTP + WS flows
  into redacted JSON cassettes (`tests/fixtures/prompt-flow.json`) and replay them exactly;
  `OMNICODE_DAEMON_RECORD=1` re-records. `JsonSchema` now derives on the shared question types and
  daemon request structs.
- Verified: see the gate run for this change (daemon crate incl. new `feed`, `contract` and
  `cassette` suites, SDK, CLI; clippy, fmt, guards, both schema drift checks).

## Unreleased — daemon sessions, WebSocket events, approvals (W3-02)

- Sessions over HTTP (`crates/daemon/src/routes/{sessions,prompts,messages,events}.rs`,
  `service/{sessions,sessions_actions}.rs`): list/create/get/patch/delete, fork, undo,
  export/import, archive/restore markers (v1 and `/api/v2/sessions`), paged transcript
  (`/messages`, `/transcript`) and raw event cursor (`/events`), prompt (sync `wait: true` or
  `202` background), steer, cancel, durable inbox queue admission, and an exclusive 30 s
  writer lease with shared per-session `SessionHandle`.
- WebSocket `/ws` + `POST /api/v1/ws/ticket`: single-use 30 s ticket or direct bearer/cookie
  upgrade, ping/pong/subscribe/unsubscribe frames, replay after `seq` with a `log_sync`
  watermark and live event streaming, reconnect without gaps/duplicates, bounded per-connection
  queue, and two-client observation with single-writer rules.
- Approvals/questions broker (`service/broker*.rs`, `routes/{approvals,questions}.rs`):
  interactive broadcast, first decision wins, timeout and no-client fail-closed fallbacks,
  HTTP/WS resolution, durable `note {question_answered}` recording, `AllowSession` passed to
  the agent loop for remembered session approvals, and deletion cancellation. New error codes
  `conflict` (409) and `session_busy` (409); SDK helpers for archive markers and per-session
  workspace cwd.
- Verified: daemon crate 42 tests (7 unit + 35 integration), SDK 238 tests, clippy on daemon
  and SDK, fmt, node guards and prompt-surface check pass.

## Unreleased — local daemon (W3-01)

- New `crates/daemon` (0025a): axum 0.8 server serving the same router on
  `<home>/daemon.sock` (0600) and loopback TCP (ephemeral port by default), single-instance
  `flock` with `daemon.pid`, per-start token file (0600, 32 random bytes hex), optional
  `OMNICODE_PASSWORD`, constant-time secret comparison, `#token=` bootstrap page and
  `read`/`interactive`/`admin` grants with HttpOnly session cookies.
- Admission: exact Host/Origin allowlists, exact CORS with preflight, structured success/error
  envelope with pinned error-code table and request ids, body-size limit (declared and streaming),
  per-credential token-bucket rate limiting, health/meta/version/`/api/v2` skeleton routes,
  admin shutdown endpoint and signal-driven graceful shutdown with socket/pid/token cleanup.
- Config `[daemon]` section (host, port, socket, allowed_hosts, allowed_origins, max_body_bytes,
  rate limits) with layered merge and managed override; CLI hidden `omnicode daemon` and
  `omnicode web [--no-open]` bootstrap/attach flow; docs and `specs/0025-daemon.md`.
- Verified: daemon crate 25 tests (7 unit, 18 integration), config `[daemon]` 2 tests, CLI 12
  tests (including 2 daemon/web), clippy on touched crates, fmt, node guards and prompt-surface
  check pass.

## Unreleased — security hardening

- Trust-gated project integrations: `.omnicode/lsp.toml` server overrides and `.omnicode/local.toml`
  additional dirs load only for a trusted workspace; headless CLI entry points consult
  `trust.json`; project skill roots stop at the workspace unless anchored by `.git`.
- Path policy: dangling symlinks resolve to their targets, broad additional roots are rejected,
  Bash `cwd` is policy-checked and part of the approval fingerprint/preview, and the shell
  hard-deny scan tracks quoting, `$HOME`, simple assignments and `cd`/`pushd`.
- Tool/approval safety: Grep no longer regex-tests sensitive files; Grep/Glob skip symlinks;
  exec-policy `allow` never downgrades a safety Ask; Bash `cwd` shown in approvals; approval
  previews wrap long lines; concurrent approvals/questions are per-request queued; TUI permission
  changes write the durable session note and replay hydrates it.
- Imports/storage: blob CAS keys must be 64-char hex; history restore/revert confined to the
  workspace; session/plugin imports strip authorization state; archive import caps sizes; session
  stores use 0700 dirs and 0600 files; wire scan byte offsets are CRLF-safe.
- MCP/plugins/sandbox/egress: interpreter/runner/env workspace guards, `MCP_*`/`OMNICODE_*` bearer
  env vars only, bounded stdio/SSE lines, plugin hooks cannot auto-approve and cannot shadow config
  hooks, fail-closed sandbox preparation, Landlock symlink containment, seccomp x32/clone3,
  expanded private-IP ranges, broker header control-char rejection, SSE caps; background Bash tasks
  strip bwrap `--die-with-parent` so detached tasks survive the spawning turn.
- Verified: 1344 tests across 26 packages, clippy, fmt, node guards and prompt-surface check pass.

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
- **LSP client pool + `Lsp` tool (0021g)** — new leaf `crates/lsp` (`omnicode-lsp`): LSP JSON-RPC over child stdio with Content-Length framing (64 MiB cap), `initialize`/`initialized` handshake (rootUri, workspaceFolders, capabilities, `initializationOptions`), server→client request auto-responses (`workspace/configuration` null arrays), `didOpen`/full-text `didChange` sync, `publishDiagnostics` generation waits, request timeout clamped 100–60000 ms with `$/cancelRequest`, graceful `shutdown`/`exit` and child cleanup; per-workspace `LspPool` lazily starts one server per (server id, root), reuses healthy clients, evicts closed ones, and uses std threads so clients survive SDK per-turn runtimes. Defaults for `rust-analyzer`, `typescript-language-server --stdio` (ts/tsx/js/jsx + react language ids) and `pyright-langserver --stdio` with `.omnicode/lsp.toml` overrides (timeouts, server command/args/env/extensions/root_markers/initialization_options/disabled/language_ids, custom servers), nearest-root-marker detection and typed `NoServer`/`Disabled`/`NoWorkspaceServer`/`Unavailable` errors. `tools` gains async `LspPort`/`LspRequest`/`LspResult` (`lsp_port.rs` + contract/lib re-exports) and the read-only default `Lsp` builtin (`diagnostics`, `hover`, `definition`, `references`, `document_symbols`, `workspace_symbols`; 1-based→0-based positions, path/sensitive guards, 200-item bound, 256 KiB output, cancellation, metadata). SDK `lsp_runtime` wires a default per-session pool into `SessionHandle::lsp_port` / `HarnessOptions::with_lsp_port`, `AgentConfig.lsp_port`, main and subagent turns; prompt-surface fixtures regenerated for 44 builtins. Tests: `crates/lsp` 12 (protocol 2, config 3, format 3, fake-server stdio 4), `crates/tools` 149 (+4), `crates/sdk` 238 (+2); workspace **1341 tests** green.
- **Desktop stack spike (0032A)** — compared Rune (MIT, pinned git rev `81485f63ea61d5a818ba020873cd4478aef8242e`), GPUI 0.3.0 (Apache-2.0) and egui/eframe 0.38.1 + wgpu (MIT OR Apache-2.0) on one parity demo (window, virtualized 10k-row list, streaming markdown, text input/IME, click/scroll, embedded PNG); excluded `apps/desktop-spike/` workspaces and `scripts/desktop-spike-report.mjs` harness measuring external cold start, first frame, idle/active `RssAnon`/`VmRSS`, scroll fps and raw/stripped binary size. Linux/Xvfb/llvmpipe (warm cache): Rune 52.3 ms cold / 48.9 ms first frame / 54.6 MB idle / 81.2 MB active RssAnon / 40.2 fps / 55.03 MB raw (43.75 MB stripped); egui 246.1/239.1 ms, 40.0/41.1 MB, 52.8 fps, 28.05 MB (20.38 MB); GPUI 295.0/289.3 ms, 47.4/48.2 MB, 21.3 fps, 40.28 MB (30.41 MB). Decision: **Rune** with exact pin, fallback GPUI then egui, and hardware GPU 60 fps + Wayland/macOS/Windows + live AT-SPI/IME gates recorded in `specs/0032A-desktop-stack.md` and implementation notes in `specs/0032-desktop.md`.
- **Egress broker + sandboxed Bash hosts enforcement** — `crates/egress/src/{broker.rs,broker_server.rs,broker_request.rs,broker_http.rs,dns.rs}`: per-run loopback forward proxy with random Basic-token auth, exact/`*.suffix` host allowlist, plain-HTTP server-side `BrokerCredential` header injection (redacted in Debug, proxy/client auth stripped), CONNECT allowlist + raw tunnel, request body cap, old refusal copy in `403`, and minimal `child_env_with_proxy` whitelist; `DnsPinner` + `HostResolver`/`SystemResolver` resolve-once pinning with private/loopback/CGNAT refusal and rebinding protection; `RunningBroker::proxy_url_for`/`proxy_env_for` hooks and documented Docker egress/ownership semantics (loopback-only, per-run token/ownership, `--network none` default, W5-16 gateway forward). Agent `ShellPolicy::allowed_hosts_for`/`proxy_path_available` gate (refuse old copy when network-isolated, allow with explicit `network_shared`) and `AgentConfig.egress_credentials`; `ToolContext` host resolver/credentials; Bash starts per-run broker, sanitizes child env, falls back to old refusal when no proxy path, and `TaskSpec.env`/`keep_alive` carry env + broker lifetime through foreground/background tasks. Tests: egress 28 (broker 6, DNS pin 4), tools 145 (Bash broker env/curl allow-inject-deny), agent hosts gate.
- **Sandbox macOS Seatbelt + Windows AppContainer + conformance** — `crates/sandbox/src/seatbelt.rs` pure SBPL profile builder (`deny default`, process/system read-only, macOS base paths, tmp writable, workspace rw/read-only + `write_allowlist`, network deny/allow, trailing `deny file-read*` for `deny_read_paths`, unsafe-character rejection) and `sandbox-exec -p` plan, `probe_seatbelt`/`probe_sandbox_exec`, typed unsupported off macOS and cfg-gated macOS integration test; `crates/sandbox/src/windows.rs` pure AppContainer + Job Object plan builder (container name, `internetClient` capability only when network shared, workspace/write-allowlist/system/tmp/deny-read paths, Windows drive/UNC path normalization/containment, `CgroupLimits` → memory/active-process Job limits), `SandboxPlan.windows`, Win32 AppContainer/kernel32 export probe, typed unsupported off Windows; `SandboxProbe`/selection include `seatbelt`/`appcontainer` and `supports_read_denial`; `probe_all` alias `probe_linux`; cross-backend conformance suite (`tests/conformance.rs`) over all six pure builders plus selection/prepare matrix, and Seatbelt/Windows builder tests.
- **Sandbox Linux backends** — Landlock ruleset builder/probe/enforcement (workspace or write-allowlist FS rules, system paths read-only, safe devices, ABI-gated FS and TCP network rules, `deny_read_paths` parent/child expansion without symlink following); pure classic-BPF seccomp filter (x86_64/aarch64 arch check, privileged syscall deny-list returning `EPERM`, `no_new_privs`); optional cgroup v2 `memory.max`/`pids.max`/`cgroup.procs` pre-exec writes via delegated root; composed `bwrap+landlock` using the `omnicode-sandbox-exec` helper inside bubblewrap (Landlock rules applied after namespace setup); per-kernel `probe_linux` matrix and selection over `bwrap`/`bwrap+landlock`/`landlock`/`seccomp` with pinned-backend refusal; `[sandbox]` `deny_read_paths`/cgroup fields + env overrides; `TaskSpec.sandbox_launch` pre-exec wiring for foreground/background Bash; probe-gated enforcement tests (FS/deny-read/TCP/seccomp/composed) and Bash Landlock cases.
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

- 25 workspace crates, 1341 tests, clippy/fmt/guards/schema/prompt-surface clean.
