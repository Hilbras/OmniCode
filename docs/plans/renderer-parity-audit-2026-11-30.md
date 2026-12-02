# Renderer parity and performance audit — 2026-11-30

Scope: `apps/omnicode-web` (vendored Kimi renderer) after the 1.6.9 settings and
update work. Read-only audit; no code changed for this document.

## Surface inventory

| Surface | State | Evidence |
|---|---|---|
| Chat transcript, composer, queue, approvals | Wired | `app-components/chat/*`, live sessions |
| Sidebar sessions/workspaces, pinned, search | Wired | `SessionListPanel.vue`, `WorkspaceGroup.vue`, `PinnedSessionList.vue` |
| Terminal panel | Wired (xterm + server WS) | `components/terminal/PanelTermTab.vue`, `useNativeTerminal.ts`, `@xterm/*` |
| Browser panel | Wired (overlay + tabs) | `components/browser/PanelBrowserTab.vue`, `browser-overlay.ts`, `lib/browser*` |
| Settings pages | Wired, extended in 1.6.9 | `components/settings/*`, v2 catalog/MCP routes |
| Inspector/context panels | Wired | `inspector/*`, `panelComponents.ts` |
| Desktop shell (window, updater, deep links) | Wired | `apps/omnicode-desktop` |

The earlier "terminal/browser panels are stubs" note is stale: both have full
components, server handlers and xterm dependencies.

## Findings

1. **Test coverage is the weak point.** `apps/omnicode-web/test` has four files
   (10 tests: model search, file icons, icon registry, byte/duration formatting).
   The vendored tree has no test files of its own. Every settings, terminal, browser and transcript
   change since the port has been validated by typecheck/build/manual use only.
   Highest-value additions: settings form builders (pure), MCP/catalog wire
   mappers, terminal tab lifecycle, browser tab clone/menu helpers — all
   testable without mounting a full page.
2. **Performance has instrumentation but no budget.** The renderer reports
   `boot-stage` / `ui-ready` through `startupMilestones.ts` to the desktop shell,
   but nothing asserts a threshold. Desktop cold start is dominated by the
   Node server utilityProcess (engine boot), not the renderer bundle.
3. **Dead-surface risk is low but untracked.** No TODOs/FIXMEs remain in the
   panel/terminal/browser directories; the risk is unused adapter paths that no
   guard notices. A one-off "every panel type has a component and a test"
   inventory would prevent silent rot.
4. **Large-session behaviour is unmeasured.** Transcript rendering and search
   have no synthetic large-session fixture in CI.

## Proposed follow-ups (ordered)

1. Add pure-function tests for the settings panels' wire mapping and form
   validation (catalog create/import, MCP add/locator, update speed/ETA
   formatting). Cheap, no DOM.
2. Add a boot-budget check: parse the desktop milestone log in an e2e run and
   fail when `ui-ready` exceeds a generous ceiling on CI.
3. Add a large-session fixture test for transcript mount + search latency.
4. Inventory panel types → component/test, fail when a type has no renderer.

None of these block shipping; they are the quality backlog for the next cycle.
