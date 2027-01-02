# 0026 — Web UI (Vue 3 renderer over the daemon)

Status: **0026a implemented 2027-01-01**; **0026b implemented 2027-01-01** (approval/question/
plan-review dialogs and the panel set); **0026c implemented 2027-01-01** (en/zh i18n, files
panel, persisted theme/locale, a11y + responsive tablet, lazy xterm chunk, Playwright e2e).

> Advanced parity (WEB program, 2027-01-02) continues in `0055-daemon-web-contract.md` and
> `0026d-web-foundation.md` through `0026i-web-quality.md`.

Behavior reference: `.tmp/plan/archive/15-web-ui.md` (behavior only; nothing was ported).

## Requirements

### 0026a — Shell: generated client, stores, event reducer, sidebar, chat, composer

- R1. The app talks to the daemon only through the generated contract
  (`apps/web/src/api/{client,models}.ts` are byte-identical copies of
  `specs/daemon/{client.ts,client-http.ts}`, pinned by `tests/generated.test.ts`) and one thin
  client (`api/daemon.ts`): uniform envelope parsing (`{ok, data, error, request_id}` typed as
  `Envelope<T>`), `DaemonError{code,message,status}`, client identity headers
  (`x-omnicode-client-*`, ui mode `web`), sessions list/get/create, prompt, messages, a one-shot
  WS ticket and a socket that subscribes with an `after` cursor and reconnects with capped
  exponential backoff (1 s → 15 s). The token comes from the URL fragment
  (`#token=…&api=…`, `lib/boot.ts`), is stripped from the address bar and kept in memory only.
- R2. Chat state is one deterministic reducer (`lib/events.ts`): `applyEvent(state, event)` is
  pure (copy-on-write) and maps `prompt_submitted`/`steer_delivered` to user turns,
  `thinking_delta`/`thinking`, `assistant_delta`/`assistant_message` (streaming until the latter),
  `tool_call_started`/`tool_call_finished`/`tool_result` to tool cards with `running|ok|error`
  and output, `usage`/`context_usage` to the token counter, `compaction_applied`/
  `budget_reached`/`goal_updated` to a notice, ignores session-lifecycle kinds and turns unknown
  kinds into a notice instead of dropping them. The `seq` cursor only moves forward, so replay and
  live delivery share the reducer (`applyEvent` determinism, replay-is-partial-prefix and
  no-mutation unit tests).
- R3. Pinia stores (`stores/`): `sessions` (list, title filter, create), `chat` (open → replay +
  live, `push` for locally known events, connection flag), `config` (provider rows + default
  model; local interfaces documented until the daemon types those routes), `tasks` (per-session
  background tasks), `ui` (open session, dock panel, draft, theme).
- R4. Shell (`features/shell/AppShell.vue`, `Sidebar.vue`, `TasksPanel.vue`,
  `SettingsPanel.vue`): sidebar with new-chat, session search and list (active highlight), Tasks
  and Settings entries and a live/offline indicator; main pane switches between chat, tasks and
  settings; a bootstrap banner when no token is present. The settings panel shows the theme
  switch, default model and provider rows (editing lands with 0026b/c).
- R5. Chat (`features/chat/ChatPane.vue`, `MessageCard.vue`): transcript with user/assistant/tool
  cards, thinking in a collapsible block, streaming caret (disabled under
  `prefers-reduced-motion`), escaped markdown (`lib/markdown.ts`: fenced code, inline code, bold,
  italics, links — model text is never trusted markup) and a token counter.
- R6. Composer (`features/composer/Composer.vue`): textarea, Enter sends / Shift+Enter newline,
  disabled while sending, inline error and the current `seq`.
- R7. Tokens and theme (`style.css`, `stores/ui.ts`): dark/light themes via `data-theme` on
  `<html>` (the semantic palette is specified in R14); components carry scoped styles.
- R8. Gates: `npm run web:test` (Vitest + happy-dom, 36 tests), `npm run web:typecheck`
  (`vue-tsc` driven through `apps/web/scripts/typecheck.mjs` with the web-local TypeScript 5,
  because the root workspace's TypeScript 7 no longer exports `typescript/lib/tsc`), Biome clean,
  `npm run web:build` (~133 kB initial JS / 47 kB gzip plus a lazy ~337 kB / 85 kB gzip terminal
  chunk — R18), file-size/stray-naming guards, and `npm run web:e2e` (R19). `tests/shell.test.ts`
  drives the chat flow against a fake client: open session → send prompt → streamed answer →
  tool card.

### 0026b — Approvals, questions, plan review

- R9. Approval dialog (`features/approvals/{approval.ts,ApprovalDialog.vue}`,
  `stores/interactions.ts`): the four TUI choices in order (Approve once, Approve for this
  session, Reject, Reject with feedback) with **Reject preselected**; keys `1`–`4`,
  ArrowUp/Down, `Enter` confirms the selection, `Esc` rejects; "Reject with feedback" opens a
  textarea and submits only non-empty feedback as `{decision: "deny", reason}`. The dialog
  previews `action` (or pretty-printed `args`), double-click expands the preview, and the title
  uses the TUI copy (`Run this command?`, `Write this file?`, `Ready to build with this plan?`,
  `Approve <tool>?`). Decisions POST `/api/v1/approvals/{id}` with `{decision, reason:
  null|string}` and the request leaves the store (`starts on Reject and maps keys 1-4`,
  `collects feedback … requires text`, `Esc cancels …`, `uses the TUI copy …`).
- R10. Question dialog (`features/questions/{question.ts,QuestionDialog.vue}`): one tab per
  question plus a review/submit tab, `ArrowRight`/`Tab` and `ArrowLeft` for tabs, `Esc`
  dismisses; single-select replaces, multi-select toggles, and the implicit "Other" free text
  clears a single-select choice when filled. The review tab lists every question with its answer
  (or `unanswered`), Submit is enabled only when all are answered, and the payload is
  `{question text: answer}` with multi-select joined by `, `
  (`collects single, multi and free-text answers into the payload`,
  `single-select replaces …`).
- R11. Plan review (`features/plan/PlanReview.vue`): renders the plan document as escaped
  markdown with "Approve plan" and "Request changes" (a feedback textarea; feedback is required
  before submitting).
- R12. Interaction plumbing: `stores/interactions.ts` adds on `approval_request`/
  `question_request` frames, removes on `approval_resolved`/`question_resolved`, can refresh the
  pending lists over HTTP for a late joiner, and answers through the REST routes;
  `features/interactions/InteractionHost.vue` mounts one dialog at a time (oldest approval
  first, then questions) and is part of the shell. The generated frame interfaces declare
  `type: string`, so the client exposes runtime guards (`isApprovalRequest`, …) instead of
  relying on union narrowing (`tracks approval_request / approval_resolved frames`).

- R13. Panels (`features/panels/*`), reachable from the sidebar rail and rendered in the main
  dock: **terminal** (xterm.js bound to a daemon PTY over the `/ws` binary protocol —
  `lib/terminalFrames.ts` mirrors the Rust codec byte for byte with `lib/terminalFrames` unit
  tests; the panel creates/attaches/resizes/closes terminals via `stores/terminals.ts`),
  **search** (kernel index with kind filter and honest completeness), **usage** (event cursor,
  context tokens, `/runtime` flags), **MCP** (list, add stdio, enable/disable, remove, test,
  start OAuth which opens the authorization URL), **skills & plugins** (catalog, diagnostics,
  enable/disable), **memory** (status filter, confirm, forget), **tasks** and **settings**
  (theme, default model, provider rows). Every panel has a typed empty state and surfaces the
  daemon's error message.
- R14. Design system: tokens mirror the reference UI (`palette` neutral/ink/primary/accent/
  success/warning/error/info/diff for the default `oc-2` theme, a 12-step grey ramp with alpha
  variants, semantic `background`/`text`/`icon`/`border`/`surface` groups with
  hover/selected/focus states, the 13/14/16/20 px type scale at weights 440/530/670 with Inter,
  radii 2–10 px plus a 12 px dock, xs/md shadows, focus-visible rings, thin scrollbars, reduced
  motion) and the shell uses the dock idiom (padded canvas, rounded dock surfaces).

### 0026c — i18n, files panel, a11y/responsive, chunk split, Playwright

- R15. i18n (`apps/web/src/i18n/{en,zh,index}.ts`, `lib/prefs.ts`): en and zh dictionaries cover
  the same keys with identical `{placeholders}` (`tests/i18n.test.ts` parity); `t(key, vars)` reads
  the reactive locale so templates re-render on switch; the Settings panel switches languages,
  updates `<html lang>` (`en` / `zh-CN`) and persists `omnicode.locale` in localStorage (restored
  at boot by `initLocale`). Shell, chat, dialogs and panel chrome are translated; approval option
  labels and tabs use dictionary keys while `approvalTitle` keeps the TUI copy.
- R16. Files panel (`features/panels/FilesPanel.vue`, dock panel `files`): lists the open
  session's workspace through `GET /api/v1/sessions/{id}/fs?path=`, enters directories, goes up,
  previews UTF-8 files through `GET …/fs/file?path=`, marks `sensitive` entries and shows
  `truncated`. Refusals surface the daemon message and the `forbidden_path` `verdict` (`Blocked by
  path policy (outside|hard_denied|sensitive)`); binary/404 errors show the daemon message.
  `tests/files.test.ts` covers listing/navigation/preview, the policy verdict and the
  no-session state.
- R17. Theme, accessibility and responsive: the light/dark choice persists (`omnicode.theme`,
  restored and applied to `<html data-theme>` before mount — `tests/ui.test.ts`); the terminal
  re-colours on theme change and disables its cursor blink under `prefers-reduced-motion`;
  dialogs carry `aria-labelledby`, the rail exposes `aria-pressed`, the connection indicator is
  `role="status"`, a collapsed sidebar keeps a labelled reopen control, and the shell narrows its
  sidebar at 1024 px / 860 px for tablet widths; dialogs cap their width to the viewport.
- R18. Bundle split (`AppShell.vue` lazy `defineAsyncComponent` TerminalPanel): xterm.js loads on
  demand as its own `TerminalPanel-*.js` chunk (~337 kB / ~85 kB gzip) so the initial shell
  stays ~133 kB / ~47 kB gzip.
- R19. Playwright e2e (`apps/web/playwright.config.ts`, `e2e/mock-daemon.ts`,
  `e2e/chat.spec.ts`, `npm run web:e2e`): the built SPA runs in Chromium against a scripted
  HTTP + WebSocket daemon in the generated contract's envelope/frame shapes. Three specs: a
  streamed chat turn (user card, streamed markdown, tool card, token counter) then a dropped
  socket reconnects and subscribes with `after` = last applied `seq` (7) and receives a late
  event; theme + locale persist across a fresh document load; the files panel previews a file
  and shows a policy refusal (403 `forbidden_path` `sensitive`). Console/page errors are asserted
  empty (expected refusals and the deliberate socket drop filtered). Locally
  `PLAYWRIGHT_CHROMIUM_PATH` can point at an installed Chromium-family browser; CI installs
  Playwright's Chromium.

## Tests

- `apps/web/tests/events.test.ts` (6): user/assistant streaming, second turn, tool cards
  (ok/error), determinism and replay-as-prefix, notices for usage/compaction/unknown kinds, and
  no mutation of the input state.
- `apps/web/tests/stores.test.ts` (3): session filtering, chat reducer wiring/seq cursor, config
  getters.
- `apps/web/tests/shell.test.ts` (2): shell smoke (mount, open, prompt, streamed markdown answer,
  tool card status) and the no-token banner.
- `apps/web/tests/generated.test.ts` (1): the bundled contract copies match `specs/daemon`.
- `apps/web/tests/dialogs.test.ts` (9): approval keys/default/feedback/Esc, question
  single/multi/free-text payloads and tab wrap, the dialogs mounted against the store (decide and
  answer POST the right bodies and clear the pending row) and frame-driven add/remove.
- `apps/web/tests/terminalFrames.test.ts` (3): input/resize encoding and output/EOF/exit/resize
  decoding match the Rust layout, truncated and unknown frames are rejected.
- `apps/web/tests/i18n.test.ts` (4): en/zh key and placeholder parity, interpolation and key
  fallback, locale switch + `<html lang>` + persistence/restore, invalid stored value ignored.
- `apps/web/tests/ui.test.ts` (4): theme defaults/persistence/restore and fallback; collapsed
  sidebar reopen control + active panel `aria-pressed`; Chinese shell labels after locale switch.
- `apps/web/tests/files.test.ts` (4): files listing/navigation/preview, `forbidden_path` verdict
  rendering, no-session empty state, search session scope + incompleteness + opening a hit.

36 Vitest tests in total. `apps/web/e2e/chat.spec.ts` adds 3 Playwright specs (R19).

## Out of scope

Virtualized transcript (the current list is plain until transcripts get large), provider/MCP
credential editing in the web UI (TUI/CLI only), and saving edits from the files panel (it is a
read-only preview; writes exist on the daemon `PUT …/fs/file` route).
