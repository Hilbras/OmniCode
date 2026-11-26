# 04 — Renderer UI (`apps/desktop/src/renderer`)

**Author:** subagent (renderer pass) · Vue 3 + Vite, shared desktop+web build · ~201 files (~37k LOC): ~60 `.vue`, ~90 `.ts`, 8 `.html`, 3 `.css`, `assets/app-icons/*.png`, `public/`.

---

## 1. Entry & app shell

**`index.html`** — `viewport-fit=cover, interactive-widget=resizes-content`; 2 `theme-color` metas (light `#ffffff`, dark `#121212`); `public/boot.js` runs **synchronously in head** (pre-paint theme/font), then `<div id="app">` + `main.ts`.

**`public/boot.js`** — reads `localStorage['kimi-web.color-scheme']` → `data-color-scheme`; `kimi-web.font-scale` → `data-font-scale` (migrates legacy); `kimi-web.fonts` JSON → `--user-font-ui/--base-font/--user-font-transcript/--user-transcript-size/--user-font-mono/--user-code-size/--user-font-terminal/--user-terminal-size`. Font mode `system|kimi|custom` + follow-links (transcript follows ui, terminal follows code); filters generic families. Prevents FOUC.

**`main.ts`** (103) — `desktopVariant = __KIMI_CODE_DESKTOP__`; configure trace (`[kimi-code]`/`kimi-code-log` desktop vs `[kimi-web]`/`kimi-web-log` web); `installClientErrorCapture()`; `useFontPrefs()`; desktop-only `setProductTracker` + `setComposerKeymapResolver`; `setKimiClientDeps({api, t, trace fns, lifecycle hooks})`; `createApp(App).use(i18n)`; `app.config.errorHandler`; `app.use(clientPinia)`; provide `KimiI18nKey`/`IconResolverKey`/`FontPreviewBrandKey`; `app.use(createKimiToast(AppToasts))`; platform classes; mount; report `ui-mounted`; desktop theme MutationObserver → `kimiDesktop.setTheme`.

**`App.vue`** (3051) — the composition root. Module init: `clearEmbeddedServerCredential`, `initServerAuth()`, push credential to `kimiDesktop.updateServerCredential`. `useKimiWebClient()` destructured to ~50 fields + methods. Composes 12 pinia stores + ~25 composable stores. **Provides:** `ComposerNativeMenuHostKey`, `ComposerBrowserReferenceHostKey`, `BrowserReceiptReaderKey`, `BrowserFaviconSourceKey`, `BrowserLiveViewKey`, `ResolveImageKey`, `RevealInFolderKey`, `OpenWithDefaultAppKey`, `InsertPathMentionKey`, `ResolveSwarmMembersKey`, `ModelDisplayKey`, `FetchTurnFileContentKey`, `SubagentEffortKey`, `OpenInServiceKey`, `panelApiKey`, `OpenMarkdownImageKey`, `OpenShortcutSettingsKey`, `SelectionContextMenuKey`, `SessionRatingKey`, `OpenFileLinkKey`, `OpenLocalHtmlFileKey`, `OpenHtmlFileInPanelKey`, `OpenSidebarBrowserUrlKey`.
Slash commands: `/compact /swarm /tower /goal /btw /new /clear /fork /reload /export /undo /status /login` else skill. Send pipeline: `passAuthGate` (verdict `ok|login|upgrade|pick-model|configure-models|server-auth-required`) → gate actions → `handleSubmitDispatch`/`handleSteerDispatch` with a generation guard + draft restore. `runShortcutAction` big switch.
**Template regions:** `CustomTitleBar` · `Sidebar`+`ResizeHandle` · `MobileTopBar` · `ConversationPane` · `SessionAdminView` · `PanelTabs` · toggle buttons · `SelectionActionBubble` · terminal panel + `TerminalDropZone` · `ModelPicker`/`ModelSwitchConfirmDialog` · `SettingsDialog` · `StatusPanel`/workspace dialogs · `GlobalLoading` · confirm/pasted-text/mobile sheets · `OnboardingWizard` · screenshot/login/media/context-menu/forced-upgrade overlays.
**Grid:** `.app { grid-template-columns: auto 0 minmax(0,1fr) auto; grid-template-rows: minmax(0,1fr) auto }`. `--app-height`/`--app-top` from `visualViewport`.

---

## 2. Layout regions (components)

- **`Sidebar.vue`** (881) — session/workspace list, brand logo (blink animation), dev backend switcher, status tabs (open/done/workspaces), folder-drop overlay, footer UserMenu + settings. Emits select/create/createInWorkspace/addWorkspace/editWorkspace/addWorkspacePaths/generateTitle/deleteWorkspace/openSettings/login/collapse.
- **`chat/ConversationPane.vue`** (1527) — transcript + empty hero + docked composer + session-info sidebar + dock panels + transcript search. Provides `ResolveAgentTaskIdKey/ModelKey/TaskStateKey/DetachableTaskKey/FetchTurnFileChangesKey`. Dock state machine `bash|subagent|todos|goal|plan|null`. Keyboard: `Cmd/Ctrl+F` find, select-all history, double-Esc interrupt.
- **`chat/ChatDock.vue`** (960) — work pills row (goal/plan/bash/subagent/todos), dock work panel, Question/Approval cards (Teleport into the panel's `.pfc-host` when expanded), docked composer; pill collapse planning via `planDockPillCollapse`.
- **`chat/ChatHeader.vue`** (542) — inline rename, copy menu (all/summary/id), pin toggle, session-info toggle, OpenInMenu.
- **`chat/ApprovalCard.vue`** (972) — per `block.kind` (`diff|shell|file|fileop|url|search|invocation|todo|plan_review|browser`); number-key shortcuts (1 approve, 2 approve-session, 3 reject; plan: 1/2/3/options); `track('approval_decision')`.
- **`chat/TranscriptSearch.vue`** (461) — find-in-transcript with `::highlight` registries, debounced re-scan + Mutation/ResizeObserver.
- Other `chat/*`: `SessionInfoPanel/Context/Tabs/Folder`, `ViewToggles`, `WorkspaceHome`, `WorkspaceRecentSessions`.
- **`panel/PanelTabs.vue`** (665) — right detail panel: `ResizeHandle` + `PanelTabBar` + `PanelBrowserTab` + `PanelTermTab` + dynamic `panelComponents[type]` (KeepAlive max 6) + `PanelLauncher`; `.pfc-host` slot. **`PanelTabBar.vue`** (802) — tab strip with drag, context menu, browser tab menu, drop targets, permission dots.
- **`panel/panelComponents.ts`** — maps `PanelTabType`→component; `panelAdapters.ts`; `tabCloseFocus.ts`.
- **`settings/SettingsDialog.vue`** (1843) — tabs `general/account/agent/providers/hosts/remoteControl/browser/plugins/shortcuts/advanced/lab/archived`; `visibleSettingsTabs(desktopBridge,…)` hides browser/shortcuts/remoteControl on web. Children: LanguageSwitcher, ShortcutsPanel, BrowserSettingsTab, DockIconPicker, PlanUsageCard, RuntimeEnvironmentDialog, RemoteControlPanel, Providers/Plugins/HostsPanel, Font* pages, ModelPicker, PlanUpgradeCard. Hidden "click 10×" runtime-env trigger.
- **`dialogs/`**: `LoginDialog` (310, OAuth device-code + region cards), `ScreenshotGuidanceDialog`.
- **`onboarding/`**: `OnboardingWizard` (437; steps preferences→login), `OnboardingLoginStep`, `BrandLogo`.
- **`mobile/`**: `MobileSettingsSheet` (758), `MobileSwitcherSheet` (612).
- **`window/CustomTitleBar.vue`** (277) — Windows/Linux titlebar + native popup menubar via `kimiDesktop.popupWindowsMenu`.
- Top-level: `UserMenu` (635), `DebugMenu` (266), `UpdateIndicator` (362), `ServerAuthDialog`, `ForcedUpgradeDialog`.
- Standalone windows: `terminal/*`, `browser/*` (10), `browser-overlay/*` (8), `remote-control/*` (3), `screenshot/*` (editor 1133), `pin/*`, `capture-host/*`, `inspector/*`.

---

## 3. Composables

`useNativeTerminal` (675, desktop PTY store; draft buckets; `MAX_TERMINAL_SESSIONS=10`; xterm instance adoption), `terminalInstances`, `useRemoteControl` (309), `useShortcuts` (229; override persistence, `matchShortcutAction`, OS globals), `useTranscriptScroll`, `useJumpList`, `useSessionInfoLayout` (sidebar≥960px else floating), `useTrayAttention` (190), `useVibrancy`, `useQuitConfirm`, `useFullscreen`, `useMenuDragRegions`, `useTerminalActivity` (Windows 10s else 1.5s), `useTerminalScreenReader`, `useTerminalSelectionQuote`, `usePreventSystemSleep`, `useTranscriptStabilityProbe`. Desktop-only ones are bridge-gated no-ops on web.

---

## 4. `lib/` (49 files)

`keymap.ts` (462; `SHORTCUT_ACTIONS` table, binding parse/match, `RESERVED_NATIVE/BROWSER_BINDINGS`, `effectiveBinding`/`findConflict`); **embedded-browser subsystem** (~13): `nativeBrowser.ts` (the big `NativeBrowserBridge`), `browserTabVisibility/LiveView/ControlPresentation/ExecutionReadiness/Permissions/PageDialogs/Overlay*/MenuNavigation/DeviceMenu/TabMenu/TextHighlight/AddressSuggestions/Downloads/Favicons/TabClone/Receipts/AnnotationHost/…`; `forcedUpgrade.ts`; `nativeOpenIn.ts` (Open-In catalog + bundled icons); `nativeWorkspacePicker.ts`; `localHtmlFiles.ts`; `startupMilestones.ts`; `trace`/`track.ts`; `panelLauncher.ts`; `panelTabContextMenu.ts`; `settingsTabs.ts`; `terminalCloseGuard.ts`; `terminalTabDropTarget.ts`; `dockIconChoice.ts`; `menuAccess.ts`; `composerKeymap.ts`; `shortcutSettings.ts`; `approvalTelemetry.ts`; `session-intent.ts`; `embeddedServerAuth.ts`; `loginSource.ts`; `desktopFailureToasts.ts`; `runtimeEnvironment.ts`.

---

## 5. Styling

**Hand-rolled CSS tokens — not Tailwind** (`style.css` opens "Minimal reset (replaces Tailwind preflight)").
`renderer/style.css` (635): reset, `.kw-icon`, ligature-off, fixed-viewport shell, macOS vibrancy chain, `html.browser-see-through` mask, 6px scrollbars, body typography, `@keyframes kimi-card-in`/`kimi-check-in`, reduced-motion override, Kimi logo eye animations, safe-area vars (`--safe-*`, `--dock-card-top-clearance:72px`, `--question-card-body-min-h:120px`, `--header-collapsed-clearance`), `--titlebar-height`.
**Token system lives in `@moonshot-ai/app-ui/src/style.css` (1799)** + `markdown-tokens.css`. See report 05 §2 for the full inventory. Component styles are scoped and reference tokens; shared: `settings/settings-common.css`, `screenshot/screenshot.css`, `pin/pin.css`. Theming: `data-color-scheme` + `data-font-scale` + platform classes + reduced-motion.

---

## 6. i18n

`i18n/index.ts` shim: `availableLocales=[{en,'English'},{zh,'简体中文'}]`; `createKimiI18n`; `setLocale` → `STORAGE_KEYS.locale`. Real impl in `app-i18n` (see report 05 §2). ~45 namespaces; nested keys `t('browser.dialogRecords.kinds.alert')`; `{param}` interpolation.

---

## 7. Other dirs

`api/` (`bootstrap.ts` builds `KimiWebApi`; `config.ts` server-origin resolution; `devBackend.ts`; `index/types`); `assets/app-icons/` (21 PNGs); `capture-host/` (getDisplayMedia capture host exposing `window.__shotCapture`); `debug/rendererErrors.ts`; `inspector/` (ContextPanel/ContextItemDialog/JsonTree/ContextPartView); `pin/` (pinned-screenshot window: `PinnedScreenshot.vue`, `window.pinBridge`); `public/`; `screenshot/` (standalone editor overlay; tools select/rect/ellipse/line/arrow/pen/text/number/mosaic; `window.shotBridge`; editor/export/geometry/loupe); `web-stubs/`; `browser-control.*`/`browser-overlay.*` (overlay windows).

---

## 8. Desktop vs web differences

**Compile-time:** `__KIMI_CODE_DESKTOP__` read in `main.ts:41` + `api/config.ts:10` → gates trace prefixes, product tracker/keymap, client name/uimode (`kimi-code-desktop`/`desktop` vs `kimi-code-web`/`web`).
**Runtime detection** (`app-core/lib/desktopFlag.ts`): `isDesktop`/`isMacosDesktop`/`isWindowsDesktop`/`hasCustomTitleBar`/`hasDesktopBridge()`; can be forced via `?kimi_desktop`/`?platform`.
**Web aliases:** terminal panel tabs + browser panel tab + terminal font preview → `EmptyComponent.vue`; `lib/remoteControlQr` → no-op stub.
**Runtime web omissions:** panel launcher + panel tabs filter out `browser`/`term`; settings hides browser/shortcuts/remoteControl; `canOpenTermTab`/`canOpenBrowserTab` false; terminal store unavailable; browser/annotation/control/live providers only registered with the bridge; OS-global shortcuts + native menus only when bridge methods exist; screenshot/tray/jump-list/quit-confirm/fullscreen/vibrancy/prevent-sleep/native-Open-In/native-picker/dock-icon/selection-menu/session-rating are bridge-gated no-ops on web; `<title>` differs; `usePageTitle` uses `documentBaseTitle` on web.
**Shared:** `index.html`/`App.vue`/layout/CSS/i18n/inspector/screenshot/pin/capture-host/browser-control/browser-overlay entries and all app-client/app-core stores are identical across builds; web relies on the daemon REST/WS via the Vite proxy.
