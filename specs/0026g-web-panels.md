# 0026g — Web panels: files, diff, history, terminal, secondary panels

Status: **implemented 2027-01-02** (WEB-15..WEB-17).

## Requirements

- R1. Files panel browses the session workspace through policy-checked FS
  routes, shows sensitive badges/size/kind, honors `truncated`, and renders
  the daemon verdict (`Blocked by path policy (...)` + message) on errors.
- R2. Files panel lists workspace roots (`/sessions/{id}/workspaces`) and
  scopes listings to the selected root when multiple exist.
- R3. Preview keeps escaped plain text (`pre.content`) for compatibility;
  Edit toggles a textarea with Save through `PUT …/fs/file` (`overwrite:true`)
  and reports save errors via toast.
- R4. Diff panel shows recorded turn diffs from `/history`/`/history/{turn}`
  with a turn selector and line coloring; `DiffView.vue` renders add/del/ctx/
  hunk lines.
- R5. History panel lists recorded turns with per-turn file chips, loads the
  turn diff and restores through `POST …/history/{turn}/restore` with
  success/error toasts.
- R6. Files/diff/history sensitive operations never bypass daemon policy.
- R7. Tests: `tests/files.test.ts` (list/enter/up/preview/refusal/no session),
  `tests/markdown.test.ts` diff helpers, Playwright files spec.
- R8. Terminal panel remains lazily loaded (xterm separate chunk) and binds
  to daemon PTY over the `/ws` binary protocol (input/resize/EOF/exit).
- R9. Multi-terminal tabs list live terminals, switch selection, create new,
  close, reconnect and show closed/error states.
- R10. Controller/observer role toggle requests the role through the ticket
  endpoint and reattaches; selection quote inserts terminal selection into
  the composer draft.
- R11. Theme changes recolor xterm; reduced motion disables cursor blink.
- R12. Terminal dock wraps the panel in a resizable bottom drawer with close.
- R13. Tests: `tests/terminalFrames.test.ts` codec; typecheck/build pin lazy
  chunk; Playwright not required for PTY in CI (real daemon smoke optional).
- R14. Tasks panel: task list with status/kind/command and stop for active
  tasks; cron list with next fire, add (schedule/prompt/recurring) and delete.
- R15. Usage panel: session, event cursor, context tokens, input/output/cache
  usage, runtime flags, goal/todo counts and role/lease summary with refresh.
- R16. Memory panel: status filter, list, detail (trust/sensitivity/scope/
  timestamps/tags), confirm and forget with reason.
- R17. Skills/plugins panel: skills catalog + detail body + activation, plugin
  install from local directory, enable/disable, remove, diagnostics and host
  version.
- R18. MCP panel: list/add stdio/http/sse, edit config JSON, enable/disable,
  remove, test result, OAuth start (opens URL)/revoke, pending/ready badges.
- R19. Btw panel: `/btw` side-question history with prompt/thinking/answer/
  tool-call badges and inline ask form, backed by the btw store.
- R20. Goal panel: current goal card with status/budget counters and
  pause/resume/block/cancel actions; create/replace form.
- R21. Debug panel reads admin debug routes and shows disabled errors; browser
  panel is an explicit capability notice (no fake chrome); remote-control/
  hosts remain hidden until backend waves.
