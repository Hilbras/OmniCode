# 0026d — Web foundation: design system, shell, panels, i18n, shortcuts

Status: **implemented 2027-01-02** (WEB-04..WEB-08).

## Requirements

### 0026d-1 — Client core (WEB-04)

- R1. `api/daemon.ts` parses the `{ok,data,error,request_id}` envelope, maps
  errors to `DaemonError{code,message,status,details}`, supports timeouts and
  abort signals, and invokes `onUnauthorized` listeners on 401.
- R2. Auth modes: same-origin cookie mode (no Authorization header, after
  token exchange) and dev/scripted `#token=&api=` bearer mode; identity headers
  carry client id/name/version/ui-mode `web`.
- R3. `api/transport.ts` owns one WebSocket: ticket handshake, multi-session
  `subscribe`/`unsubscribe`, per-session cursors, heartbeat ping, jittered
  1 s→15 s backoff, replay after reconnect, and `subscriber_overflow` resync.
- R4. Typed HTTP methods are installed on `DaemonClient` from
  `api/routes.ts`, `api/routesPanels.ts`, `api/routesAdmin.ts`; no web store
  needs hand-written request paths beyond typed wrappers.
- R5. `lib/guiState.ts` persists non-secret UI state under `/gui/state`
  (`web.*` keys) with a localStorage cache fallback when offline/unset.
- R6. Tests: `tests/client_core.test.ts` covers envelopes, headers, cookie
  mode, errors, 401 hook, frame guards and gui-state sync.

### 0026d-2 — Design system (WEB-05)

- R7. Default `studio` theme (warm neutral light/dark with gold accent) and
  `data-style="oc2"` alternate; `data-theme="dark|light"` selects mode; the
  pre-mount init in `main.ts` applies stored theme/style before render.
- R8. Self-hosted fonts: Schibsted Grotesk Variable and JetBrains Mono
  Variable via `@fontsource-variable` packages (no CDN); Noto Sans SC falls
  back through the system sans stack.
- R9. Semantic tokens cover background/surface/text/muted/line/accent/status/
  diff/markdown/radius/shadow; components consume tokens only.
- R10. Base primitives: inline SVG icon set (`features/ui/icons.ts` +
  `AppIcon.vue`), accessible `BaseModal.vue` (focus trap, Escape, focus
  restore, `aria-modal`), `ToastHost.vue`, `DiffView.vue`.
- R11. Reduced-motion media queries disable animations/caret/transitions;
  focus-visible rings use the accent token.
- R12. Token tests: `tests/ui.test.ts` asserts theme/style persistence and
  html attributes.

### 0026d-3 — Shell and routing (WEB-06)

- R13. Three-region shell: sidebar (resizable 220–480, default 270,
  collapsible), main view (chat/composer or active panel), right dock and
  bottom terminal dock; widths/heights persist through localStorage + GUI state.
- R14. Sidebar width drag handle and dock/terminal resize handles; tablet
  breakpoints stack the dock; mobile sheets are represented by responsive
  layouts without native-only chrome.
- R15. Session URL routing: `?session=<id>` is kept in sync with the open
  session and restored after reload; boot strips the token fragment.
- R16. Global shortcuts (`lib/keymap.ts`): new session, search, sidebar/dock/
  terminal toggles, settings, files, diff, tab cycling, cancel turn; editable
  in Settings → Shortcuts with validation/conflict warnings.
- R17. Toasts/error banners/loading states; `onboarding`/`auth` hosts and
  `InteractionHost` mount at the shell level.
- R18. Existing no-token bootstrap banner and collapsed-sidebar reopen control
  stay labelled and accessible.
- R19. Tests: `tests/shell.test.ts`, `tests/ui.test.ts`, `tests/keymap.test.ts`
  plus the Playwright chat/reconnect/preferences suites.

### 0026d-4 — Panel framework (WEB-07)

- R20. `lib/panels.ts` registry declares each panel's title, icon, whether it
  needs a session and its `/meta` capability.
- R21. `stores/panels.ts` implements per-session tabs (open/activate/close/
  close-others/close-right/reorder), active tab, open flag, width, terminal
  dock state, debounced persistence and cached restore.
- R22. `PanelDock.vue` renders the tab bar (drag reorder, close/menu, launcher
  with capability-gated items), resize handle and lazy `PanelHost.vue`.
- R23. `TerminalDock.vue` hosts the lazy terminal panel with its own resize
  handle and close control.
- R24. Tests: `tests/client_core.test.ts` panel operations; Playwright
  `e2e/parity.spec.ts` opens/closes the files dock via shortcut.

### 0026d-5 — i18n (WEB-08)

- R25. en/zh dictionaries cover the web UI; extra keys are split across
  `en/zhExtra1|2` to stay under the file-size guard.
- R26. `tests/i18n.test.ts` enforces identical key sets and placeholders and
  locale persistence/`<html lang>`.
- R27. New copy covers panels, tools, composer, history, goals, settings,
  providers/account, shortcuts, onboarding, auth, btw, browser notice and
  debug labels.
