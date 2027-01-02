---
title: Web UI
description: The browser renderer — sessions, rich chat, panels, settings, terminals and approvals over the local daemon.
---

# Web UI

`apps/web` is the browser renderer. It is a Vue 3 single-page app that talks
**only** to the local daemon (`omnicode web` / hidden `omnicode daemon`)
through the generated HTTP + WebSocket contract — it never reads session files
or the engine directly, and it holds no credentials beyond the daemon session
cookie or the dev boot token.

## Running it

```bash
npm run web:build       # build the SPA into apps/web/dist
omnicode web            # starts the daemon, discovers dist/, opens the app
omnicode web --no-open  # print the bootstrap URL instead
```

When `omnicode web` starts the daemon from this checkout (or with
`OMNICODE_WEB_DIR=<dir>`), the daemon serves `apps/web/dist` at `/`. Opening
the printed `#token=…` URL loads the SPA, which exchanges the fragment token
for an HttpOnly session cookie, strips the fragment and talks same-origin
thereafter. Without built assets the daemon keeps its fragment-exchange
bootstrap page.

```bash
npm run web:dev        # Vite dev server on :5175
npm run web:test       # Vitest (happy-dom), 65 tests
npm run web:typecheck  # vue-tsc via web-local TypeScript 5
npm run web:lint       # Biome over web sources, tests, scripts and e2e
npm run web:build      # production build in apps/web/dist
npm run web:budget     # bundle budget gate (run after build)
npm run web:e2e        # Playwright e2e (4 specs) against the scripted daemon
npm run web:e2e:live   # live full-stack e2e (2 specs): real daemon + provider
```

Dev-server boot uses the fragment origin override:
`http://127.0.0.1:5175/#token=<token>&api=http://127.0.0.1:4040`.

## What it does

| Area | Behaviour |
| --- | --- |
| **Shell** | Resizable/collapsible sidebar (220–480 px, persisted), main view, tabbed right dock, resizable bottom terminal dock, session deep links (`?session=`), responsive tablet layout, toasts, auth/onboarding hosts |
| **Sessions & workspaces** | Open/Done/Workspaces tabs, workspace grouping derived from `work_dir`, persisted labels/pins, new chat (global/in workspace), rename, pin, archive/restore, delete, fork, undo, JSON export |
| **Chat** | Event-cursor history replay (up to 5000 events) + live streaming through one pure projector; user/assistant/tool cards; thinking blocks; goal/todo dock; queued items; find-in-transcript; copy/edit/fork actions; jump-to-bottom; virtualized large transcripts |
| **Markdown & code** | `marked` rendered through a strict DOM allowlist sanitizer (no scripts/iframes/styles/event handlers/unsafe URLs); lazy Shiki highlighting via language allowlist; ANSI-stripped tool output |
| **Tools** | Specialized cards for Read, Write/Edit/Patch diffs, Bash, Grep/Glob, WebSearch/Fetch, Agent, AskUser, Task/Cron, Skill/Memory/Todo/Goal/Plan/Notify and a safe generic fallback |
| **Composer** | Enter sends, Shift+Enter newline, input history, slash menu (`/compact`, `/btw`, `/goal`, `/model`, `/plan`, `/permissions`, `/new`, `/fork`, `/undo`, `/help`), `@` file mentions, attachments (paste/drop/picker, 8 MiB cap), model picker, permission mode, plan toggle, context chip; while busy: queue/steer toggle + stop |
| **Approvals & questions** | Four approval choices with Reject preselected; question tabs/single/multi/Other/review; plan review; all round-trip through the broker |
| **Nodes** | Workspace files with policy verdicts, read-only preview and editor save (`PUT …/fs/file`), workspace root selector; diff panel; history panel with turn restore; tasks + cron panel; usage/runtime; memory confirm/forget; skills detail/activate; plugins; MCP full admin; `/btw`; goals; admin debug |
| **Terminal** | Lazy xterm.js bound to daemon PTY over `/ws` binary frames; multi-terminal tabs, controller/observer role toggle, selection quote, reconnect, reduced-motion cursor |
| **Settings** | Searchable tabs: General/Appearance, Providers (add/edit/remove/check/discover/refresh, write-only keys), Account (device login polling, API-key login, logout, profile, usage), Agent/Advanced/Experiments (redacted config, managed locks, experiment toggles), Skills, MCP, Plugins, Connectors, Shortcuts (capture/validate/reset), Archived, About |
| **Auth & onboarding** | Server auth dialog on 401 / explicit login via `/auth/exchange`; first-run wizard (language/theme/provider/workspace/first session) |
| **Panels** | Right-dock tabs with drag reorder, close/close-others/close-right, launcher gated by `/meta` capabilities, resize and persistence through `/gui/state` |

## How it is wired

```
apps/web/src/
  api/          generated client/models (pinned), daemon.ts (envelope/auth/abort),
                transport.ts (WS multiplexer/cursors/heartbeat/backoff), routes*.ts
  design/       tokens in style.css (studio default + oc-2 alternate), ui primitives/icons
  stores/       ui, sessions, runtime, chat, config, interactions, panels, terminals,
                tasks, workspaces, btw, toasts
  features/     shell, chat, composer, tools, panels, panel host/dock, settings,
                auth, onboarding, interactions
  lib/          events.ts + eventsHelpers.ts (projector), markdown, highlight, diff,
                keymap, panels registry, guiState, prefs, boot, terminalFrames
```

- **One projector.** Replay and live events share the pure `applyEvent`; unknown
  kinds become notices instead of being dropped. `stores/chat.ts` loads history
  via `/sessions/{id}/events` and connects from the last applied `seq`.
- **One socket.** `api/transport.ts` multiplexes session subscriptions with
  per-session cursors, heartbeat pings, jittered reconnect (1 s→15 s) and
  `subscriber_overflow` resync. The client refreshes `/sessions/{id}/runtime`,
  goal and queue state on session open.
- **Generated contract.** `api/client.ts`/`api/models.ts` are byte-identical
  copies of `specs/daemon/{client.ts,client-http.ts}`, pinned by
  `tests/generated.test.ts`. The generated WS frame union now has literal
  `type` tags and an `EventPayloadMap`; regenerate with
  `omnicode daemon schema --out specs/daemon` and re-copy both files.
- **Persistence.** Non-secret UI state lives in daemon `/gui/state` under
  `web.*` keys (workspace labels, pins, per-session panel tabs/dock sizes)
  with a localStorage cache; domain truth stays in the kernel event log.
- **Auth.** Cookie mode (same-origin daemon) or dev bearer mode (`#api=`).
  The token never enters localStorage; 401 responses invoke the auth dialog.
- **Design.** Default `studio` theme is warm neutral with a gold accent (light
  `#fafaf7`/`#f3f1ea`/`#1c1a16`/`#b87f24`, dark `#0d0b08`/`#15120c`/`#f3efe3`/
  `#e5b94a`); `data-style="oc2"` keeps the alternate neutral palette. Fonts
  are self-hosted via `@fontsource-variable` (Schibsted Grotesk, JetBrains
  Mono); reduced-motion disables caret/cursor/transition animation.

## Delivery & security

- The daemon serves built assets with immutable cache headers for hashed
  files, `no-store` for `index.html`, CSP (`script-src 'self'`, no framing,
  self/data/blob images), `nosniff`, `no-referrer` and `X-Frame-Options: DENY`.
  Static path decoding rejects traversal, backslashes and NUL.
- Bundle budgets (`npm run web:budget`): initial JS ≤250 KiB gz, initial CSS
  ≤60 KiB gz, max chunk ≤500 KiB gz / 2 MiB raw, no production source maps.
  Shiki language chunks are optional and lazy-loaded.
- Markdown/tool/file output is escaped or DOM-sanitized; tests pin XSS vectors,
  URL protocol filtering and `rel=noopener`.

## Capability matrix / limits

| Surface | Status |
| --- | --- |
| Chat, composer, approvals/questions/plan review, tools, files, diff, history, tasks/cron, memory, skills, plugins, MCP, usage, goals, `/btw`, settings, providers, account, onboarding, terminals (controller/observer), panel dock | Available in web |
| Embedded browser workspace, screenshot/pin/capture host | Gated: requires the Wave 5 browser/computer-use backend or native shell; panel shows an honest notice |
| Remote control tunnel, hosts/SSH, channels | Hidden/gated until W4 remote-control/channels |
| Custom titlebar/tray/vibrancy/global OS shortcuts/updater | Native Rust desktop (W4), not the browser renderer |
| Queue item dismissal | Daemon lists pending queue items and admits them; per-item dismissal is not exposed by the current SDK |
| Attachments | Uploaded through session uploads and referenced in the prompt suffix; provider-native attachment staging is not yet in the prompt route |

## Tests

- Vitest (65 tests across 15 files): existing reducer/store/dialog/terminal/
  i18n/files/ui/shell suites plus transcript extras, markdown sanitizer/diff,
  keymap, client core (envelope/errors/401/guards/gui-state/panels/toasts),
  tool/message/virtual-list components and contract-usage path/DTO coverage.
- Playwright mock-daemon (4 specs): streamed chat + cursor reconnect,
  theme/locale reload persistence, files policy errors, right-dock files
  open/close via shortcut.
- Playwright live full-stack (2 specs, `npm run web:e2e:live`): the built SPA
  served by the real `omnicode` daemon with a mock SSE provider — cookie
  bootstrap/CSP, real provider reply + reload replay, and a real Write
  approval dialog that writes the workspace file shown in Files. Requires
  `apps/web/dist` and a built `omnicode` binary (`OMNICODE_BIN` or
  `CARGO_TARGET_DIR`); see [Verification](../project/verification.md).
- `tests/web_assets.rs` (daemon) covers serving/CSP/traversal/fallback;
  `tests/parity_routes.rs` covers capabilities, workspaces, queue, goals,
  `/btw` validation, grants and account routes; `tests/full_turn.rs` and
  `tests/tool_flow.rs` cover real provider turns, approvals and history;
  `apps/cli/tests/daemon_live.rs` covers the real CLI daemon process.
