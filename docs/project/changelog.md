---
title: Changelog
description: Release history and notable changes.
---

# Changelog

## Unreleased — Full-project integration verification (CHK-01..10 / spec 0056)

- **Static consistency gate**: `scripts/check-project.mjs` (`npm run check:project`,
  `--self-test`) verifies workspace members exist and appear in AGENTS/README crate tables,
  npm scripts referenced by docs exist, docs-site sidebar slugs and relative Markdown links
  resolve, generated web contract copies are byte-identical to `specs/daemon/client*.ts`, and
  CI contains every verification gate; wired into the CI Rust Guards step.
- **Route/auth/method matrix**: `crates/daemon/tests/route_matrix.rs` walks every OpenAPI
  operation against the live router with a concrete path (`{turn}` numeric, others `x`),
  asserting non-public routes return `401 unauthorized` unauthenticated, public routes are
  mounted, read-grant cookies pass read routes and get `403 forbidden_grant` on
  interactive/admin routes, unknown paths are `404` and wrong methods `405` (rate limit
  disabled for the burst).
- **Real provider through the daemon**: `crates/daemon/tests/common/provider.rs` mock SSE
  provider + `full_turn.rs`: session create → WS subscribe → prompt `wait:true` → real
  SDK/agent loop → provider → kernel → live WS events → `/messages`, `/events`, `/export`,
  `/runtime`; late-subscriber replay and second-turn provider history.
- **Real tool approval/deny + history**: `tool_flow.rs` (manual mode, file restore enabled):
  mock provider Read + Write on a pre-existing workspace file; approval request over WS; HTTP
  allow rewrites the file; `approval_decided`/`tool_call`/`tool_result` events; history
  turn/diff and drift-checked restore returns pre-turn bytes via `/fs/file`; denied Write
  creates no file and the denial reaches the provider before the final reply.
- **CLI daemon process**: `apps/cli/tests/daemon_live.rs` spawns `omnicode web --no-open`
  with temp home/workspace/SPA assets and a mock provider, verifying served SPA CSP/cache
  headers, `capabilities.web_ui`, HttpOnly cookie exchange, cookie-only session + real prompt
  turn, `/messages`, and graceful `/api/v1/shutdown` exit 0.
- **Live browser full-stack e2e**: `apps/web/e2e/live-daemon.ts`, `live.spec.ts`,
  `playwright.live.config.ts`, `npm run web:e2e:live` (default `web:e2e` ignores it):
  built SPA served by the real daemon; `#token=` exchanged for cookie and stripped; CSP; real
  provider reply rendered + reload replay; manual-mode Write approval dialog calls the broker,
  writes the workspace file and shows it in Files. CI adds a `Live daemon + SPA e2e` job
  building `omnicode` + web dist and running Playwright Chromium.
- **Contract usage**: `apps/web/tests/contract_usage.test.ts` verifies every API path template
  in web route modules maps to an OpenAPI path and that parity/surface DTOs exist.
- **Orchestration/docs**: `scripts/check-all.mjs` (`npm run verify` fast stages:
  project/guards/prompt-surface/web typecheck+lint+test+build+budget/docs/e2e; `npm run
  verify:full` adds SDK+daemon schema drift, rustfmt, clippy, workspace tests and live e2e;
  `--list`/`--skip-rust`/`--skip-e2e`); new `docs/project/verification.md` + site sidebar +
  README/contribute/web guide/AGENTS links.
- Tests: new Rust tests route_matrix 2, full_turn 1, tool_flow 1, daemon_live 1 (total 1540
  across 375 binaries); Vitest 65 across 15 files; Playwright 6 specs (4 mock + 2 live).
- Verified: full workspace tests, fmt, clippy `-D warnings`, schema drift, guards,
  check-project/self-test, `npm run verify`, live e2e, docs site (38 pages).

## Unreleased — Advanced web renderer parity (WEB-01..23 / specs 0055 + 0026d–i)

- **Daemon SPA hosting (`crates/daemon/src/web.rs`, 0055)**: validates `apps/web/dist`
  (`index.html` present, canonical root), serves hashed assets with immutable caching and
  `index.html` with `no-store`, content-type map, CSP (`script-src 'self'`, no framing,
  self/data/blob images), `nosniff`, `no-referrer`, `X-Frame-Options: DENY`; percent-decoded
  paths reject traversal, backslashes and NUL; extensionless routes fall back to the SPA while
  missing assets and `/api/*`/`/ws` keep JSON 404s. `OMNICODE_WEB_DIR` or checkout/exe
  discovery feeds `DaemonOptions::with_web_dir`; `omnicode web`/`daemon` pass it through;
  without assets the original bootstrap page remains. Bootstrap response carries the same
  security headers. Tests: `tests/web_assets.rs` (2) + `web.rs` unit tests (2).
- **Typed contract (0055)**: `view_models.rs` and `event_models.rs` replace `serde_json::Value`
  response bodies across surfaces/plugins/terminals/search/config/messages/runtime with real
  domain DTOs (`TranscriptEntry`, memory/task/cron/history/runtime, plugins, connections,
  terminal snapshot/rows/replay, queue/goal/workspace/account/capabilities); terminal WS
  attach frame carries `TerminalSnapshot`; event payload structs and `EventPayloadMap` are
  generated into `client.ts`; `schema::ts_type` emits literal (`const`) tags so generated
  `ClientFrame`/`ServerFrame` unions narrow. `specs/daemon/*` regenerated; internal contract
  copies pinned byte-identically (`tests/generated.test.ts`).
- **Parity routes (0055)**: `GET/POST /sessions/{id}/queue`, `POST /sessions/{id}/compact`
  (grant-enforced, blocking worker), `GET/POST/PATCH /sessions/{id}/goal` (create/pause/
  resume/cancel/block), `POST /sessions/{id}/btw`, `GET /api/v1/workspaces` (derived from
  session `work_dir` with archived counts), `GET /api/v1/account`, `POST /account/logout`,
  `POST /account/login/api-key` (write-only key), `POST /account/login/device` with
  background poll state + `GET /account/login/{id}`, `GET /account/userinfo`,
  `GET /account/usage`, and `/meta` capability flags. Typed registrations added to OpenAPI.
  Tests: `tests/parity_routes.rs` (2: capabilities/workspaces/queue/goal/btw/grants/auth).
- **Client core**: `api/daemon.ts` (typed envelope/error/timeout/abort/401 hook, cookie or
  bearer mode, same-origin `#token` exchange), `api/transport.ts` (single multiplexed WS,
  per-session cursors, tickets, 20 s heartbeat, 1→15 s jittered backoff, `subscriber_overflow`
  resync), declaration-merged `api/routes*.ts` over generated DTOs, `lib/guiState.ts`
  (`/gui/state` `web.*` keys + localStorage cache), `lib/events.ts` + `eventsHelpers.ts`
  (pure rich projector preserving legacy tests, unknown kinds as notices), keymap, panel
  registry, markdown allowlist sanitizer, lazy Shiki, diff parser.
- **UI**: studio default + oc-2 alternate token palettes with self-hosted Schibsted
  Grotesk/JetBrains Mono; resizable shell and sidebar (Open/Done/Workspaces, pins, labels,
  archive/restore, inline rename, search, panel rail, connection status); URL `?session=`
  routing; virtualized chat with goal/todo dock, queued strip, find, jump-to-bottom, fork/
  edit/copy, thinking blocks; tool cards (Read/Write/Edit-Patch diff/Bash/Grep-Glob/Web/
  Agent/AskUser/Task-Cron/Skill-Memory-Todo-Goal-Notify + fallback); composer 2.0 with slash
  and `@` menus, attachments, queue/steer/cancel, model/permission/plan/context controls;
  tabbed right panel dock (drag reorder, close menu, launcher gating, `/gui/state`
  persistence) and bottom terminal dock (multi-tab, controller/observer role, selection
  quote); files editor save, diff, history restore, tasks+cron, memory, skills/plugins, MCP
  admin, `/btw`, goals, debug, gated browser notice; searchable settings (general, providers,
  account, agent, skills, MCP, plugins, connectors, shortcuts, advanced, experiments,
  archived, about); auth dialog and onboarding wizard; en/zh extra strings; 18 panel entries.
- **Quality**: `apps/web/scripts/check-bundle.mjs` + `npm run web:budget` (initial JS ≤250 KiB
  gz, CSS ≤60 KiB gz, max chunk ≤500 KiB gz / 2 MiB raw, no source maps), wired into CI web
  job; new Vitest suites (`transcript_extra`, `markdown`, `keymap`, `client_core`,
  `components_extra`) → 63 tests across 14 files; new Playwright `e2e/parity.spec.ts` (dock
  files open/close, mock daemon CORS PUT) → 4 e2e specs; specs `0055`, `0026d`–`0026i`,
  `0026` pointer, rewritten `docs/guides/web.md`, README, roadmap, AGENTS commands, plan
  status/tracker/memory/timing.
- Verified: workspace `cargo test --workspace -j 1` 1535 passed across 371 test binaries + 63
  web tests = 1598 (4 Playwright e2e); fmt, clippy `-D warnings`, guards, prompt-surface,
  SDK/daemon schema drift, web typecheck/lint/build/budget/e2e, docs-site build.

## Unreleased — TUI keybindings, tui.toml, custom themes, PTY capture (W3-14 / 0028b)

- Keybindings (`keys.rs`, `input_keys.rs`, `draft_undo.rs`, `keybindings.rs`): `Shift-Enter` /
  `Ctrl-J` / `KeyCode::Newline` insert newlines (`from_crossterm` maps Shift+Enter to Newline);
  `Ctrl-G` runs the resolved external editor (`/editor` override > `tui.toml` `editor` >
  `$VISUAL` > `$EDITOR`) on the draft — synchronously in headless tests, and in the real
  terminal loop by suspending mouse capture/alt-screen, restoring the terminal, launching the
  editor and re-initialising/redrawing; `Ctrl--` restores draft/cursor undo snapshots pushed
  before every mutating edit (max 100; Enter clears the stack); `Esc Esc` on idle empty input
  opens the undo selector (`pages/undo_selector.rs`) listing undoable prompts since the last
  undo/compaction and undoing the selected prompt with later turns; `Ctrl-D` on empty input
  requires a second press within 2 s (`Press Ctrl+D again to exit`), sharing the double-press
  exit timer with `Ctrl-C`; `keybindings::SHORTCUTS` is the single shortcut table rendered by
  `/help`; help pager supports `Home`/`End`/`g`/`G` plus `↑↓`/`PgUp`/`PgDn`/`Esc`/`Enter`/`q`.
- `tui.toml` preferences (`tui_prefs.rs`): `theme`, `editor`, `notifications`, `auto_update`
  with defaults, validation and atomic 0600 save; applied at startup (`App::new` applies the
  configured theme), `/theme [dark|light|custom]` persists the choice (no-arg toggles
  dark/light), `/reload` and `/reload-tui` re-read and apply; `notifications = true` rings the
  terminal bell at turn completion when stdout is a terminal; `auto_update` accessor reserved
  for the W4 updater.
- Custom themes (`custom_theme.rs`): `<home>/themes/custom.toml` with 13 semantic tokens
  (`primary`, `accent`, `text`, `text_strong`, `text_dim`, `text_muted`, `border`,
  `border_focus`, `success`, `warning`, `error`, `shell_mode`, `role_user`), `#RRGGBB`/`#RGB`
  colors, dark-palette fallback for omitted tokens, unknown-field/color errors and a starter
  template. `/custom-theme` creates/loads the file and selects `theme = "custom"`;
  `/custom-theme edit` edits and reloads it via the external editor; `/custom-theme reset`
  rewrites the template; `/skill:custom-theme` still activates the built-in theme skill.
- Tests: new `crates/tui/tests/keys_extra.rs` (6: shortcut table/help pager, newline + input
  undo, fake `$EDITOR` Ctrl-G round-trip, Esc Esc undo selector + empty state, double-press
  Ctrl-D), `crates/tui/tests/themes.rs` (4: tui.toml load/save/errors, startup/theme command
  persistence, custom theme template/edit/reset/reload, parser/editor priority) and
  `apps/cli/tests/tui_pty.rs` (1 real-PTY capture of trust/welcome/footer layout, Ctrl-G
  suspend/restore, Ctrl-J newline and `/exit`); `pages.rs` help pager updated for the longer
  list. TUI package 289 tests.
- Docs: `specs/0028-tui-parity.md` (0028b R18–R22), `docs/guides/tui.md` (shortcuts, input undo,
  themes/tui.toml/custom palette), `docs/reference/slash-commands.md`,
  `docs/reference/environment.md`, README, AGENTS, roadmap; older changelog entries moved to
  `docs/project/changelog-archive.md` to keep this page under 400 lines.

- Verified: workspace `cargo test --workspace -j 1` 1529 passed across 369 test binaries (web 36; total 1565); clippy `-D warnings` (omnicode-tui; CLI test targets), fmt, file-size/naming/layering guards, prompt-surface, SDK/daemon schema drift, docs-site build and web tests.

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

## v0.1.0 — Wave 0 and runtime foundation

The full v0.1.0 foundation changelog moved to [Release v0.1.0](release-v0.1.0.md) to keep this
page within the file-size limit.
