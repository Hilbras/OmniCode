# 0026e — Web chat: transcript, tool cards and composer 2.0

Status: **implemented 2027-01-02** (WEB-09..WEB-12).

## Requirements

### 0026e-1 — Transcript projector (WEB-09)

- R1. `lib/events.ts` exports a pure `applyEvent(current, event)` preserving
  replay==live determinism, no input mutation, monotonic `lastSeq` and unknown
  kind notices (`event <kind>`).
- R2. Event families handled: prompts (incl. hidden), steer dedupe, assistant
  text/thinking deltas and final messages, legacy `tool_call_started` and real
  `tool_call` batches, tool results with metadata/truncation/cache/error,
  usages/context tokens, compaction/goal/budget notices, todo updates,
  file changes/turn diffs, retry/guard/skill/notify/turn outcome notices, and
  note errors.
- R3. Real SDK event payload shapes are supported alongside the legacy
  assistant-visible test events (`assistant_delta {thinking}`, `tool_call
  {calls}`, `tool_result {call_id}`).
- R4. `stores/chat.ts` loads history pages from `/sessions/{id}/events` (up to
  5000 events/10 pages), applies them through the projector, then connects
  the socket from the last applied `seq`; mocks without `/events` still work.
- R5. `applyEvents` batch application is deterministic; `tests/events.test.ts`
  and `tests/transcript_extra.test.ts` pin the behavior.
- R6. Goal/todo/file state lives in typed projector state (`goal`, `todos`,
  `fileChanges`, `turnDiffs`, `usage`, `contextTokens`, `promptRunning`).
- R7. Forward-compatible: unknown kinds never crash or break replay.

### 0026e-2 — Transcript UI (WEB-10)

- R8. `ChatPane.vue` shows the session header, live/loading indicators, notices,
  queued items, goal/todo dock, transcript, empty state, local transcript
  find (match count) and copy-conversation.
- R9. `VirtualList.vue` renders all rows for small transcripts and windows
  large transcripts by estimate/scrollTop/viewport with overscan.
- R10. Follow-end lock: appends scroll to bottom while following; scrolling up
  shows a jump-to-bottom control and stops auto-scroll.
- R11. `MessageCard.vue` renders user bubbles (plain text, hidden/steered
  markers, edit/fork actions), assistant markdown + collapsible thinking,
  streaming caret, copy action, and delegates tool cards.
- R12. Markdown rendering uses `marked` plus a strict DOM allowlist sanitizer
  (drops script/iframe/style/object/form/svg/math, strips `on*`/style attrs,
  restricts link/image schemes, adds `target=_blank rel=noopener noreferrer`).
- R13. Code blocks are enhanced lazily with Shiki via a dynamic import and a
  language allowlist/alias normalization; tool output strips ANSI escapes.
- R14. Media/attachments are represented by composer chips and uploads; the
  transcript tolerates attachment-like media payloads without raw HTML.
- R15. Tests: `tests/markdown.test.ts` XSS corpus/diff helpers,
  `tests/components_extra.test.ts` message card/virtual list.

### 0026e-3 — Tool cards (WEB-11)

- R16. `ToolCard.vue` dispatches by tool name with labels/titles and status
  badges (running/ok/error), cached/truncated badges, collapsible arguments
  and copy-output action.
- R17. Specialized presentation: Read (file + numbered-style output), Write/
  Edit/ApplyPatch (line diffs from `diff`/patch parser), Bash (command +
  stripped output), Grep/Glob/Lsp (pattern/path + output), WebSearch/Fetch
  (query/url + safe link + output), Agent/Task/Cron/Skill/Memory/Todo/Goal/
  Plan/Notify (structured summary), Browser/Computer (generic gated cards),
  generic JSON fallback.
- R18. Unknown tools render safely escaped args/output; no raw HTML injection.
- R19. Existing selectors `.card.tool`, `[data-status]`, `.output` are
  preserved for compatibility tests/e2e.
- R20. Tests: `tests/components_extra.test.ts` (Bash ANSI/Edit diff/fallback).

### 0026e-4 — Composer 2.0 (WEB-12)

- R21. `Composer.vue` + `composables` provide a per-session draft bound to UI
  state, auto-growing textarea, IME guard, Enter send, Shift+Enter newline,
  input history (ArrowUp/Down), slash menu and `@` file mention menu fed by
  workspace FS.
- R22. Busy behavior: running detection from projector/runtime; toggle between
  queue and steer; stop button calling `/cancel`; after send while busy the
  queue refreshes.
- R23. Slash commands backed by real routes: `/compact`, `/btw`, `/goal`,
  `/model`, `/plan`, `/permissions`, `/new`, `/fork`, `/undo`, `/help`;
  unknown slash commands surface an inline error.
- R24. Controls: model picker from catalog aliases (sets session override +
  default config), permission mode select (manual/auto/yolo), plan-toggle
  button, context token chip, attachment picker/paste/drop (8 MiB cap, base64
  upload, chips + reference suffix), send button states.
- R25. Inline errors and grant-aware disabled state; no secrets stored.
- R26. Tests: existing shell e2e flow (Enter sends, subprocess prompt) plus
  typecheck/lint and `tests/client_core.test.ts`; slash/mention/menus covered
  by typecheck and Playwright smoke.
