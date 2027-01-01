# 0026 — Web UI (Vue 3 renderer over the daemon)

Status: **0026a implemented 2027-01-01** (`apps/web`). 0026b (approvals/questions/plan review +
panels) and 0026c (i18n/themes/Playwright/full panels) remain TODO.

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
- R7. Tokens and theme (`style.css`, `stores/ui.ts`): gold accent, dark/light tokens via
  `data-theme` on `<html>`; components carry scoped styles.
- R8. Gates: `npm run test --workspace @omnicode/web` (Vitest + happy-dom, 12 tests),
  `vue-tsc`/`tsc --noEmit` clean, Biome clean, `npm run build --workspace @omnicode/web`
  (~88 kB JS / 34 kB gzip), file-size/stray-naming guards. A Playwright smoke against a real
  daemon is deferred to 0026c (no browser is installed here); `tests/shell.test.ts` drives the
  same flow against a fake client: open session → send prompt → streamed answer → tool card.

## Tests

- `apps/web/tests/events.test.ts` (6): user/assistant streaming, second turn, tool cards
  (ok/error), determinism and replay-as-prefix, notices for usage/compaction/unknown kinds, and
  no mutation of the input state.
- `apps/web/tests/stores.test.ts` (3): session filtering, chat reducer wiring/seq cursor, config
  getters.
- `apps/web/tests/shell.test.ts` (2): shell smoke (mount, open, prompt, streamed markdown answer,
  tool card status) and the no-token banner.
- `apps/web/tests/generated.test.ts` (1): the bundled contract copies match `specs/daemon`.

## Out of scope (0026b–c)

Approvals/questions/plan-review dialogs, terminal/files/search/usage panels, provider/MCP/skills/
plugins/memory management, i18n en/zh, Playwright against a live daemon, virtualized transcript
(the current list is plain until transcripts get large).
