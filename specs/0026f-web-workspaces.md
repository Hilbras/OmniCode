# 0026f — Web workspaces, sidebar, session info and leases

Status: **implemented 2027-01-02** (WEB-13, WEB-14).

## Requirements

- R1. `stores/sessions.ts` stores typed `SessionSummary` rows, filters by
  title/path, and exposes open/archived/workspace groupings.
- R2. `stores/workspaces.ts` keeps pin ids and workspace labels in
  `/gui/state` (`web.workspace-labels`, `web.session-pins`) with localStorage
  cache; domain session state is never duplicated.
- R3. Sidebar renders Open/Done/Workspaces tabs, workspace groups (derived
  from `work_dir`), pin ordering, session rows with status/meta and inline
  workspace rename.
- R4. Session actions: new chat (global or in a workspace), rename, pin/unpin,
  archive/restore, delete (with confirmation), fork, undo, export JSON.
- R5. Global search via the Search panel (existing 0026c) with scope/kind,
  completeness reporting and hit open; session filter input remains.
- R6. Panel rail launches every dock panel with `aria-pressed` and translated
  labels; existing `data-testid="panel-*"` and `session-*` hooks are preserved.
- R7. Session header (`SessionHeader.vue`) shows editable title, workspace
  path, model/default model, permission pill, plan-mode badge, writer-lease
  indicator, token counter and info/fork/undo/export actions.
- R8. Runtime store (`stores/runtime.ts`) loads session/runtime/goal/queue and
  exposes `/meta` capabilities; `patchSession` updates model/mode/plan and
  refreshes runtime.
- R9. Goal/queue/todo dock appears above the transcript; goal pause/resume/
  cancel controls use the goal routes; queued items are listed from `/queue`.
- R10. Session URL routing (`?session=`) restores deep links.
- R11. Tests: `tests/stores.test.ts` filtering, `tests/client_core.test.ts`
  gui-state/panel behavior, Playwright e2e session list/open; typecheck pins
  generated summary/session fields.
