---
title: Changelog
description: Release history and notable changes.
---

# Changelog

## Unreleased — TUI slash commands, pages and dynamic skills (W3-13 / 0028a)

- Slash command table (`crates/tui/src/commands.rs`) grows to 56 commands with unique aliases:
  `tasks`/`task`, plus `settings`/`config`, `experiments`/`experimental`, `editor`,
  `secondary-model`/`subagent-model`, `reload`, `reload-tui`, `init`, `export-md`/`export`,
  `export-debug-zip`, `copy`, `web`, `remote-control`/`rc`, `desktop`/`install-desktop`,
  `connectors`, `feedback`/`bug`, and built-in skill commands `mcp-config`, `custom-theme`,
  `update-config`, `check-omnicode-docs`, `import-from-cc-codex`, `sub-skill`; slash popup
  counts updated and the help pager still reaches every command.
- New pages: `pages/settings.rs` (Config + Preferences tabs reading `tui.toml`),
  `pages/experiments.rs` (toggle `[experimental] memory`/`file_restore` persisted to
  `config.toml`), `pages/editor.rs` (external editor resolution and launch via
  `editor_launch.rs` / `OMNICODE_EDITOR_FILE`), `pages/connectors.rs` (managed account,
  providers, MCP servers, plugins), and `pages/restore.rs` (`/restore` turn selector with
  changed files, `[y/N]` confirm and `PageAction::RestoreTurn`).
- Commands: `/secondary-model [list|alias|clear]`, `/reload`, `/reload-tui` (applies the
  `tui.toml` theme), `/init` (`INIT_PROMPT`), `/export-md` (Markdown transcript export),
  `/export-debug-zip` (redacted archive), `/copy` (OSC 52 clipboard, `last|all`), `/web`
  (running-daemon bootstrap URL, `--no-open`), `/connectors`, `/feedback` (issue URL or
  `feedback-<ms>.md` draft), planned Wave 4 stubs for `/remote-control`/`/desktop`.
- Built-in skills (`builtin_skills.rs` with `sub-skill.review`/`sub-skill.consolidate`) and
  dynamic skill dispatch (`skill_runtime.rs`): `/skill:<name>`, shorthand `/<name>` fallback,
  dotted `<parent>.<sub>` resolution, durable `skill_activated` record, `▶ Activated skill`
  card, hidden model prompt (hidden queue item when busy, steerable with Ctrl+S), and
  `skill:<name>` completions; `/skills` lists built-ins and variants.
- Updates/NotifyUser panel paginates updates into 8-row pages (`MAX_PAGE_ROWS`), `Ctrl-P`/`Ctrl-N`
  paging, stable focused pages on append and unfocused latest-page follow.
- Spec `specs/0028-tui-parity.md` (0028a R1–R17); docs `docs/guides/tui.md`,
  `docs/reference/environment.md`, README, AGENTS, roadmap.
- Tests: new `commands_extra`, `export_cmds`, `skill_dynamic`, `pages_extra`, `restore`,
  `updates_panel` suites; `slash.rs`/`pages.rs` updated for 56 commands.

- Verified: workspace `cargo test --workspace -j 1` 1518 passed across 366 test binaries (web 36; total 1554); clippy `-D warnings` (omnicode-tui), fmt, file-size/naming/layering guards, prompt-surface, SDK/daemon schema drift and docs-site build.

## Unreleased — CLI flags and prompt modes (W3-12 / 0027b)

- Root flags (`apps/cli/src/cli_commands.rs`, `cli_options.rs`): `-S/--session [<ID>]` with hidden
  old alias `-r/--resume`, `-c/--continue`, `-m/--model`, `-p/--prompt`, `--output-format
  text|stream-json`, `--input-format text|stream-json`, `--json-schema <FILE>`, `-y/--yolo`
  (Ask When Needed, hidden aliases `--yes`/`--auto-approve`), `--auto` (Never Ask), `--plan`,
  repeatable `--skills-dir` and `--add-dir`, plus the legacy conflict/validation messages (exit 1)
  and `OMNICODE_MODEL_OUTPUT_FORMAT` (prompt mode only). Permission flag naming preserves the
  old CLI copy; prompt mode runs with a transient Never Ask override for that run only
  (`SessionHandle::set_permission_transient`, never written to the wire log).
- Prompt mode: `-p` or `--input-format` (text / NDJSON stream-json input), `--session`/`--continue`
  resolution (cwd-matched latest session, `prompt: <text>` title), model override, explicit skill
  roots (`--skills-dir` replaces user/project roots) and extra workspace dirs (`--add-dir`),
  profile binding for new sessions. `--output-format text` prints assistant `• ` blocks on
  stdout with thinking/tool transcript, version and resume hint on stderr; `stream-json` emits
  NDJSON (`system.version`, assistant content/tool_calls, tool results, `goal.summary`,
  `session.resume_hint`), excluding thinking.
- `--json-schema` (`json_schema.rs` + tests): prompt suffix, raw/fenced JSON extraction and local
  validation of the supported schema subset (types, enum/const, objects, arrays, bounds, pattern,
  combinators, local `$ref`); failures exit 1 without a resume hint.
- Headless goals: `/goal [replace] <objective>` creates a goal and continues active turns (≤32)
  with the goal continuation prompt; summary line on stderr or `goal.summary` NDJSON; exit codes
  0 complete, 3 blocked, 6 paused; malformed create commands exit 1 before any model request.
- Prompt-mode background policy (`[background]` exit/drain/steer, wait ceiling, max steer turns,
  `keep_alive_on_exit`) and `HarnessOptions` explicit skill/additional dirs shared with the TUI.
- Tests: `cli_flags.rs` (4), `prompt_modes.rs` (4, incl. normalized stream-json snapshot),
  `prompt_flags_goals.rs` (4, mock SSE provider in `tests/common/mod.rs`); CLI package 38 tests;
  workspace 1498 passed across 360 test binaries (web 36; total 1534).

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

The full v0.1.0 foundation changelog moved to [Release v0.1.0](release-v0.1.0.md) to keep this
page within the file-size limit.
