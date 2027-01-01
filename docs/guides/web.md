---
title: Web UI
description: The browser renderer — sessions, streaming chat, approvals, panels and terminals over the local daemon.
---

# Web UI

`apps/web` is the browser renderer. It is a Vue 3 single-page app that talks **only** to the local
daemon (`omnicode web` / hidden `omnicode daemon`) through the generated HTTP + WebSocket contract —
it never reads session files or the engine directly, and it holds no credentials beyond the daemon
token it was booted with.

## Running it

```bash
omnicode web            # starts the daemon (if needed) and opens the browser
omnicode web --no-open  # print the URL instead
```

The daemon serves a bootstrap page that moves the token out of the URL fragment into a session
cookie. When you develop the SPA instead of using that page, pass the daemon origin and token in the
fragment — the app strips them from the address bar and keeps the token in memory only:

```
http://127.0.0.1:5175/#token=<daemon token>&api=http://127.0.0.1:4040
```

```bash
npm run web:dev        # Vite dev server on :5175
npm run web:build      # production build in apps/web/dist
npm run web:test       # Vitest (happy-dom)
npm run web:typecheck  # vue-tsc against tsconfig.json (web-local TypeScript 5)
npm run web:lint       # Biome over the web sources, tests, scripts and e2e
npm run web:e2e        # Playwright e2e against the scripted daemon (3 specs)
```

## What it does

| Area | Behaviour |
| --- | --- |
| **Sessions** | Sidebar list with title search, new chat, active highlight, live/offline indicator |
| **Chat** | Streaming transcript: user/assistant/tool cards, collapsible thinking, escaped markdown, token counter, notices (compaction, budgets, goals) |
| **Composer** | Enter sends, Shift+Enter adds a newline, inline errors, current `seq` |
| **Approvals** | Four choices in the TUI's order with **Reject preselected**, keys `1`–`4` / `Enter` / `Esc`, reject-with-feedback |
| **Questions** | One tab per question plus review/submit, single/multi select, an implicit "Other" free-text answer |
| **Plan review** | Approve the plan or request changes with required feedback |
| **Terminal** | xterm.js bound to a daemon PTY over the `/ws` binary frame protocol (input, resize, EOF, exit); loaded lazily as its own chunk |
| **Files** | Read-only workspace browser and file preview through the policy-checked FS routes; refusals show the policy verdict (`outside`/`hard_denied`/`sensitive`) |
| **Search** | Transcript search over the kernel index with session scope, kind filters, honest completeness and opening a hit's session |
| **Usage** | Event cursor, context tokens and the session's live `/runtime` flags |
| **MCP** | List servers, add a stdio server, enable/disable, remove, test, start OAuth in a new tab |
| **Skills & plugins** | Catalog with source/trust, plugin enable/disable, loader diagnostics |
| **Memory** | Status filter, confirm (unverified → trusted), forget with a reason |
| **Tasks & settings** | Background tasks of the session; persisted theme (light/dark) and language (English/中文), default model and provider rows |

Destructive provider and MCP credential editing stays in the TUI and CLI for now.

## How it is wired

```
apps/web/src/
  api/client.ts, api/models.ts   generated contract copies (byte-pinned to specs/daemon)
  api/daemon.ts                  envelope, DaemonError, identity headers, WS ticket + cursor reconnect
  i18n/                          en + zh dictionaries, reactive t(key, vars), persisted locale
  lib/events.ts                  one pure applyEvent(state, event) reducer (replay == live)
  lib/prefs.ts                   localStorage prefs (theme, locale) with safe fallbacks
  lib/terminalFrames.ts          /ws terminal binary codec (mirrors the daemon byte for byte)
  lib/markdown.ts                escaped markdown (model output is never trusted markup)
  stores/                        Pinia: sessions, chat, config, tasks, ui, interactions, terminals
  features/                      shell, chat, composer, approvals, questions, plan, panels (incl. files)
```

- **One reducer.** Replay and live frames run through the same `applyEvent`; it is pure
  (copy-on-write), moves the `seq` cursor forward only, and turns unknown event kinds into a notice
  instead of dropping them. A test asserts replaying a prefix then the rest equals replaying it all.
- **Generated contract, never hand-written types.** `api/client.ts` and `api/models.ts` are copies of
  `specs/daemon/client.ts` and `specs/daemon/client-http.ts`, and a test fails when they drift.
  Regenerate with `omnicode daemon schema --out specs/daemon` and re-copy both files.
- **Runtime frame guards.** The generated frame interfaces declare `type: string` (not a literal
  union), so `ServerFrame` does not narrow in TypeScript; the client exposes `isEventFrame`,
  `isApprovalRequest`, `isApprovalResolved`, `isQuestionRequest` and `isQuestionResolved` instead.
- **Reconnect.** The socket subscribes with an `after` cursor and reconnects with capped exponential
  backoff (1 s → 15 s), resuming from the last applied `seq`; the reducer makes the replay
  idempotent and the connection indicator follows the socket state.
- **i18n and preferences.** `t(key, vars)` reads a reactive locale, so switching language in
  Settings re-renders the shell; dictionaries are kept in key + placeholder parity by a test.
  Theme (`omnicode.theme`) and locale (`omnicode.locale`) persist in localStorage and are applied
  before mount; `<html lang>` follows the locale.
- **Terminal frames.** `[kind][id_len][terminal id][payload]` — `0x01` output (`seq u64`), `0x02`
  EOF, `0x03` exit (`i32::MIN` = none), `0x04` resized; client `0x10` input, `0x11` resize. Input and
  resize are controller-only, which the daemon enforces. The xterm panel is lazy-loaded, so xterm
  ships as its own `TerminalPanel-*.js` chunk (~337 kB / ~85 kB gzip) while the initial shell stays
  ~133 kB / ~47 kB gzip.

## Design tokens

The palette and semantic tokens mirror the reference renderer: a 12-step grey ramp with alpha
variants, a per-theme palette (`neutral`, `ink`, `primary`, `accent`, `success`, `warning`, `error`,
`info`, `diffAdd`, `diffDelete`) and semantic groups (`background-*`, `text-*`, `icon-*`,
`border-*`, `surface-*`) with hover/selected/disabled/focus states. Type is 13/14/16/20 px at
weights 440/530/670 (Inter), radii run 2–10 px plus a 12 px dock, and the shell uses the dock layout:
a padded canvas with rounded dock surfaces and hairline borders. Light and dark themes switch through
`data-theme` on `<html>` and persist in localStorage; the terminal re-colours on theme change and
disables its cursor blink under `prefers-reduced-motion`. The shell is responsive down to tablet
widths (sidebar narrows at 1024 px / 860 px) and a collapsed sidebar keeps a labelled reopen control.

## Testing

`npm run web:test` runs Vitest with happy-dom (36 tests): reducer determinism and replay-prefix
equality, the stores, the generated-contract pin, the dialog state machines and their round trips
through the daemon routes, the terminal frame codec, i18n parity/persistence, theme persistence and
shell accessibility (collapsed-sidebar control, `aria-pressed`, Chinese labels), the files panel
(listing, navigation, preview and `forbidden_path` verdicts) and search scoping, plus a shell smoke
test that mounts the app against a fake client, sends a prompt and asserts the streamed markdown
answer and a tool card.

`npm run web:e2e` runs the Playwright suite (`apps/web/e2e/chat.spec.ts`, 3 specs) against a
scripted HTTP + WebSocket daemon (`e2e/mock-daemon.ts`) serving the generated contract shapes:
a full streamed chat turn followed by a dropped socket that reconnects from the last applied `seq`,
theme/locale persistence across a reload, and the files panel previewing a file and showing a policy
refusal. Locally set `PLAYWRIGHT_CHROMIUM_PATH` to reuse an installed Chromium-family browser;
otherwise run `npx playwright install chromium` (CI does this).

## Notes and limits

- The token lives in memory only; localStorage holds only the non-secret theme and locale
  preferences.
- The transcript list is plain, not virtualized yet (fine for typical sessions).
- `/providers` and `/models` are not typed in the generated contract yet, so the settings panel keeps
  a documented local interface until the daemon types those responses.
- The files panel is a read-only preview (no editor save yet); the daemon already exposes
  `PUT …/fs/file` for a later editor pass.
