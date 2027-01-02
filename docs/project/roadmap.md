---
title: Roadmap
description: What is shipped, what is in progress, and what is planned.
---

# Roadmap

OmniCode is built in waves. Each wave has specs with testable requirements, task cards and exit
gates. The authoritative task tracker lives in the repository (`.tmp/plan/20-task-index.md`, local
only); this page summarizes the public state.

## Shipped (Wave 0 — core loop)

- **Protocol, kernel, sessions** — hash-chained wire log, blob CAS, SQLite/FTS5 projection, replay,
  fork, undo, export/import.
- **Config** — layered TOML with managed tier and environment overrides.
- **Agent loop** — retries, loop guards, message-shape invariants, durable tool identity,
  settlement.
- **Tools** — 44 builtin tools: read/write/edit/patch, glob, grep, lsp, bash, todo, goals, plan mode,
  notebook, worktree, records, context, background tasks, cron, automations, subagents, swarm.
- **TUI** — trust gate, transcript, markdown, tool cards, editor, footer, approval panel, question
  dialog, slash pages, streaming motion.
- **Sessions, skills, MCP, compaction, sandbox, shell policy, prompt context** — done and tested.
- **Prompt cache discipline** — cache planning, stable tool schemas, prompt-surface snapshots
  (30 cases).
- **Subagents** — 4 tasks complete (profiles, runner, batch/control, surfaces).
- **Tasks, cron, automation** — 4 tasks complete (supervision, notifications, cron, automation).
- **Memory** — 3 tasks complete (model/store/trust, retrieval/capture/consolidation/injection,
  tools/`/memory`/config).
- **Hooks** — 1 task complete (rules, matcher, runner, decisions, 20-event wiring).
- **Plugins** — 2 tasks complete (manifest/validation/sources/contributions + `/plugins` TUI and command dispatch).
- **Durable inbox** — 1 task complete (admission idempotency/conflicts, steer/queue/control delivery modes, rebuildable projection, durable steer mapping).
- **Execution coordinator, claims & recovery** — 1 task complete (per-session join/wake/interrupt, write-ahead claims, bounded startup recovery with orphan reconciliation and durable continuation, session log follow with sync marker).

Current test suite: **1605 tests** — 1540 Rust across 375 test binaries plus 65 web (Vitest);
Playwright e2e adds 6 browser specs (4 against the scripted daemon + 2 live full-stack daemon/SPA).

## Wave 1 — runtime (complete)

| Status | Task |
| --- | --- |
| Done | Subagents (W1-01..04) |
| Done | Tasks & cron & automation (W1-05..08) |
| Done | Memory (W1-09..11) |
| Done | Hooks (W1-12) |
| Done | Plugins: manifest, validation, sources, contributions (W1-13) |
| Done | `/plugins` TUI and plugin command dispatch (W1-14) |
| Done | Durable inbox and delivery modes (W1-15) |
| Done | Execution coordinator, write-ahead claims, recovery, session log (W1-16) |

## Wave 2 — platform (complete)

- **Compression thresholds & usage anchor** — 2 of 2 tasks done (persistent provider usage anchors, dual-layer agent/hygiene thresholds, small-window trigger math, per-model overrides, provider-overflow cooldown, prune-before-summary, deterministic fallback summaries, `ContextEngine` seam, manual `/compact` modes across TUI/CLI, overflow single-retry and context-length cache).
- **Auxiliary model routes & credential pool** — 2 of 2 tasks done (`[auxiliary.<task>]` pins/auto routes, observer-only `pre/post_auxiliary_call` events isolated from main-loop hooks, aux title generation, compression routing; multi-key credential pool with per-scope rotation, 429/5xx/auth cooldowns, rate-limit backoff, health probe, typed exhaustion, ordered per-task fallback chains with optional main fallback, and stream watchdog).
- **Permission policy algebra & statements** — 2 of 2 tasks done (composable `Rules`/`Override`/`Fallback` algebra, explicit-only actions, wildcards, case-aware path matching, algebra-backed `decide_call`/`preview_call`; ordered `[policy]` statements with `provider.use`, `tool.use`, `integration.connect`, `integration.use`, `mcp.use`, `skill.use`, `plugin.use`, `websearch.use` gates, repo < user < org < managed layers, last-match wildcards, legacy `enabled_providers`/`disabled_providers` migration, and gate-only `tool.use` that never grants permission).
- **File history, search & restore** — 5 of 5 tasks done (`crates/history`: content-addressed pre/post file snapshots in the blob CAS, `history/turns.jsonl`, dedupe, bounded diffs, drift-checked/force restore with created-file deletion, typed missing-snapshot errors, oldest-first retention, store lock/maintenance, dev/ino-corroborated orphan pruning, optional shared-ref git checkpoints; SDK per-turn recording + `file_changed`/`turn_diff`/`file_restored` events + history-backed `RestoreFile` behind `file_restore`; `/restore` and `/add-dir` TUI commands; workspace `additional_dirs` in path policy + prompt context; optional history export; FTS search migration/rebuild, filtered session/global search with snippets/pagination/honest incomplete, large-scan worker, open-session live tail, `SearchSessions` browse-around + optional auxiliary summary, CLI search). Media decode/resize/region/budget compression, `[image]` config + env, model capability metadata, `ReadMediaFile` with CAS blob storage and capability gating). Session archive export/import with BLAKE3 manifest, optional history blobs/global log, encrypted (Argon2id + XChaCha20-Poly1305) exports, redacted debug ZIPs, portable transfer with sanitize/typed conflicts and apply/merge, and staged revert (plan boundary → snapshot → composite restore → diff) across session/SDK/CLI. Usage accounting per session/turn/agent (cached tokens, optional `[budgets.pricing]` cost), `[budgets.session]`/`[budgets.agent]` token/turn/wall-clock hard limits with typed `budget_reached` pre-turn and mid-turn stops, `GetContextRemaining` budget breakdown, and `NewContextWindow` end-of-turn fresh-window compaction with summary/state.
- **Managed account, auth & provider parity** — 2 of 2 tasks done (`crates/auth`: OAuth 2.0 device flow with pending/slow_down/expired/denied/cancel/timeout handling and region endpoints, 0600 atomic token storage, refresh/revoke lifecycle, managed `managed:omnicode` provider provisioning, API-key platform login, logout, userinfo/usage; CLI `login`/`logout` and TUI `/login`/`/logout`; SDK managed-provider bearer resolution with API-key precedence; plus Vertex AI wire/preset, `OMNICODE_MODEL_*` env provider, `[models.<alias>]` overrides with override > catalog > preset merge, model metadata propagation (context window, max output, effort, capabilities), custom headers, endpoint admission, per-wire conformance fixtures and reasoning replay across Anthropic/OpenAI Chat/OpenAI Responses/Google).
- **MCP remote transports** — 3 of 3 tasks done: Streamable HTTP transport (JSON and SSE responses, `Mcp-Session-Id` persistence, session DELETE on close, headers/bearer env auth, egress policy, timeouts and size caps), legacy SSE transport (GET stream, `endpoint` event/POST, reconnect backoff, `Last-Event-ID`), the OAuth 2.0 PKCE flow (metadata discovery, DCR, loopback callback, 0600 token store keyed by server URL, expiry refresh once, revoke, transport auth wiring, auth status), `list_changed` pool/registry refresh, elicitation fail-closed policy, typed resources/prompts result shapes, TUI `/mcp` real connect/ping/auth/OAuth trigger, CLI `mcp` add/list/remove/test/enable/disable, and the conformance fixture suite with documented known gaps.
- **Sandbox parity** — 3 of 3 tasks done (0031a Linux: Landlock fs/TCP ruleset, seccomp-bpf deny-list, optional cgroup v2 memory/pids, `no_new_privs`, `bwrap`/`bwrap+landlock`/`landlock`/`seccomp` selection and probes, `deny_read_paths` expansion, helper binary, Bash/Task pre-exec wiring, config fields, probe-gated enforcement tests; 0031b macOS Seatbelt profile/plan/probe with read-only system/workspace/tmp/network/`deny_read_paths`, Windows AppContainer + Job Object pure builder and API probe with typed unsupported off platform, selection/probe integration, and cross-backend conformance suite; 0031c local egress broker with per-run token auth, host allowlist, server-side credential injection, DNS pinning, sanitized proxy child env, `hosts` amendment proxy-path gate, refusal fallback, and Docker egress/ownership hooks).
- **Desktop stack spike (0032A)** — complete: Rune (`anomalyco/rune`, MIT, pinned rev) selected over GPUI 0.3.0 and egui/eframe 0.38.1 on the same Linux/Xvfb demo (Rune 52 ms cold / 49 ms first frame / 54.6 MB idle / 81.2 MB active RssAnon / 40.2 fps software; egui 246/239 ms, 40.0/41.1 MB, 52.8 fps; GPUI 295/289 ms, 47.4/48.2 MB, 21.3 fps). Hardware GPU 60 fps, Wayland/macOS/Windows builds and live a11y/IME remain W4-01/W4-04 gates. See `specs/0032A-desktop-stack.md`, `specs/0032-desktop.md`, `apps/desktop-spike/` and `scripts/desktop-spike-report.mjs`.
- **Language-server code intelligence (0021g)** — complete: new leaf `crates/lsp` with a stdio JSON-RPC client (Content-Length framing, `initialize`/`initialized`, server-request auto-responses, full-text `didOpen`/`didChange`, timeout + `$/cancelRequest`, graceful `shutdown`/`exit`) and per-workspace pool (lazy server per server/root, dead-client eviction); defaults for rust-analyzer, typescript-language-server (`--stdio`) and pyright-langserver (`--stdio`) with `.omnicode/lsp.toml` overrides and typed unavailable errors; `Lsp` builtin (`diagnostics`, `hover`, `definition`, `references`, `document_symbols`, `workspace_symbols`) with 1-based→0-based positions, path/sensitive guards, 200-item bounds and 256 KiB output; async `LspPort` host seam wired per session through SDK `AgentConfig`/subagents; fake-server tests in `crates/lsp`, `crates/tools` and `crates/sdk`. See `specs/0021g-lsp.md`.

## Wave 3 — surfaces (complete)

- Daemon: 0025a–e done (`crates/daemon`: axum over UDS + loopback, per-start token + grants,
  exact Host/Origin/CORS admission, structured envelope, rate/body limits, graceful shutdown;
  session CRUD/patch/fork/undo/export/import + archive/restore (v1/v2), paged transcript/events,
  prompt/steer/cancel/queue, WS `/ws` ticket handshake with seq reconnect, multi-client
  observer + exclusive writer lease, approval/question broker; encode-once event feed with
  bounded queues and slow-subscriber eviction; typed `extra = forbid` frame contract; generated
  OpenAPI/AsyncAPI/TypeScript contracts with a drift gate (`omnicode daemon schema --check`);
  recorded HTTP/WS cassette replay harness; layered config with a managed tier
  (`OMNICODE_MANAGED_CONFIG`) enforced by the SDK runtime, redacted `GET/PUT /config`, provider
  CRUD + offline catalog + live discovery + runtime check, skills catalog/detail/activation,
  tools catalog, `/api/v2/mcp` CRUD/test/OAuth; FS list/read/write under the agent `PathPolicy`,
  workspace `/add-dir`, bounded uploads, search with live tail, memory/tasks/cron/history per
  session, plugins install/enable/remove, GUI client-state store, connections view and gated
  debug routes; `omnicode web` / hidden `omnicode daemon`).
- Persistent PTY service: 0054a core done (`crates/pty`: `PtyService`, per-terminal actor/reader/
  writer/waiter threads, byte-bounded queues, VT state, replay tail, snapshots); 0054b controllers/
  observers/tickets + daemon `/api/v1/terminals` routes + WS binary terminal frames done (0054b);
  TUI terminal pane not built yet.
- Web renderer (`apps/web`, Vue 3) — 0026a–c done: generated contract client, one event reducer,
  Pinia stores, shell/sidebar, streaming chat, composer, approval/question/plan-review dialogs,
  terminal (xterm.js over WS binary frames, lazy chunk), search, usage, MCP, skills/plugins,
  memory and files panels; reference design tokens; en/zh i18n with persisted locale/theme;
  a11y + responsive tablet layout; Playwright e2e (chat flow + reconnect, preferences, files
  policy errors) against a scripted daemon.
- Web advanced parity (WEB-01–23) — complete (`specs/0055-daemon-web-contract.md`,
  `0026d`–`0026i`): daemon serves `apps/web/dist` with CSP/security headers, cache policy, SPA
  history fallback and traversal rejection; `omnicode web` discovers the build; generated
  contract is fully typed (DTOs replace `Value`, WS frames carry literal tags and an
  `EventPayloadMap`); parity routes for queue, manual compact, goal lifecycle, `/btw`, derived
  workspaces, managed account status/login/poll/logout/userinfo/usage and `/meta` capability
  flags; client core with cookie/token auth, multiplexed WS (cursors, heartbeat, jittered
  backoff, overflow resync) and `/gui/state` `web.*` persistence; studio default + oc-2
  alternate themes with self-hosted fonts; resizable shell, workspace/session sidebar with
  pins/archive/search, URL session routing, keymap service, toasts/errors, auth dialog and
  onboarding; virtualized transcript with a pure projector, goal/todo dock, find, Markdown
  sanitizer, lazy Shiki, tool cards + diffs; composer 2.0 (slash/mention menus, attachments,
  queue/steer/cancel, model/permission/plan/context controls); tabbed right dock and terminal
  dock; files/editor-save, diff, history, tasks/cron, memory, skills+plugins, MCP admin,
  `/btw`, goals, debug and gated browser panels; searchable settings with providers CRUD,
  account, shortcuts, config, connectors, archived and about; en/zh expanded; bundle budget
  gate (`web:budget`, wired into CI); 63 Vitest + 4 Playwright e2e specs.
- Full-project verification (CHK-01..10, `specs/0056-integration-verification.md`) — complete:
  `scripts/check-project.mjs` (+ `--self-test`) checks workspace members ↔ AGENTS/README crate
  tables, package scripts, docs sidebar slugs/relative links, generated contract copies and CI
  gates; `crates/daemon/tests/route_matrix.rs` exercises every OpenAPI operation against the
  live router for mounting, 401/403 grant separation, 404 and 405; `full_turn.rs` drives a real
  mock SSE provider through daemon HTTP/WS, kernel persistence, export, late replay and
  multi-turn history; `tool_flow.rs` covers manual-mode Read+Write approval allow/deny, history
  diff and restore, and FS verification; `apps/cli/tests/daemon_live.rs` spawns `omnicode web`
  with a built SPA and mock provider to verify CSP/cookie exchange/prompt/graceful shutdown;
  `apps/web/e2e/live.spec.ts` runs the built SPA against the real daemon for cookie bootstrap,
  real reply streaming + reload replay and the Write approval dialog + Files panel;
  `contract_usage.test.ts` checks web API path templates against OpenAPI; `scripts/check-all.mjs`
  (`npm run verify` / `verify:full`) orchestrates stages, CI adds the `Live daemon + SPA e2e`
  job, and `docs/project/verification.md` documents the matrix and limits.
- CLI: 0027a subcommands done (`provider` list/add/add-manual/add-builtin/catalog/edit/remove/auth,
  `auth status|login|logout`, `mcp edit`, top-level `fork`/`export`/`import`/`apply`/`import-apply`,
  `web --log-level`, future-wave stubs with clear unavailable messages); 0027b root flags and prompt
  modes done (`-p`, `--input-format`, `--output-format stream-json`, `--json-schema`, headless
  `/goal` exit codes 0/3/6, `-y/--yolo`/`--auto`/`--plan`, `--skills-dir`, `--add-dir`,
  `OMNICODE_MODEL_OUTPUT_FORMAT`, mock-provider CLI tests).
- TUI: 0028a slash commands/pages done (56-command table + aliases, `/settings`, `/experiments`,
  `/editor`, `/secondary-model`, `/reload`, `/init`, Markdown/debug-ZIP exports, `/copy` OSC 52,
  `/web`, `/connectors`, `/feedback`, planned Wave 4 stubs, built-in skill commands and dynamic
  `/skill:<name>`/shorthand/dotted activation, `/restore` selector, Updates panel 8-row pages
  with Ctrl-P/N, `tui.toml` preferences loader and `/reload-tui`); 0028b keybindings done
  (`Shift-Enter`/`Ctrl-J` newline, `Ctrl-G` external editor with terminal suspend/resume,
  `Ctrl--` input undo, `Esc Esc` undo selector, double-press `Ctrl-C`/`Ctrl-D` exit, help pager
  keys), `tui.toml` applied at startup with persisted `/theme`, terminal-bell notifications,
  custom theme file `themes/custom.toml` (`/custom-theme [edit|reset]`) with semantic tokens,
  and a real-PTY capture test in `apps/cli/tests/tui_pty.rs`.

## Wave 4 — distribution (planned)

- Native Rust GPU desktop app (no Electron/Tauri).
- Identities: OIDC + command, managed config delivery, gateway discovery.
- ACP host, channels (Telegram, webhooks), remote control tunnel.
- Inspector and visualizer, migration, telemetry, evals, plugin catalog, skills hub.

## Wave 5 — advanced (planned)

- Orchestration: teams, task board, swarm, arena, tower, workflow DAG.
- CodeMode execution, tool namespaces and catalog search.
- Computer-use and browser control; connectors (GitHub, Vercel).
- Docs/i18n site, kanban board, remote terminal backends.

## Deferred

Paired machines, web push, TUI storybook.

See the repository `specs/` directory for implemented requirements and `docs/` for the current
documentation set.
