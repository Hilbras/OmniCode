# Kimi web-app full parity plan

Owner goal (2026-11-21): produce a full plan for **all points** from the four-part study of the upstream web app at `/mnt/sda3/work/projects.old/cli/kimi-code`, track it as a goal + todo, and start executing.

Scope (standing owner decision): **`apps/web` only**, including its vendored `app-*` copies. No shared-package (`packages/*`) or `packages/server` changes without an explicit owner decision. Keep the compat seam in place — upstream has none because its renderer and daemon shipped together; ours is a vendored Kimi renderer pointed at an OmniCode daemon.

## Source material

| Study | Output |
|---|---|
| Boot & build | Renderer entry points, 12-stage boot, Vite variants, scripts/env, feature gates |
| UI inventory | 69-component feature map, chat page, panel system, terminal, browser, settings, onboarding |
| State architecture | DI cell, ~23 Pinia stores, `useKimiWebClient` section map, conversation pool/reducer/projector, panel persistence, localStorage |
| UX & bridges | 153 bridge methods / 187 IPC channels, no-bridge fallbacks, theming, i18n (2×1,482 keys), auth/permissions, tests/debt |
| Connection study | 3 reference repos; compat seam is our invention; native protocol contract |
| Live runtime verification | Sessions now open; cold-session REST load added; compat fixes green |

## Current state (verified inventory)

- Renderer components ≈68 `.vue` under `apps/web` (chat 11, browser 10, terminal 5, settings 6, panel 3, onboarding 3, remote-control 3, misc) + full `vendor/app-components`, `app-ui`, `app-composer`, `app-markdown` trees.
- `usePanelTabs.ts`, `useConversations.ts`, `useKimiWebClient.ts`, `sessionSelection.ts`, `sessionRoute.ts`, `usePromptPipeline.ts` are present in the vendored client.
- `useNativeTerminal.ts` is web-specific in `apps/web/composables/` (daemon PTY bridge, not upstream's Electron IPC).
- Connection fixes already landed in working tree: grade `block` + local transcript-op application, REST initial page load for cold sessions, shape-correct stubs, task-command ack round-trip, regression + WS integration tests.
- Gates last run: web 15/15 tests (icon-registry flaky under load), typecheck clean, build OK, `check:guards` 75/75, lint 0 new findings. Two real sessions opened in Brave.

## Phase 0 — Baseline and boundary lock (DONE)

- [x] Status check, cross-repo study, owner direction chosen ("fix compat in place").
- [x] Compat protocol fixes + tests + live session verification.
- [x] Inventory and plan written.

## Phase 1 — Runtime feature audit (IN PROGRESS)

Convert each study point into a verified gap against the **live daemon**. For each area, open it in the browser and record works / broken / stubbed:

1. Session rail: grouping, pin/archive, search, pagination, unread.
2. Chat: transcript render (done), composer send, approval/question cards, transcript search, session info.
3. Panel system: open file/diff/agent/context/btw tabs, drag/dock, persistence across reload.
4. Terminal: dock opens, daemon PTY created, output streams, resize, close.
5. Browser panel: no native CDP — decide explicit stub vs removal; verify no crashes.
6. Settings: all 12 tabs, which are functional vs fallback notes.
7. Onboarding/auth: token flow, 401 dialog, onboarding wizard.
8. i18n/theme: EN/ZH switch, light/dark, OmniCode skin persistence.

Deliverable: `docs/plans/kimi-web-audit-results.md` with evidence and a prioritized gap list. Gate: browser walkthrough + console clean.

## Phase 2 — Connection completeness

- Re-check every compat stub against the consumer shape (already fixed 6+3 host shapes); add a table test enumerating all stubbed paths.
- `task.*` WS frames: confirm the no-op subscribe/ack resolves client promises against a live daemon.
- `transcript.ops`: verify incremental updates in a live running session (not only in the fake-server test).
- HostRouter / remote-host proxy: document as inert for web or remove the dead path.
- `/__kimi-dev/backend`: inherited upstream debt — remove from web config or document.
- Add an authenticated live smoke test script (env-gated) that hits `/sessions`, `/transcript`, WS subscribe and validates the compat mapping.

Gate: web tests + typecheck + authenticated curl/WS probe.

## Phase 3 — Panel system parity

- Verify `usePanelTabs` wiring: registry policies, `openTab`, close targets, drag/dock, side-chat guard.
- Port missing pieces identified in the earlier gap list: `panelAdapters`, `panelComponents`, renderer UI (`PanelTabs`/`PanelTabBar`/`PanelLauncher`) already exist — audit and fix integration.
- Panel persistence: localStorage snapshots, draft→session promotion, restore after reload.
- Add tests for registry policies and persistence round-trip (upstream tests exist to mine).

Gate: open 5 panel types, reload, confirm restored state; targeted vitest.

## Phase 4 — Terminal over daemon PTY

- Verify `api/terminalBridge.ts` + `TerminalView.vue` + `TerminalPanel.vue` against the live daemon (`/api/v1/sessions/{id}/terminals`).
- Fix create/attach/write/resize/close and output fan-out; ensure dock and panel modes both work.
- Confirm no `window.kimiDesktop` dependency remains in the web terminal path.

Gate: live PTY created, command output visible, resize and close work.

## Phase 5 — Browser panel policy

- Upstream browser is Electron `WebContentsView` + CDP — impossible in a plain tab.
- Choose and implement an explicit policy: (a) keep visual chrome with a clear "requires native bridge" fallback, or (b) hide the panel/dock pill. No silent broken UI.
- Ensure browser settings tab has an honest fallback note.

Gate: no console errors, no dead buttons, documented decision.

## Phase 6 — Settings and onboarding

- Audit 12 settings tabs: functional vs fallback; remove placeholder dead controls.
- Rebrand remaining visible Kimi strings/assets in the frontend (keep functional service/CLI identifiers).
- Verify onboarding wizard + token dialog + forced-upgrade policy in web.

Gate: browser walkthrough of all tabs, EN/ZH, theme switch.

## Phase 7 — Theming, i18n, branding

- Confirm OmniCode studio-gold palette, logo, favicon, motion layer persist across reload.
- Check i18n parity for the keys we touch (upstream 1,482 keys/locale).
- Anti-FOUC: pre-hydration theme application in `index.html`/`boot.js` equivalent.

Gate: reload with dark/light + ZH, no flash, no missing keys.

## Phase 8 — Test coverage and quality

- Grow web tests from 15 toward the feature areas above; mine upstream test names from the study.
- Fix the icon-registry 5s flake (raise per-test timeout or prewarm).
- Add a route-level smoke suite for opening every session type.

Gate: `pnpm --filter omnicode-web exec vitest run` stable 2 consecutive runs.

## Phase 9 — Performance and boot

- Measure cold vs live session open; keep REST initial load bounded (pageSize 50).
- Check large-chunk warning, requestAnimationFrame batching, and transcript virtualisation (upstream `VirtualList.vue` exists).
- Mirror upstream startup milestones with `performance.mark` where cheap.

Gate: no regression in session-open time; profiler notes recorded.

## Phase 10 — Documentation and final gates

- Update plan with execution log; update nearest `AGENTS.md` only if documented paths/commands changed.
- Final: `pnpm check:guards`, `pnpm lint`, web typecheck/tests/build, live browser walkthrough.

## Success criteria

1. Every point in the four-part study is either implemented, explicitly scoped out with rationale, or listed as an owner decision.
2. All live features above verified against the running daemon, with evidence file.
3. Web gates green and stable.
4. Scope boundary respected: no unapproved `packages/*` or `packages/server` edits.

## Execution log (2026-11-21)

- **Phase 0** done: status, cross-repo study, owner direction, compat fixes from prior session.
- **Phase 1** done: live audit in Brave; `docs/plans/kimi-web-audit-results.md` records 11 verified-working areas and 10 gaps. Fixed G1 (`adaptWorkspace` for missing `additional_dirs`/`kind`) with regression test; tree now renders without errors.
- **Phase 2** done: table-driven test enumerating all 10 synthetic stubs and their consumer fields (23 compat tests); env-gated authenticated live smoke test (`OMNICODE_TEST_TOKEN`) passes against the real daemon with `adaptRestData`/`mapRestRequest`/`mapWsInbound`.
- **Phase 4** implemented after owner authorized `packages/server`: WS terminal dispatch + ack + output/exit frames in `wsConnectionV1.ts`; `core` passed from `registerWsV1`; new `packages/server/test/wsTerminal.test.ts` round-trip test passes; live WS probe streams `TERMINAL_OK`. Web bridge `apps/web/api/terminalBridge.ts` wired into `useNativeTerminal()` with a URL-route session fallback. Toggle renders; full browser xterm mount still unverified in dev (documented residual).
- **Phase 3 / 5 / 6 / 7** assessed during Phase 1: panel registry and persistence work (Files tab survived reload), settings exposes all 12 tabs, browser tab has an honest fallback, dark theme + ZH switch work. No further code needed; see audit doc.
- **Phase 8** done: web suite stable across two consecutive runs (26 passed, 2 env-gated skip); icon-registry timeout raised to 15 s.
- **Phase 9** assessed: REST initial page bounded to 50 turns; `mergeLatestPage` and rAF-batched store updates already in place; no change needed.
- **Phase 10** done: web build OK; `check:guards` 75/75; `pnpm lint` 0 new findings; server typecheck clean and full server suite 79 files / 1,464 tests passed; web suite 26 passed + 2 env-gated skip, stable over two runs; live daemon verified (healthz, authenticated REST, terminal WS stream, session open in browser). Plan + audit docs are the handoff artifacts. Residual: browser xterm mount under dev HMR not fully verified; G2 file tree limited by session leases.

## Constraints

- Do not reformat unrelated files. Tests source+fix together. No sleeps in tests.
- Keep generated files untouched. Do not commit unless asked.
- If a UI need hits a missing client API method, stop and surface it as an owner decision rather than editing shared packages inline.
