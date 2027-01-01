# 0026 — Web UI (Vue 3 renderer over the daemon)

Status: **0026a implemented 2027-01-01**; **0026b implemented 2027-01-01** (approval/question/
plan-review dialogs and the panel set). 0026c (i18n en/zh, Playwright against a live daemon,
chunk splitting, files/editor preview) remains TODO.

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
- R8. Gates: `npm run web:test` (Vitest + happy-dom, 24 tests), `npm run web:typecheck`
  (`vue-tsc` driven through `apps/web/scripts/typecheck.mjs` with the web-local TypeScript 5,
  because the root workspace's TypeScript 7 no longer exports `typescript/lib/tsc`), Biome clean,
  `npm run web:build` (~445 kB JS / 124 kB gzip; xterm is the bulk — route-level chunk splitting
  is 0026c), file-size/stray-naming guards. A Playwright smoke against a real daemon is deferred
  to 0026c (no browser is installed here); `tests/shell.test.ts` drives the same flow against a
  fake client: open session → send prompt → streamed answer → tool card.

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

24 tests in total.

## Out of scope (0026c)

i18n en/zh, Playwright against a live daemon, files/editor preview, route-level chunk splitting
and a virtualized transcript (the current list is plain until transcripts get large).
