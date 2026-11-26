# 06 — Settings Surface & Shortcuts (source-level study)

Source root: `/mnt/sda3/work/projects.old/cli/kimi-code/`
All refs are `path:line` relative to that root unless noted. Only `.vue/.ts/.css` read.

---

## 1. SettingsDialog — the shell

File: `apps/desktop/src/renderer/components/settings/SettingsDialog.vue` (1843 lines).

### 1.1 Dialog host + sizing
- Root is `<Dialog :open="true" :close-on-esc="false" forward-esc :aria-label="t('settings.title')" size="xl" height="fixed" :panel-class="'settings-dialog'" :padded="false" level="grouped" @close="emit('close')">` — `SettingsDialog.vue:781`.
- `:panel-style` is bound to `fontPage.fitHeight.value` → `{ height: '${n}px' }` when the font sub-page asks to fit, else `undefined` — `:781`.
- `size="xl"` + `height="fixed"`. Global panel CSS outside scoped block: `.ui-dialog.settings-dialog { width: min(980px, 96vw); max-width: min(880px, 96vw) }` — `:1833-1836`; `transition: height var(--duration-slow) var(--ease-in-out)` — `:1838`; disables transition under `prefers-reduced-motion` — `:1840-1842`.
- `:deep(.ui-dialog--fixed-height) { height: min(780px, calc(var(--app-height,100vh) - var(--space-8) * 2)) }` — `:1829`.
- Close-button lives in the region header: `<IconButton size="sm" :label="t('settings.close')" :tooltip="t('settings.close')" @click="emit('close')"><Icon name="close"/></IconButton>` — `:806-808`.

### 1.2 Nav tab list & `visibleSettingsTabs`
- `settingsTabs.ts`: `apps/desktop/src/renderer/lib/settingsTabs.ts`.
  - `SettingsTab` union: `'general' | 'browser' | 'agent' | 'account' | 'providers' | 'hosts' | 'remoteControl' | 'plugins' | 'advanced' | 'lab' | 'archived' | 'shortcuts'` — `settingsTabs.ts:3-15`.
  - `SETTINGS_TABS` order (id, labelKey, icon) — `settingsTabs.ts:23-36`:
    1. general / `settings.tabs.general` / `sliders`
    2. account / `settings.tabs.account` / `user`
    3. agent / `settings.tabs.agent` / `robot`
    4. providers / `settings.tabs.providers` / `bolt`
    5. hosts / `settings.tabs.hosts` / `server`
    6. remoteControl / `settings.tabs.remoteControl` / `device-mobile`
    7. browser / `settings.tabs.browser` / `browser`
    8. plugins / `settings.tabs.plugins` / `plugin`
    9. shortcuts / `settings.tabs.shortcuts` / `keyboard`
    10. advanced / `settings.tabs.advanced` / `info`
    11. lab / `settings.tabs.lab` / `flask`
    12. archived / `settings.tabs.archived` / `archive`
  - `visibleSettingsTabs(desktopBridge, pluginsUnsupported)` `settingsTabs.ts:38-48`: filters out `plugins` when `pluginsUnsupported`; when NOT desktopBridge also removes `browser`, `shortcuts`, `remoteControl`. (i.e. web build shows general/account/agent/providers/hosts/advanced/lab/archived only.)
- In the dialog: `desktopBridge = hasDesktopBridge()` `:322`; `visibleTabs = computed(() => visibleSettingsTabs(desktopBridge, pluginsState.unsupported))` `:323`.
- Watch: if `pluginsState.unsupported` becomes true while on `plugins`, force `general` `:324-329`.
- Render: `<nav class="settings-tabs" role="tablist">` with header `h2.settings-dialog-title` then `.settings-tab-list`; each tab is `<button role="tab" :aria-selected="activeTab===tb.id" :class="{ on: ... }" @click="setTab(tb.id)"><Icon :name="tb.icon" size="md"/><span>{{ t(tb.labelKey) }}</span></button>` — `:783-801`.
- Tab styling: `.settings-tabs` width 184px, `grid-area: tabs`, `border-right` — `:1600-1609`; `.tab` transition `background/color var(--duration-fast) var(--ease-out)` — `:1629`; hover `.tab:hover { background: var(--color-hover) }`; active `.tab.on` — `:1631-1632`; focus ring `:1633`.
- `setTab(tab)`: clears highlight timer + `highlightedSetting` when switching, sets `activeTab` — `:671-677`.
- `activeTab` default: `props.initialTab ?? (props.highlightKey === 'running-send-mode' ? 'agent' : 'general')` — `:253-255`.

### 1.3 Props / emits
- Props `:196-215`: `colorScheme`, `fontScale`, `managedProviderStatus?`, `managedUserInfo?`, `onFetchUsage`, `notify`, `notifyPermission?`, `notifySound`, `config?`, `models?`, `configSaving?`, `initialTab?`, `highlightKey?` (`SettingsHighlightKey`), `initialBrowserSection?`, `initialShortcutAction?`, `serverVersion?`.
- Emits `:217-228`: `setColorScheme`, `setFontScale`, `setNotify`, `setNotifySound`, `login`, `logout`, `updateConfig` (patch), `openBrowserUrl`, `createProject`, `close`.

### 1.4 Focus, Escape, highlight/anchor
- `useDialogFocus(dialogRef)` — `:344-345`; hook at `packages/app-components/src/composables/useDialogFocus.ts:3-30` (captures `document.activeElement` on mount, focuses dialog next tick, restores focus on unmount).
- `handleKeydown(e)`: Escape (not defaultPrevented, no confirm dialog, no rc conflict dialog, no runtime-env dialog) → `stopPropagation()` + `emit('close')` — `:349-354`; listeners added/removed on mount/unmount `:355-363`.
- `highlightKey`/`initialTab` deep-link: `triggerSettingHighlight(key)` `:275-296` — clears timer; if key `running-send-mode` forces `activeTab='agent'`; sets `highlightedSetting`; nextTick `scrollIntoView({block:'center', behavior: prefersReducedMotion()?'auto':'smooth'})` for `runningSendRowRef`; auto-clears after **2200 ms**. `prefersReducedMotion()` checks `matchMedia('(prefers-reduced-motion: reduce)')` `:267-273`. Watch on `props.highlightKey` `:298-303`; on mount if `highlightKey` present triggers it `:357`.
- Body scrollbar fade: `onBodyScroll` sets `bodyScrolling=true` and clears after **900 ms** `:305-315`; class toggled on `.body` `:810`.

### 1.5 `useSettingsSubpage` / `SettingsSubpage`
- Hook: `packages/app-components/src/settings/useSettingsSubpage.ts`.
  - Interface: `{ page, fitHeight, open(id, origin?), back(), reset() }` — `:11-17`.
  - `provide(SettingsSubpageHostKey, { fit, release, header })` — `:9`, `:69-75`. `header()` returns `.settings-region .settings-region-header`.
  - `fit()` measures settled `scrollHeight` (SETTLE_FRAMES=3, MAX_SETTLE_FRAMES=30, rAF-based) after `document.fonts.ready`, and sets `fitHeight` capped by dialog `max-height` — `:19-62`.
  - `open()` remembers origin element + scrollTop, scrolls body to 0 `:79-87`; `back()` restores scrollTop and refocuses origin (or `[data-settings-subpage-origin]` fallback) `:89-106`; `reset()` clears `:108-112`.
- In dialog: `const fontPage = useSettingsSubpage<FontTarget>(() => bodyRef.value)` — `:680`; `fontPageTarget = fontPage.page` `:681`; `watch(activeTab, () => fontPage.reset())` `:682`.
- `SettingsSubpage.vue`: Teleports a back button into the region header (`settings-subpage-back--header`) or body; Escape → `emit('back')`; on mount `if (props.fit) host?.fit()` and focuses back button `packages/app-components/src/settings/SettingsSubpage.vue:14-27`. Styles include transition on back button `:78`.

### 1.6 Plugins probe / remote control used by shell
- `const { state: pluginsState, probeSupport: probePluginSupport } = usePlugins()` `:317`; `onMounted(() => probePluginSupport())` `:319-321`.
- `const remoteControl = useRemoteControl()` `:318` (passed to RemoteControlPanel).
- Archived lazy-load: `loadAllArchived()` uses `client.loadArchivedSessions()` `:695-706`; watch `activeTab` (immediate) loads when tab==='archived' `:708-716`.

### 1.7 Runtime-env 10×-click trigger
- `apps/desktop/src/renderer/lib/runtimeEnvironment.ts:17-37` `createRuntimeEnvironmentVersionTrigger(trigger, now=Date.now)`: counts clicks; resets to 1 if gap > **2000 ms**; at **>= 10 clicks** and not already opening, resets counter and awaits `trigger()`. Returns an async click handler.
- In dialog: `onAppVersionClick = createRuntimeEnvironmentVersionTrigger(openRuntimeEnvironment)` `:438`; wired to `button.rvalue.app-version-trigger` `:1276`; `openRuntimeEnvironment()` `:412-436` (bridge `getRuntimeEnvironmentOverrides`; opens `RuntimeEnvironmentDialog` or `confirm()` on failure). `runtimeEnvironmentOpen` gates Escape `:350`.

---

## 2. SettingsDialog — every tab & control

Tab body lives inside `<div ref="bodyRef" class="body">` `:810`. Panels use `v-show` for general/account/agent/lab/archived; `v-if` for hosts/remoteControl/browser/providers/plugins/shortcuts (fresh mount / recorder lifecycle).

### 2.1 `general` (`v-show`) `:811-1024`
- **Fonts sub-page**: `<FontSettingsPage v-if="fontPageTarget" :key="fontPageTarget" :target="fontPageTarget" @back="fontPage.back()"/>` `:812`. Normal sections wrapped in `<div v-show="!fontPageTarget" class="panel-sections">` `:813`.
- Section **Appearance** (`t('settings.appearance')`) `:815`:
  - Color scheme `<SegmentedControl>` label `theme.colorSchemeLabel` + hint `settings.colorSchemeHint`; options `light`(`theme.light`,icon light-mode), `dark`(`theme.dark`,icon dark-mode), `system`(`theme.system`) → `onColorScheme` emits `setColorScheme` `:98-100`, `:817-830`.
  - Language: `sidebar.language` + hint `settings.languageHint` → `<LanguageSwitcher/>` `:832-838`.
  - `<BrowserTabTitleSetting v-if="!desktopBridge" source-panel="settings"/>` `:839`.
  - Vibrancy (macOS only) `settings.vibrancy`/`settings.vibrancyHint` → `<Switch @update:model-value="onVibrancyChange">`; handler calls `setVibrancy` + track `settings_changed{vibrancy}` `:106-109`, `:840-850`.
  - Native title bar (Linux only) `settings.nativeTitleBar`/`settings.nativeTitleBarHint` → `<Switch @update:model-value="onNativeTitleBarChange">`; asks `confirm()` restart dialog then `bridge.setLinuxNativeTitleBar(on)` `:176-189`, `:851-861`.
  - App icon (macOS + `canSetDockIconChoice`) `settings.appIcon`/`settings.appIconHint` → `<DockIconPicker>` `:862-868`; handler `onDockIconChange` tracks `settings_changed{dock-icon}` `:395-398`.
- Section **Fonts** (`t('settings.fonts')`) `:872-897`:
  - UI font size `<SegmentedControl>` label `settings.uiFontSize` + hint; options small/medium/large/xlarge (`settings.uiFontSizeSmall|Medium|Large|Xlarge`) → `onFontScale` emits `setFontScale` `:102-104`, `:875-891`.
  - `<FontSettingsRow target="ui|transcript|code|terminal" @open="fontPage.open"/>` — terminal only when `desktopBridge` `:892-895`.
- Section **Sleep** (`v-if="desktopBridge"`, `t('settings.sleep')`) `:899-943`:
  - `settings.preventSystemSleep` (`Select`) options `allow-sleep`/`prevent-app-suspension`/`prevent-display-sleep` with `settings.sleepMode*`/`sleepMode*Desc` → `onPreventSystemSleepChange(mode)` `:114-127` (tracks `settings_changed{prevent-system-sleep}`, sets failed flag on error).
  - `settings.preventLidSleep` Switch (visible when `preventSleepState.system !== 'allow-sleep'`) → `onPreventLidSleepChange(on)` `:139-152`.
  - Repair row when `lidNeedsRepair`: Button `settings.preventLidSleepRepair` → `onPreventLidSleepRepair()` `:154-165`.
  - `preventLidSleepHint` chooses hint text `:133-137`.
- Section **Notifications** (`t('settings.notifications')`) `:945-973`:
  - `settings.notifyEnabled` Switch, disabled when `notifyPermission === 'denied'`; hint + denied text; → `onNotifyChange` emits `setNotify` + track `settings_changed{notifications}` `:191-194`.
  - `settings.notifySound` Switch → `emit('setNotifySound', $event)` `:961-971`.
- Section **Open with** (`v-if="openInAppOptions"`, `t('settings.openWith')`) `:975-993`: `settings.defaultOpenInApp` Select → `onDefaultOpenInChange` (save + track `settings_changed{open-in-default}`) `:368-371`; options loaded on mount via `listNativeOpenInApps()` `:381-390`.
- Section **Privacy** (`v-if="config"`, `t('settings.privacy')`) `:995-1025`:
  - `settings.telemetry` Switch → `toggleTelemetry()` (track `telemetry_consent_changed`) `:656-660`.
  - `settings.sessionRatingPrompts` Switch (desktop only) → `setSessionRatingPrompts` (writes `disableFeedbackSurvey`) `:662-664`.

### 2.2 `account` (`v-show`) `:1049-1076`
- `h3 settings.account`; avatar (img w/ `@error="avatarLoadFailed=true"` else `<Icon name="user"/>`), name `accountName` + `<Badge account-level>` (`managedUserInfo.userLevelName`), subtitle `accountSubtitle` (`settings.signedIn` / `settings.signedOutHint`) `:249-251`, `:1053-1067`.
- Actions: if signed-in && !rcMode → `<Button variant="danger">sidebar.signOut` (emit `logout`); else if !signedIn → `<Button variant="primary">sidebar.signIn` (emit `login`) `:1065-1066`.
- `<PlanUpgradeCard v-if="showPlanUpgrade"/>` (`signedIn && managedMembership==='free'`) `:686`, `:1070`; else `<PlanUsageCard v-else-if="signedIn" :on-fetch-usage :active="activeTab==='account'"/>` `:1071-1075`.
- User-agreement / privacy row? (external links live in advanced, see 2.13.)

### 2.3 `agent` (`v-show`) `:1078-1265`
- Section `settings.agentDefaults` `:1079-1154`:
  - `settings.defaultModel` Select (`defaultModelSelectOptions`, grouped by provider; disabled `settings.noDefaultModel` entry) → `setDefaultModel` `:578-581`, `:1086-1100`.
  - `settings.defaultPermission` `<SegmentedControl>` options manual/auto/yolo labels from `status.permissionManual|Auto|Yolo` → `setDefaultPermissionMode` `:583-586`, `:1102-1112`.
  - `settings.defaultThinking` SegmentedControl from `defaultThinkingOptions` (segments→`effortLabel`) or mono text (`status.modeNotSupported`) → `setDefaultThinkingSegment` `:649-654`, `:1114-1135`.
  - `settings.defaultPlanMode` Switch → `toggleConfigBoolean('defaultPlanMode')` `:621-624`, `:1137-1147`.
  - `settings.configUnavailable` fallback `:1150-1152`.
- Section `settings.secondaryModelSection` `:1156-1179`: `settings.secondaryModel` hint local-only vs normal; `<SecondaryModelPicker :model-value :effort :groups :model-info-by-id @select="setSecondaryModel"/>`; `setSecondaryModel` handles null (clear pool confirm) + build patch `:597-619`.
- Section `settings.composerSection` `:1181-1216`:
  - `settings.runningSendMode` `<SegmentedControl>` steer/queue (`settings.runningSendSteer|Queue`) in `.row` with `ref="runningSendRowRef"` and `:class="{'row-highlighted': highlightedSetting==='running-send-mode'}"` / `data-setting-highlighted` → `onRunningSendModeChange` `:75-78`, `:1184-1203`.
  - `settings.pasteImageAutoMention` Switch → `setPasteImageAutoMention` `:1204-1214`.
- Section `settings.messageFolding` `:1221-1247`: `settings.turnFolding` Switch → `setTurnFolding`; `settings.activityRunFolding` Switch → `setActivityRunFolding`.
- Section `settings.sessionTitleSection` `:1249-1264`: `settings.autoSessionTitle` Switch → `toggleAutoSessionTitle` `:666-669`.

### 2.4 `providers` (`v-if`) `:1540-1542`
- `<ProvidersPanel @login="emit('login')"/>` (v-if so it refetches on mount — comment `:1537-1539`).
- Detail in §3.

### 2.5 `hosts` (`v-if`) `:1026-1032`
- `<HostsPanel :open-ssh-config :pick-identity-file :create-project="(id)=>emit('createProject', id)"/>`; the two pickers are only passed when `canOpenInNative()` / `canPickWorkspaceDirectory()`. Detail in §6.

### 2.6 `remoteControl` (`v-if`) `:1034-1040`
- `<RemoteControlPanel :controller="remoteControl" :signed-in="signedIn" @login="emit('login')"/>`. Detail in §9.

### 2.7 `browser` (`v-if`) `:1042-1047`
- `<BrowserSettingsTab :initial-section="initialBrowserSection" @open-url="emit('openBrowserUrl', $event)"/>`. Detail in §7.

### 2.8 `plugins` (`v-if`) `:1544-1546`
- `<PluginsPanel/>`. Detail in §5.

### 2.9 `shortcuts` (`v-if`) `:1552-1554`
- `<ShortcutsPanel :initial-action="props.initialShortcutAction"/>`; comment: must unmount when hidden (document-level recorder). Detail in §2b.

### 2.10 `advanced` (`v-show`) `:1267-1414`
- Section `settings.versionAndUpdates` `:1268-1344`:
  - `settings.appVersion` → `button.rvalue.app-version-trigger` `@click="onAppVersionClick"` (10× trigger) `:1276`.
  - `settings.coreRef` (desktop) → mono text `coreRefText` `:1278-1284`.
  - `settings.serverVersion` (web) → text + copy IconButton (copy/`settings.copied`, icon copy→`sd-check` check) `copyServerVersion` 1.5 s reset `:447-454`, `:1285-1303`.
  - `settings.serverAddress` (web) → `daemonEndpoint` + copy `:456-462`, `:1304-1321`.
  - `settings.checkUpdate` (v-if `updateTracker.canCheck`) Button `onCheckUpdate` (`checkingUpdate`); hint `checkResultText` from outcomes available/latest/unsupported/error `:472-502`, `:1322-1331`.
  - `settings.autoDownloadUpdate` (v-if `canToggleAutoDownload`) Switch → `onAutoDownloadChange` `:468-470`, `:1332-1342`.
- Section `settings.diagnostics` `:1346-1368`: `settings.debugMode` Switch → `setTraceEnabled` (`isTraceEnabled()`); `settings.exportLog` Button → `exportLog()` (`downloadTraceLog`) `:400-402`.
- Section `settings.accessibility` (desktop) `:1370-1385`: `settings.terminalScreenReader` Switch → `setTerminalScreenReader`.
- Section `settings.agreements` `:1387-1413`: `settings.userAgreement` IconButton (external-link) → `openAgreement(USER_AGREEMENT_URL)`; `settings.privacyPolicy` IconButton → `openAgreement(PRIVACY_POLICY_URL)`. URLs `:331-332`; `openAgreement` `window.open(url,'_blank','noopener')` `:334-336`.

### 2.11 `lab` (`v-show`) `:1418-1468`
- `h3 settings.tabs.lab`. Controls (all Switch): `settings.lab.sidebarTabs` `+Hint` → `onSidebarTabsChange` (`setSidebarTabs` + track); `settings.lab.notifyUser` `+Hint` → `onNotifyUserChange` (`configStore().setNotifyUserEnabled`, bound to `experimentalFlags['notify_user']`) `:92-96`; `settings.lab.sessionMentions` `+Hint` → `onSessionMentionsChange` `:87-90`; `settings.lab.contextInspector` `+Hint` → `setContextInspectorEnabled`. Comment at `:1416-1417` explains sidebar-tabs default-off behavior.

### 2.12 `archived` (`v-show`) `:1471-1535`
- Header `settings.archivedTitle` / `settings.archivedDesc`.
- Toolbar `.archive-toolbar` `:1477-1499`: search `<input v-model="archiveQuery" :placeholder="t('settings.archivedSearch')">`; workspace `Select` (`settings.archivedAllWorkspaces` + workspace paths); sort `SegmentedControl` options archived-desc(`settings.archivedSortArchived`,icon clock)/created-desc(`settings.archivedSortCreated`,icon calendar-schedule)/name-asc(`settings.archivedSortName`,icon sort).
- Loading text `settings.archivedLoadingAll` `:1501-1503`.
- Grouped list by workspace: `.archive-workspace` with folder-closed icon, path, count `settings.archivedSessionsCount`. Each `.archive-row`: name + time (`settings.archivedAt` via `archiveTime`), Restore `<Button variant="secondary"><Icon name="undo">settings.archivedRestore` → `onRestore`, Delete `<Button variant="danger"><Icon name="trash">admin.delete` → `onDeleteArchived` `:1514-1527`.
- Empty text `settings.archivedEmpty` or `settings.archivedNoMatch` `:1531-1533`.
- Data/computed `:688-777`: `filteredArchived`, `groupedArchived`, sort comparators, `archiveTime` formatter.

---

## 2b. ShortcutsPanel + keymap

File: `apps/desktop/src/renderer/components/settings/ShortcutsPanel.vue` (436 lines).

### Structure
- Title `settings.tabs.shortcuts` `:250`; search `<input v-model="query" :placeholder="t('shortcuts.searchPlaceholder')">` with search icon `:252-255`.
- Rows: `v-for="action in filteredActions"` `.sc-row` `:259-305`. Each row label `t(action.labelKey)` + hint `t(action.descKey)` plus one of:
  - `rowError?.id === action.id` → `.hint.sc-error` message,
  - `recordingId === action.id && recordError` → error,
  - `osGlobalFailures[action.id]` → `osGlobalFailureMessage(action.id)` `:263-265`.
- Binding column `:267-304`:
  - Recording: `.sc-record-box` shows `<Kbd v-if="liveKeys.length" :keys="liveKeys"/>` else `shortcuts.recording`; cancel button `common.cancel` → `stopRecording` `:268-276`.
  - Idle: `<Kbd v-if="bindingKeys(action.id).length"/>` else `shortcuts.unassigned`; pencil IconButton `shortcuts.edit` → `startRecording`; if customized → undo IconButton `shortcuts.reset` → `onReset`; else if binding present → trash IconButton `shortcuts.unassign` → `onClear` `:277-303`.
- Footer: Reset-all Button (`shortcuts.resetAll`, undo icon) → `onResetAll` `:309-314`.

### Logic / rebindable actions
- `filteredActions` filters `SHORTCUT_ACTIONS`, hiding `captureScreenshot` when `!screenshotSupported` (bridge `isScreenshotSupported()`), then `matchesQuery` (label/desc/formatted binding) `:37-70`.
- `initialAction` prop pre-seeds query from its label `:41-42`.
- **Recording flow**: `startRecording` sets `recordingId`, clears errors, calls `setMenuSuspended(true)` + `setGlobalShortcutRecording(true)` `:77-84`. Global capture listeners on `document` `keydown` (capture) `:191`, `keyup` `:232`, `visibilitychange` `:240`.
- `onRecordKeydown` `:123-189`: Escape (no mods) cancels; `getModifierState('AltGraph')` → invalid; `bindingFromEvent(e)`; validations in order: `isValidBinding(binding, scope)` (+ menu-backed `isValidMenuBinding` for `MENU_SYNCED_ACTIONS`) → `shortcuts.invalid`; `OS_GLOBAL_ACTIONS` require `isValidMenuBinding && isAcceleratorExpressible` → `shortcuts.notGlobal`; `isReservedBinding` → `shortcuts.reserved`; `isHardcodedBinding` → `shortcuts.reservedSteer`; `isHardcodedFindBinding` → `shortcuts.reservedFind`; `findConflict` → `shortcuts.conflict{action}`. On success `setShortcutBinding`; OS-global actions use `finishOsGlobalRecording` (tracks, returns `!osGlobalFailures[id]`) else `stopRecording()`. Tracks `shortcut_binding_changed{action, op:'assign'}`.
- `finishOsGlobalRecording` `:102-114`: sets `saving`, clears `recordingId`, `await setGlobalShortcutRecording(false)`, clears errors, `setMenuSuspended(false)`.
- `onReset(action)` `:194-214`: removes override, checks restored default+extra for conflicts (rowError if conflict) then `resetShortcutBinding`; track op `reset`.
- `onClear(action)` `:216-219`: `setShortcutBinding(id, null)`; op `clear`.
- `onResetAll()` `:221-225`: `resetAllShortcutBindings`; op `reset_all`.
- `onVisibilityChange` stops recording when tab hidden `:234-238`; unmount suspends menu/global recording `:242-245`.
- `osGlobalFailureMessage` maps `channel-disabled`→`shortcuts.channelDisabled`, `invalid`→`shortcuts.invalid`, else `shortcuts.globalTaken` `:116-121`.
- Menu suspension bridge: `window.kimiDesktop.setMenuSuspended(boolean)` `:94-100`.
- Styles: `.sc-panel`, `.sc-search` (border/box-shadow transition var(--duration-fast)), `.sc-group` radius-xl, `.sc-row` min-height 52px, `.sc-record-box` accent border, `.sc-cancel` transition, `.sc-unassigned` faint `:320-436`.

### keymap.ts (`apps/desktop/src/renderer/lib/keymap.ts`, 462 lines)
- `ShortcutScope = 'global' | 'composer' | 'conversation'` `:8`. `ShortcutAction { id, scope, labelKey, descKey, defaultBinding: string|null, extraBindings?, requiresSession? }` `:10-18`.
- **Full `SHORTCUT_ACTIONS` table** (`SHORTCUT_ACTION_DEFINITIONS`, ids ordered by `SHORTCUT_ACTION_IDS`) `:20-53`:

  | id | scope | defaultBinding | extra | requiresSession |
  |---|---|---|---|---|
  | summonApp | global | `shift+mod+space` | | |
  | captureScreenshot | global | `shift+mod+s` | | |
  | newSession | global | `mod+n` | | |
  | closeSessionView | global | `mod+w` | | |
  | searchSessions | global | `mod+k` | | |
  | archiveSession | global | `alt+mod+a` | | yes |
  | toggleSideChat | global | `alt+mod+b` | | yes |
  | toggleSidebar | global | `mod+b` | | |
  | toggleRightPanel | global | `shift+mod+b` | | |
  | openFolder | global | `mod+o` | | |
  | openInDefaultApp | global | `alt+mod+o` | | yes |
  | openSettings | global | `mod+,` | | |
  | toggleTerminal | global | `ctrl+\`` | | |
  | nextPanelTab | global | `ctrl+tab` | | |
  | previousPanelTab | global | `ctrl+shift+tab` | | |
  | openDiffTab | global | `ctrl+shift+g` | | yes |
  | toggleFilesPanel | global | `shift+mod+e` | | |
  | sidebarTabOpen | global | `shift+mod+o` | | |
  | sidebarTabDone | global | `shift+mod+d` | | |
  | sidebarTabWorkspaces | global | `shift+mod+w` | | |
  | selectPrevSibling | global | `shift+mod+[` | | |
  | selectNextSibling | global | `shift+mod+]` | | |
  | composer.send | composer | `enter` | `['mod+enter','ctrl+enter']` | |
  | composer.newline | composer | `shift+enter` | | |

  (labelKey/descKey follow `shortcuts.actions.<id>.label` and `.desc`.)
- `parseBinding`/`serializeBinding` `:145-171`; `KEY_ALIASES` `:69-90`; `CODE_PUNCT` (physical `code`→key) `:102-115`; `normalizeEventKey` `:92-100`; `keyNameFromCode` `:117-125`.
- `matchBinding(e, binding)` `:173-204`: rejects AltGraph; code-first key resolution; special Apple alt-handling; requires meta for mod on Apple, ctrl for mod/ctrl elsewhere.
- `bindingFromEvent(e)` `:206-217`: `mod` = meta on Apple else ctrl; ctrl only kept on Apple.
- `BARE_ALLOWED_KEYS` `:219-236`; `isValidBinding(binding, scope)` `:240-253`: mod/ctrl always ok; alt ok (Apple requires BARE); bare global only F-keys; bare composer only enter; bare conversation in BARE set.
- `MENU_SYNCED_ACTIONS = ['openSettings','newSession','closeSessionView','openFolder','toggleTerminal']` `:255-261`; `OS_GLOBAL_ACTIONS = ['summonApp','captureScreenshot']` `:263`; `isNativeWideAction` `:265-268`.
- `isAltGrShapedBinding` `:270-275`; `isValidMenuBinding` (needs mod/ctrl/alt, not AltGr-shaped) `:277-283`; `isAcceleratorExpressible` (single-char must be `[a-z0-9]` or punct set) `:285-292`.
- **Reserved native lists** `:294-349`:
  - `RESERVED_COMMON = ['mod+z','shift+mod+z','mod+x','mod+c','mod+v','mod+a','mod+r','mod+t','mod+l','shift+mod+r','mod+0','mod+-','mod+=','shift+mod+=','mod+plus','shift+mod+plus','mod+w']`.
  - `RESERVED_NON_APPLE = COMMON + ['shift+ctrl+i','f11','alt+f4','shift+mod+v','mod+y']`.
  - `RESERVED_NATIVE_BINDINGS.apple = COMMON + ['mod+m','alt+mod+i','ctrl+mod+f','mod+q','mod+h','alt+mod+h','alt+shift+mod+v']`.
  - `.other = NON_APPLE + ['mod+m']`; `.windows = NON_APPLE + ['mod+m','alt+f','alt+e','alt+v','alt+h']`.
  - `RESERVED_EXEMPTIONS = { closeSessionView: ['mod+w'] }` `:351-353`; `isReservedBinding(binding, actionId?)` picks list by `navigator.platform`/`userAgentData.platform` `:355-371`.
- **Reserved browser lists** `:373-398`: `RESERVED_BROWSER_COMMON = ['mod+n','mod+w','shift+mod+w','mod+o','shift+mod+d','shift+mod+[','shift+mod+]','ctrl+tab','ctrl+shift+tab']`; `apple = COMMON+['alt+mod+b','mod+,']`; `other = COMMON+['mod+k','shift+mod+o','shift+mod+b']`. `isBrowserReservedBinding` `:393-398`.
- **Hardcoded** `:400-410`: `HARDCODED_BINDINGS = ['ctrl+s','mod+s','ctrl+enter','mod+enter']`; `HARDCODED_FIND_BINDINGS = ['mod+f']`; `isHardcodedBinding`, `isHardcodedFindBinding`.
- `bindingsEquivalent(a,b)` `:412-421` (normalizes mod/ctrl by platform).
- `effectiveBinding(action, overrides)` `:423-439`: override wins; else if another same-scope/native-wide action's override equals this default, default is suppressed → `null`.
- `findConflict(overrides, scope, binding, excludeId)` `:441-462`: scans all actions (cross-scope when either is native-wide), compares against effective + extra bindings, returns conflicting action id.
- `shortcutActionById(id)` `:55-57`.

### `useShortcuts.ts` (`apps/desktop/src/renderer/composables/useShortcuts.ts`)
- Overrides persisted via `safeGetJson/safeSetJson(STORAGE_KEYS.shortcutOverrides)` `:18-31`; a module-level reactive `overrides` `:52`. `resolvedBinding(id)` delegates to `effectiveBinding` `:54-58`.
- `setShortcutBinding`/`resetShortcutBinding`/`resetAllShortcutBindings`/`isShortcutCustomized`/`useShortcutOverrides` `:69-93`.
- `pushMenuShortcuts()` sends `setMenuShortcuts` map for `MENU_SYNCED_ACTIONS` to `window.kimiDesktop` `:99-108`.
- Global shortcut actions: `screenshotSupported` decides `GLOBAL_SHORTCUT_ACTIONS = ['summonApp']` or `['summonApp','captureScreenshot']` `:110-115`.
- `pushGlobalShortcuts(force)` `:140-163` calls `bridge.setGlobalShortcut(id, resolvedBinding(id))`; records `osGlobalFailures[id]={reason}` on failure (reasons `channel-disabled|invalid|conflicted`). `setGlobalShortcutRecording(suspended)` `:165-...` calls `bridge.setGlobalShortcutSuspended`; serialized via `globalQueue`.
- Deep watch persists overrides + pushes menu & global shortcuts `:watch(...)`. Focus retry throttled `FOCUS_RETRY_THROTTLE_MS = 15_000` `:...`.
- `matchShortcutAction(e, scope)` `:206-...`: first action in `SHORTCUT_ACTIONS` whose scope matches, binding resolves, `matchBinding` true, and (if no desktop bridge) not browser-reserved; returns id.
- `terminalPassesChordToPty(e, actionId)` `:...`: specific chords never pass; on macOS only ctrl-without-meta passes to pty.
- `isTerminalCopyChord` (`ctrl+c` non-mac) / `isTerminalClearChord` (`mod+k` mac).
- `App.vue:677` global dispatch: `onShortcutKeydown` matches `global`, skips composition/repeat, passes terminal chords to pty, honors `requiresSession`, overlay gating (`anyOverlayOpen`), routes to `runShortcutAction(id, 'shortcut')`.

### Hardcoded (non-rebindable) keyboard interactions found in settings-adjacent code
- `ApprovalCard.vue:255-258,311-313`: Enter (no shift) confirm, Escape cancel, mod+Enter alternative; set inside chat.
- `ConversationPane.vue:723`: Escape handling.
- Model picker: ArrowUp/Down/Enter/Escape handled locally (`ModelPicker.vue:127-145`).
- SecondaryModelPicker: Arrow/Enter/Space/Home/End/Escape + hover flyout (`SecondaryModelPicker.vue:229-281`).
- DockIconPicker roving focus: Arrow/Home/End (`DockIconPicker.vue:12-25`).
- FontSettingsPage combobox: ArrowUp/Down/Enter/Escape/Backspace (`FontSettingsPage.vue:333-367`).
- HostsPanel: Escape cancels subpage/test (`HostsPanel.vue:341-346`).
- RuntimeEnvironmentDialog: Escape closes (`@close` pathway via Dialog default).

---

## 3. Providers

Files under `packages/app-components/src/settings/`.

### ProvidersPanel.vue (315)
- View state machine `list | add | edit | managed` `:18-28`. On mount `Promise.all([loadProviders, loadModels, loadConfig])` `:56-63`.
- List view: header `settings.tabs.providers` + Add Button `providers.addProvider` (`plus` icon) → `{kind:'add'}` `:104-108`.
- Loading spinner `providers.loading` `:111-114`.
- Group **Managed** (`providers.groupManaged`) `:117`: row button → `onManagedRow` (managed view if signedIn else `emit('login')`); `ProviderBrandIcon` id=`MANAGED_KIMI_CODE_PROVIDER_ID`, label `providers.kimiSubscription`, Badge `providers.managedBuiltin`, Badge `providers.managedBadge` if signedIn; count `providers.modelCount{count}` + chevron, else `providers.loginAction` tag `:119-131`.
- Group **Custom** (`providers.groupCustom`) `:134`: empty `providers.emptyCustom`/`emptyCustomHint`; rows `providerDisplayName(p.id,t)` + Badge `p.type`; count or `providers.pendingConfig`; chevron → `{kind:'edit'}` `:140-159`.
- Flash animation: `.pp-row.flash { animation: pp-flash 1.2s var(--ease-out); }` + `@keyframes pp-flash` accent-soft→transparent `:310-314`; `flashRow(id)` clears after 1200 ms `:77-83`.
- Children mounted: `AddProviderPage`, `ProviderForm mode="edit"`, `ManagedProviderView` `:163-183`.

### AddProviderPage.vue (677)
- Source chips `preset | catalog | registry | manual` `:27-37`.
- Top bar: back button `arrow-left`; title `providers.addProvider` `:279-285`.
- Chips strip `:287-327`: preset chips (`ProviderBrandIcon :id="p.catalogId" size="xs"`, name from catalog) → `selectPreset`; catalog chip (`grid-dots`, `providers.catalog.sourceCatalog`) shown when catalog supported; `api.json` chip (`code` icon) → registry; manual chip (`tool`, `providers.chipManual`). Chip active class `.on`.
- Preset mode renders `<ProviderForm mode="preset" :preset-key>` `:330-336`.
- Catalog mode `:338-441`: loading `providers.catalog.loading`; error Banner + Retry; search Input `providers.catalog.searchPlaceholder`; entry list buttons `:359-375` with name, wire-type Badge, rejected reason or model count, `:disabled="entry.rejected"`; selected import form `ap-import` `:379-439`: id Field (required), apiKey Field w/ eye toggle (`providers.showApiKey/hideApiKey`), baseUrl (required when `needsBaseUrl`), overwrite Banner `providers.catalog.overwriteWarning`, `<ProviderModelTable v-model="importForm.models" @change>` + count; footer Back (`providers.catalog.backToList`) + Import (`providers.catalog.importAction`).
- Registry mode `:443-486`: hint `providers.catalog.registryHint`; url Field `registryUrlLabel` (placeholder `https://example.com/api.json`); apiKey optional w/ eye toggle (`providers.modelNamePlaceholder`); error Banner; Import button `providers.catalog.importAction` → `submitRegistry`.
- Manual mode renders `<ProviderForm mode="add">` `:488-493`.
- Validation `validateImport()` `:144-157`: idRequired / idInvalid (`PROVIDER_ID_PATTERN`) / apiKeyRequired / baseUrlRequired / modelRequired. `submitImport` `:159-228` (kimi override → addProvider, else importCatalogProvider + optional model-prune via updateProvider).
- `visiblePresets` filtered by catalog readiness `:46-51`; watch auto-selects first preset or falls back to manual `:53-57`.

### ProviderForm.vue (610)
- Modes `preset | edit | add` `:32-36`. Emits `added`, `saved`, `deleting`, `deleted`, `cancel` `:38-44`.
- Reactive form `ProviderFormState { id, type, apiKey, baseUrl, models }` `:86-92`; `contentTouched` `:94`.
- `fill()` prefills per mode (preset from catalog + kimi override; edit from provider rows; add blank) `:100-129`. Watch `presetKey`/`catalogEntry` refill `:131-147`.
- `onTypeChange` adapts baseUrl `:149-155`. `loadApiKey()` fetches stored key in edit mode `:159-178`.
- Fetch models: `canFetchModels` (not managed, not vertexai, baseUrl set) `:186-192`; `runFetchModels` `:208-267` merges only new models (context `256000`), notifies `providers.fetchModels.*`.
- Footer buttons `:480-510`: edit mode delete confirm flow (`providers.deleteConfirm{id,count}` / `deleteConfirmYes` / `deleteProvider`), Cancel (`common.cancel`), Save (`providers.save`).
- Fields: id (required, placeholder `my-openai`) `:391-402`; type Select (`providers.fieldType`, options `providers.types.<type>`) `:404-413`; apiKey (password/text, placeholder `sk-...` or `providers.apiKeySet`/`apiKeyManaged`, eye toggle) `:415-438`; baseUrl (placeholder `providers.baseUrlPlaceholder`) `:440-451`; models field with Fetch button (`providers.fetchModels.button`, title `providers.fetchModels.unsupportedType`) + catalog loading/error + `<ProviderModelTable>` `:453-478`.
- Brand header when preset (back button, `ProviderBrandIcon`, preset name, tag) `:374-389`.
- `submit()` `:289-...`: `validateProviderForm` (requireApiKey unless edit; requireBaseUrl) → errors `providers.error.<invalid>`; preset path uses `importCatalogProvider` unless touched/kimi override; else `addProvider`/`updateProvider`.
- Sticky footer `.pf-foot` `:591-603`; sticky brand header `.pf-head-sticky` `:536-544`.

### ManagedProviderView.vue (215)
- Signed-in body `:71-101`: rows Account (`providers.managedAccount`, `accountName`), Access mode (`providers.managedAccessMode` → `providers.managedOauth`), Available models (`providers.availableModels{count}`) with `.mpv-chip` model list + context (`formatContext`), Refresh models Button (`providers.refreshModels`, refresh icon) → `refreshModels()` `:34-48`, note `providers.managedReadonly`.
- Signed-out body `:103-119`: login title `providers.managedLoginTitle` + hint + Login Button `providers.loginAction` (emit login); `providers.availableModelsLabel` → `providers.loginToSeeModels`.

### ProviderModelTable.vue (116)
- `defineModel<ModelRow[]>` `:13`. Grid head columns `providers.colModelId* / colContext* / colDisplayName` `:43-48`; rows with three `Input`s (model/context/name placeholders `providers.modelIdPlaceholder|modelContextPlaceholder|modelNamePlaceholder`) + remove IconButton `providers.removeModel` (trash, disabled when `rows.length<=1`) `:49-89`; Add Button `providers.addModel` (plus) `:90-95`. Responsive grid at 640px.

### ProviderBrandIcon.vue (94)
- Brand map from `@lobehub/icons-static-svg` raw SVGs: kimi, zai, zhipu, deepseek, minimax, qwen `:6-22`. `brand` resolves via `MANAGED_KIMI_CODE_PROVIDER_ID`, then `matchProviderPreset`, then `matchProviderPresetByBaseUrl` `:36-44`; renders `v-html` or first-letter fallback `:52-56`. Sizes xs/sm/md/lg with per-brand background colors `:73-89`.

### Provider OAuth login entry
- Providers row for a not-signed-in managed provider shows `providers.loginAction` tag instead of count `:130`; `onManagedRow()` emits `login` `:94-97`; ManagedProviderView login button emits `login` `:110-112`; SettingsDialog forwards `@login="emit('login')"` `:1541`.

---

## 4. Model pickers

### ModelPicker.vue (466) — `packages/app-components/src/settings/`
- Props `models, current, starredIds?, loading?, unavailable?` `:13-19`. Emits `select`, `toggle-star`, `close` `:21-25`.
- Shell: mobile → `BottomSheet`, desktop → `Dialog size="lg" height="fixed" padded=false focusOnOpen=!isCoarsePointer` `:61-75`. `useDialogFocus(dialogRef, isCoarsePointer ? undefined : searchRef)` `:57-59`.
- `providerTabs` = All (`model.allTab`) + first-seen providers `:77-86`. `filtered` filters by active tab + query (name/provider/displayName/id); when tab=all sorts starred-first `:88-105`.
- Search `Input` (`model.searchPlaceholder`, autofocus unless coarse pointer) + clear button `model.clearSearch` `:175-198`.
- Chip strip (`model.providerTabs`) shown when >1 tab `:200-212`.
- States: `model.loading` spinner; `model.unavailable` alert-triangle `:214-222`.
- List `role="listbox"` `:224-260`: each `.model-row` shows display name + `metaText` (provider · context · capabilities) `:238-241`; side: check icon if current, star IconButton (`model.starTitle`/`unstarTitle`, star/star-outline) → `emit('toggle-star', id)` `:242-255`. Star CSS hidden until hover/selected/starred; `--star` color `:405-421`.
- Keyboard: ArrowUp/Down move `selectedIdx`, Enter select, Escape close `:127-145`. Footer hint keys arrowup/arrowdown · enter · escape with `model.hintNavigate|hintSelect|hintClose` `:262-271`.
- Animations: row bg transition var(--duration-fast); search-clear/star fade; `prefers-reduced-motion` disables `.chip,.model-row,.model-star,.search-clear` transitions `:463-465`.
- `CAPABILITY_LABEL_KEYS` `:38-44`; `capabilityLabel` `:46-49`.

### SecondaryModelPicker.vue (552)
- Props `modelValue, effort, groups, modelInfoById` `:9-14`; emits `select({model, effort?})` `:16`.
- `FOLLOW_DEFAULT_MODEL_ID=''`, `FLYOUT_WIDTH=188`, `HOVER_CLOSE_DELAY=250`, `VIEWPORT_MARGIN=8` `:20-23`.
- Trigger `button role="combobox"` `:317-334`: value text (`displayText`: `settings.noSecondaryModel` / label · `effortLabel`), chevron rotates 180° when open `:475-480`.
- Popup (Teleport) `:336-424`: follow-default option (`settings.noSecondaryModel`) + grouped provider options; hover/click opens effort flyout (`settings.secondaryModelEffort`; option `settings.secondaryModelEffortAuto` for null). Check icon, chevron-right caret.
- Keyboard nav `:229-281`: Enter/Space/ArrowDown open; ArrowUp/Down within column; ArrowRight opens flyout; ArrowLeft closes; Enter select; Home/End; Escape close. `focusColumn` models|efforts.
- Positioning: `positionMenu` flips up when space below insufficient `:111-123`; `positionFlyout` picks right/left by viewport space `:125-140`. Document pointerdown/scroll/resize handlers `:283-313`.
- Animations: trigger border/box-shadow/bg transition var(--duration-base); chevron rotate; menu uses `--p-menu-backdrop`, `--shadow-lg`.

### ModelSwitchConfirmDialog.vue (`packages/app-components/src/dialogs/ModelSwitchConfirmDialog.vue`)
- Props `open, hint?` `:6-9`; emits `select(action)` `:11-13`. `OPTIONS` = new/compact/continue with titleKey+descriptionKey `model.switchConfirm*` `:17-21`; plus cancel. Dialog height `auto`, close → `choose('cancel')` `:29`. Options `.model-switch-confirm__option` hover bg var(--color-hover) `:90-92`.

---

## 5. Plugins

Files: `packages/app-components/src/settings/Plugin*.vue` and `packages/app-client/src/composables/usePlugins.ts`.

### usePlugins.ts (889) — shelf view model
- State `PluginsShelfState` `:38-52` (entries, installed, capabilities, loaded/loading/error/catalogError/unsupported/capabilitiesUnsupported/capabilitiesLoadFailed/extensionHint, busy map, rowErrors map). `PluginRowAction = 'install'|'remove'|'toggle'` `:12`. `CUSTOM_INSTALL_ROW_ID='__custom__'` `:14`.
- `PluginViewModel` fields (id, installId, catalogEntry?, installedPlugin?, capability?, capabilityRequired/Unavailable, cloudOnly, official, displayName, shortDescription?/longDescription?, iconUrl?, updateAvailable) `:16-31`.
- Extension-hint dismissal persisted to localStorage `kimi-web.plugins.extension-hint-dismissed` `:72-90`.
- Capability settle polling: `awaitCapabilitySettle` (timeout 180 s, slice 5 s) `:92-152`; `handlePluginsShelfEvent` for `pluginsChanged`/`capabilityChanged` `:161-179`.
- Error mapping `errorMessage` (DaemonApiError details appended) `:185-194`; not-found code `40419`, catalog-changed `40934`, missing route 404 `:225-236`.
- Row building `makeRow` `:574-618`: capabilityRequired, cloudOnly (all platforms cloud), official, localized display/short/long description, updateAvailable.
- `pluginRowShowsInstall(row)` `:461-471`: hidden when cloudOnly or no catalogEntry; capability rows require capability present+supported; install when not installed or (updateAvailable and webbridge/ready).
- Installed grouping `installedGroup`/`compareInstalledRows` (marketplace rank 0 vs custom 1, then installedAt desc, then id) `:638-662`.
- Capabilities: `loadPluginCapabilities` picks `previewPlugin` (catalog) or `getPluginInfo` (installed) `:674-699`. `pluginUsesInstalledCapabilities` `:664-672`.
- Install: `installEntry` (capability → `setupCapability`; else `installPlugin`) `:705-721`; `setupCapability` loops on `40924` stop-processes confirmation with `confirmStopProcesses`, syncs webbridge extension hint `:723-748`.
- Returned API `:815-889`: `state, rows, marketplaceRows, officialRows, curatedRows, capabilityRows, installedRows, installedGroups, probeSupport, clearRowErrors, refresh, loadPluginCapabilities, install, installRow, installSource, setupCapability, dismissExtensionHint, remove, setEnabled, busyKey`. `setEnabled` optimistic with revert + not-found handling `:862-886`; `remove` local + capability partial `:848-861`; `installSource(source)` runs under `CUSTOM_INSTALL_ROW_ID` `:838-842`.

### PluginsPanel.vue (423)
- `usePlugins({locale})`; on mount `clearRowErrors(); connectEventsIfNeeded(); refresh(true)` `:38-42`.
- View toggle: SegmentedControl `settings.plugins.marketplace` / `myPlugins` `:71-78`, `:145-150`.
- Search Input (`settings.plugins.searchPlaceholder`), inert/hidden when not marketplace `:151-166`.
- Custom install Button (`settings.plugins.customInstall`, plus icon) → opens Dialog `:167-208`: Input (`customInstallPlaceholder`), hint (`customInstallHint`), error `<p.pp-error>`; footer Cancel (`common.cancel`) + Install (`settings.plugins.install`, submit, disabled when empty) → `submitCustom` `:101-111`.
- Catalog-error notice (`settings.plugins.catalogUnavailable`) + Retry (`settings.plugins.retry`) → `refresh(true)` `:209-214`.
- Loading `common.loading` `:217-220`; load error Banner + retry `:222-227`.
- `<PluginDetails>` when a row is selected `:229-234`.
- Marketplace sections: Official (`settings.plugins.official`) + Curated (`settings.plugins.curated`) with `<PluginRow>` each; EmptyState `settings.plugins.searchEmpty|empty` `:237-258`.
- Installed sections: Custom (`settings.plugins.custom`) + Marketplace (`settings.plugins.marketplaceGroup`) with `data-origin`; EmptyState `settings.plugins.installedEmpty` `:260-282`.
- Selection helpers `openDetails`/`closeDetails` move focus to header button / row button (uses `[role="tab"][aria-selected="true"]` fallback) `:113-134`.

### PluginRow.vue (201)
- `.plugin-row__main` button `:data-plugin-row="row.id"` → `emit('details')`; shows `PluginIcon`, name + version, 2-line clamped description `:38-57`. `<PluginActions install-variant="secondary"/>` `:58`. `<PluginStatus>` `:60`.
- Extension hint block (`kimi-webbridge`): globe icon, `settings.plugins.extensionHintTitle`; Chrome / Edge external Buttons (`openExternal`) + guide Link (`settings.plugins.extensionGuide`); dismiss IconButton (`settings.plugins.dismissHint`, close icon) → `dismissExtensionHint` `:61-86`. Extension URLs `:22-27`.

### PluginStatus.vue (66)
- Shows notices when `capabilityUnavailable` (`settings.plugins.capabilityUnavailable`), `capability.supported===false` (`settings.plugins.unsupported`), `cloudOnly` (`settings.plugins.cloudOnly`), or error (via `pluginErrorMessage`, role alert) `:15-64`.

### PluginActions.vue (275)
- Props `row, installVariant?` `:23-26`. Uses `installRow, remove, setEnabled, busyKey`, `useMcpAuthorization().authorizePlugin`.
- Install Button (xs; variant Install primary unless installed→secondary; label `installing`/`update`/`install`) `:171-180`; install calls `installRow` with `confirmStopProcesses` then `authorizePlugin(installed.id)` on first install `:63-74`.
- When installed: enabled `<Switch>` (`settings.plugins.enabled`) → `setEnabled(id, $event)`; more-actions IconButton (`settings.plugins.moreActions`, dots-horizontal) → anchored Menu with Remove MenuItem (`settings.plugins.remove`, danger) `:181-213`.
- Anchored menu uses `useAnchoredMenu`; `onMenuKeydown` Escape closes/refocuses, arrow nav via `menuNavigationIndex` `:118-137`.
- Confirm dialogs: stop-processes (`webbridge` variant keys) and remove (`removeConfirmTitle`/`removeConfirmMessage`/`remove`, variant danger, `initial-focus="cancel"`) `:215-237`. Copy computed `stopProcessesConfirmCopy` `:77-90`.
- Transition `menu-pop` (enter opacity+transform var(--duration-base), leave var(--duration-fast)) `:257-274`.

### PluginDetails.vue (318)
- Header: back IconButton (`settings.plugins.back`) → `emit('back')`; title `breadcrumbParent / row.displayName` `:124-135` (`breadcrumbParent` = `myPlugins` or `marketplaceGroup` `:50-54`).
- Hero: `PluginIcon size="lg"`, name, origin Badge (`originLabel`: custom/official/curated/marketplaceGroup `:39-49`), version chip (`versionLabel`), update chip (`settings.plugins.updateTo{version}`) `:137-156`. `<PluginActions>`.
- `<PluginStatus>` `:158`.
- Introduction section (`settings.plugins.introduction`) long description + Homepage Link (`settings.plugins.homepage`, external) `:161-174`.
- `<PluginCapabilities>` with capabilities/loading/error/pluginId/authorization + `@authorize/@cancel/@reset/@retry/@retry-capabilities` `:175-187`.
- Capability load keyed by `capabilitiesKey` watch (row/installed id/version/sourceView/locale) `:61-88`; MCP authorization refresh `:90-120`.

### PluginCapabilities.vue (375)
- Groups Applications (`settings.plugins.applications`) MCP servers + Skills (`settings.plugins.skills`) `:126-225`.
- MCP item: icon (fallback `mcp` icon), displayName, `settings.plugins.authorized` Badge, description; action states: authorized→`cancelAuthorization`; resetting→spinner `resettingAuthorization`; waiting→spinner `authorizing` + `cancelAuthorization`; openBlocked→external Link `openAuthorizationLink`; idle→Authorize/`retryAuthorization` (`settings.plugins.authorize`/`retryAuthorization`) `:152-210`. Error `settings.plugins.authorizationFailed` `:203-210`.
- Skill item: `skill` icon, name, description or `settings.plugins.skillGuide` `:217-223`.
- Reset ConfirmDialog (`settings.plugins.cancelAuthorization` / `resetAuthorizationConfirmMessage{name}`) `:227-240`.
- `authVisible`/`authState` gating `:65-80`.

### PluginIcon.vue (57)
- `img` with `@error="failed=true"` else `plugin` Icon; sizes md/lg; radius-lg, sunken bg.

### pluginErrorMessage.ts (14)
- Rewrites `Cannot install plugin from <X>: No manifest at kimi.plugin.json or .kimi-plugin/plugin.json` → `t('settings.plugins.missingManifest', {source})`; otherwise returns raw.

---

## 6. Hosts

### HostsPanel.vue (874) — `packages/app-components/src/settings/`
- Props `openSshConfig?, pickIdentityFile?, createProject?` `:15-19`.
- Page modes `list | add | edit` `:26`; add tab `config | manual` `:27`.
- Load: `store.load()` + `store.loadSshConfig()` on mount `:529-539`. Focus-host watcher `applyFocusHost` `:209-233`.
- List head: `settings.hosts.title` + Add Button (`settings.hosts.add`, plus) → `startAdd` `:550-557`.
- Add page source tabs SegmentedControl (`settings.hosts.sshHostsTitle` / `addManually`) `:559-566`; picker actions open-ssh-config IconButton (`settings.hosts.openSshConfig`) + refresh IconButton (`settings.hosts.sshHostsRefresh`) `:567-574`.
- Manual/edit form `showForm` `:577-623`: hint `settings.hosts.formHint`; Field name (`settings.hosts.nameLabel`, placeholder `namePlaceholder`, error `nameRequired|nameTooLong|nameDuplicate`) `:580-582`; Field target (`targetLabel`, hint `targetHint`, placeholder `targetPlaceholder`, `targetRequired`) `:583-585`; Field identity file (`identityLabel`/`identityHint`, placeholder `~/.ssh/id_ed25519`) + Browse Button (`settings.hosts.identityBrowse`, when `pickIdentityFile`) `:586-591`; Advanced toggle (`settings.hosts.advanced`, chevron) revealing remoteBin Field (`binLabel`/`binHint`, placeholder `~/.kimi-code/bin/kimi`) `:593-602`.
- Footer `.re-foot` with `<HostTestResult>` (running/failed) + error Banner + actions: Delete (`settings.hosts.delete`, danger, edit mode), Cancel (`common.cancel`), Save-anyway (`settings.hosts.saveAnyway`, only when test failed), Save (`settings.hosts.save` or `retry` when failed; loading busy||testing) `:604-622`.
- SSH config picker `showHostPicker` `:625-640`: failure note `sshHostsFailed`; detected host rows (alias + target, Add Button `settings.hosts.addHost` → `addHost`) `:627-635`; notes `sshHostsMissing|sshHostsEmpty|sshHostsAllAdded`.
- Hosts list `:642-741`: empty `emptyTitle`/`emptyHint`; per row: lead (clickable when expandable) name + StatusDot (`dotFor`) + status label (`workspace.hostState.<state>`); failure button (chevron) toggling detail; warning button for needsModels/copyFailed; Enabled Switch (`settings.hosts.enabledLabel{name}`); create-project IconButton (folder-plus, when ready, labels `sidebar.newWorkspace*`); more IconButton (`settings.hosts.options`, dots-horizontal) → anchored Menu.
- Row failure detail `:714-726`: `<HostTestResult state="failed">` + Reconnect (`settings.hosts.reconnect`) + Edit (`settings.hosts.edit`).
- Row setup detail `:727-736`: needsModels → sign-in Button (`workspace.hostNotice.signIn`) + copy-local (`workspace.hostNotice.useLocal`); copyFailed → retry Button.
- Row Menu `:743-771`: create-project, Edit (`settings.hosts.edit`, pencil), Reconnect (`settings.hosts.reconnect`, refresh), sign-in/out (`workspace.hostNotice.signIn` / `settings.hosts.kimiSignOut`), Copy local (`settings.hosts.copyLocal`, copy), Delete (danger, trash). Menu transition `menu-pop`.
- No `settings-common.css` sharing; own styles.
- Copy/provider-copy flow: `copyRow`, `copyToRow` (confirm via `failureText.confirmCopy`) `:466-474`; `rowNotice` states needsModels/copyFailed/copying/copied `:138-145`; `noticeText`/`setupText` `:152-170`. `copyFeedbackId` timer 4000 ms `:172-179`.
- Row flash animation `.re-row.flash { animation: re-flash 1.2s var(--ease-out) }` + `@keyframes re-flash` `:788-792`.
- Failure text: `useHostFailureText` (`packages/app-components/src/composables/useHostFailureText.ts`) — `label` maps `workspace.connectFailure.<code>` (with outdated-version special case), `hint` maps `workspace.connectFailureHint.<code>{host,name}`, `confirmCopy` opens deactivate-style confirm (`settings.hosts.copyConfirmTitle/Message/Confirm`).
- `test()` uses `store.test(def, signal)`, on failure stores `{failure, reason, hint, detail}` `:365-391`.

### HostTestResult.vue (115)
- Props `state:'running'|'failed', endpoint, failure?, reason?, hint?, detail?` `:11-18`.
- Running: spinner + `settings.hosts.testing` + endpoint `:69-73`.
- Failed (role alert): reason, hint + command button. `command`/`commandLabel`: `executor_not_found` → install command (`curl -fsSL https://code.kimi.com/kimi-code/install.sh | bash`, label `settings.hosts.copyInstallCommand`), `executor_outdated` → `kimi upgrade` (label `settings.hosts.copyUpdateCommand`) `:8-9`, `:26-33`. Copy detail button (`common.copy`, icon copy→check) `:86-91`. Copy flash reset 1200 ms `:43-59`.
- Types: `AppHostConnectFailure` from app-core api.

---

## 7. Browser settings (desktop)

### BrowserSettingsTab.vue (807) — `apps/desktop/src/renderer/components/browser/`
- Props `initialSection?: BrowserSettingsSection` default `'settings'` `:37-39`; emits `openUrl` `:40`.
- Sections SegmentedControl (`sectionOptions`): settings (`browser.settings.title`, icon settings), downloads (`browser.downloads.title`, download), history (`browser.history.title`, list), sites (`browser.sites.title`, globe) `:57-62`, `:324-331`.
- **Settings section** `:334-436`:
  - `browser.settings.agentControl` Switch → `setAgentControl` (tracks `browser-agent-control`) `:130-134`.
  - `browser.settings.subagentControl` Switch (disabled unless agentControl) → `setSubagentControl` `:136-140`.
  - `browser.settings.agentLocalFiles` Switch (disabled unless agentControl) → `setAgentLocalFiles` `:142-144`.
  - `browser.settings.searchEngine` Select (`searchOptions` from `BROWSER_SEARCH_ENGINES`) → `setSearchEngine` (tracks `browser-search-engine`) `:83-87`.
  - `browser.settings.autoplay` Select (`autoplayOptions` block/allow) → `setAutoplay` `:70-72`.
  - `browser.settings.sound` Select (`soundOptions` muted/on) → `setSound` `:79-81`.
  - `browser.settings.downloadsPrompt` Switch (`askWhereToSave`) → `setAskWhereToSave` `:146-150`.
  - `browser.settings.agentDownloadLocation` (v-if agentDownloads): path `<code>`, fallback/access hints; actions: grant access Button (`agentDownloadAccess`/`AccessRetry`, loading `checkingAccess`), Choose (`agentDownloadChoose`), Reset (`agentDownloadReset`) `:394-409`.
  - `browser.settings.agentDownloadLimit` Select (`agentLimitOptions` from `BROWSER_AGENT_DOWNLOAD_LIMITS` + unlimited) → `setAgentDownloadLimit` `:169-176`, `:410-418`.
  - `browser.settings.defaultZoom` Select (`zoomOptions` 75/90/100/110/125/150%) → `setDefaultZoom` `:205-213`.
  - `<BrowserUserAgentSettings v-if="snapshot" :snapshot @update="snapshot=$event"/>` `:435`.
- **Downloads section** `:438-553`: refresh IconButton (`browser.downloads.refresh`) + Clear Button (`browser.downloads.clear`) when any removable; search Input (`browser.records.searchDownloads`); grouped by date (`browser.records.today|yesterday`, else long date) `:274-282`; items with filename open button, status, ProgressBar when progressing; actions pause/resume/retry/cancel/copy-link/show-in-folder/remove with labels `browser.downloads.pause|resume|retry|cancel|copyLink|linkCopied|showInFolder|remove` `:464-548`.
- **Sites section**: `<BrowserSitesPanel>` `:555`.
- **History section** `:557-597`: refresh IconButton (`browser.history.refresh`); search Input (`browser.records.searchHistory`); grouped list with Favicon + title + url·time, click → `emit('openUrl', url)`; Clear Button (`browser.history.clear`) → `clearHistory` `:215-217`.
- Refetch on window focus when downloads; downloads watch owner toggled by section `:292-299`.

### BrowserUserAgentSettings.vue (573)
- Prop `snapshot`; emits `update`. Modes `default | custom` (`browser.settings.userAgentDefault|Custom`) `:66-67`. Validation `browser.settings.userAgentTooLong{max}|userAgentNewline|userAgentInvalid` `:82-83`. Preset name validation keys `userAgentPresetName*` `:88-96`. Buttons Load preset (`userAgentLoadPreset`), Save preset (`userAgentSavePreset`); preset Menu with built-in group; copy default value (`userAgentCopy`/`userAgentCopied`); placeholders `userAgentPlaceholder`. Saved-preset menu with delete confirm.

### BrowserSitesPanel.vue (150)
- List view: error status; search Input (`browser.sites.search`); rows click → select; empty `browser.sites.empty`.
- Detail view: back Button (`browser.sites.backToList`); origin title; `browser.sites.autoplay` Select (default/allow/block `browser.sites.autoplayStates.*`); `browser.sites.sound` Select (default/on/muted `soundStates.*`); per-`BROWSER_SITE_PERMISSIONS` Select (`browser.sites.permissions.<p>`, states `browser.sites.states.*`); cookies `browser.sites.cookies{count}`; clear data: `browser.sites.clearMessage{origin}` confirm + `browser.sites.deleteData` (danger) `:112-119`.

### BrowserDeviceToolbar.vue (483)
- `device-toolbar` (aria `browser.device.toolbarAria`): dimensions label (`browser.device.dimensions`), device/profile dropdown, width/height inputs (`browser.device.width|height`), rotate IconButton (`browser.device.rotate`), background menu (`browser.device.backgroundAuto|Light|Dark`), scale menu (`browser.device.fitToWindow` + fixed scales). Emits `backgroundChange`. (Referenced by browser panel, not the settings dialog directly.)

---

## 8. Fonts

Targets: `ui | transcript | code | terminal`; follow graph `transcript→ui`, `terminal→code` (`useFontPrefs.ts:16-17`).

### FontSettingsPage.vue (761)
- Entry from SettingsDialog general tab via `useSettingsSubpage` when a `FontSettingsRow` is clicked `SettingsDialog.vue:892-895`. Wrapped in `<SettingsSubpage :parent-title="t('settings.fonts')" :title="t(FONT_TITLE_KEYS[target])" :description="t(FONT_HINT_KEYS[target])" fit @back>` `:410-416`.
- `<FontSettingsPreview :target>` specimen `:418`.
- Terminal-only base size `<NumberInput :model-value="prefs.size" :min="FONT_SIZE_MIN(9)" :max="FONT_SIZE_MAX(32)" :placeholder="13" :aria-label="t('settings.fontBaseSize')">` → `onSize` (tracks `font-<target>-size`) `:395-405`, `:419-431`.
- Mode label `settings.fontModeLabel` + `<RadioCardGroup :model-value="mode" :options="modeOptions" @update:model-value="setMode">` `:432-438`.
  - `modeOptions` from `fontModes(target)`: mono/plain targets `['kimi','system','custom']`, followable `['same','kimi','system','custom']` (`useFontPrefs.ts:25-27`). Labels: same→followLabel, else `settings.fontSystemDefault|fontKimiDefault|fontModeCustom`. Descriptions `settings.fontModeSame*Desc|fontModeSystem*Desc|fontModeKimi*Desc|fontModeCustomDesc`; Windows system adds `settings.fontModeSystemWindowsDesc` `:64-80`.
  - `#description-addon` for `custom` shows info IconButton (`settings.fontFamilyHintFull`) `:439-450`.
  - `#detail` for `custom` renders the token combobox `:451-575`.
- Custom token combobox: chip list (`fs-chip` draggable; grip icon, order number, name, origin Badge, remove IconButton `settings.fontRemoveFamily{font}`/`fontRemoveFamilyTooltip`) `:460-493`; token `<input role="combobox">` (placeholder `settings.fontFamilyEmpty`, aria `settings.fontFamily`) `:494-509`; menu (Teleport) `role="listbox"` with bundled group `settings.fontsKimiCode`, system group `settings.fontsSystem`, loading `settings.fontsLoading` spinner, add-candidate MenuItem `settings.fontAddFamily{font}`, unavailable note `settings.fontsUnavailableNote` `:510-572`.
- Reorder: `useWrapReorderDrag` + `movedOrder` (`:369-393`); chip keyboard ArrowLeft/Right move, Backspace/Delete remove `:381-393`. Menu paging `FONT_MENU_PAGE_SIZE=60` `:143-147`, `:240-247`. Positioning constants MENU_GAP=4/MARGIN=8/MAX_HEIGHT=240 `:98-120`.
- Chip CSS: `.fs-chip` cursor grab, dragging styles, `.fs-tokens.is-reordering .fs-chip` transition transform var(--duration-fast) var(--ease-in-out), reduced-motion disables `:645-681`.

### FontSettingsRow.vue (144)
- Button `:data-settings-subpage-origin="target"` → `emit('open', target, rowRef)` `:68-83`. Label from `FONT_TITLE_KEYS[target]` + `FONT_HINT_KEYS[target]` hint; summary text computed (follow label / kimi/system default / joined family names with `+N` overflow measured via canvas `summaryTextWidth`) `:26-57`. Chevron right. Hover bg + inset focus ring.

### FontSettingsPreview.vue (198)
- `<figure.font-specimen>` caption `settings.fontPreviewCaption`; `ui`→`FontUiPreview`; `code`→`HighlightedCode` (inverse-square-root sample with line numbers, bold keywords); `transcript`→inline chat specimen (Apollo keys `settings.fontPreviewApolloGo|Landed|Copy|Crater`) using Markdown + MessageTime; `terminal`→`TerminalFontPreview` `:35-69`.

### FontOptionPreview.vue (91)
- Shows name (bundled label / metadata name / family) + origin+sample; uses `@font-face "Adobe Blank 2"` for blanking; IntersectionObserver previews/loads font metadata `:21-38`.

### FontUiPreview.vue (661)
- Scaled (900×440, max-height 380, ResizeObserver scale) mock app window; chrome via `fontPreviewChrome({isMacosDesktop,isWindowsDesktop,isLinuxDesktop,hasCustomTitleBar})` `:12-17`, `:26-38`. Renders titlebar (menus `app.menuFile|Edit|View|Help`), traffic lights / gnome / windows captions, sidebar (newChat/search/workspaces/sessions/footer account "Neil"), main composer preview. Pure presentational (role="img", aria `settings.fontPreview`).

### TerminalFontPreview.vue (111)
- Xterm-based preview: `useTerminalFonts` options, `terminalPreviewScreen(cols, rows)` sample, theme from CSS tokens, FitAddon, `disableStdin`, `cursorBlink:false`, `cursorStyle:'bar'`, ResizeObserver fit, re-theme on `useIsDark` `:18-93`.

### terminalPreviewScreen.ts (31)
- Generates responsive ASCII screen (heading `Kimi Code /help`, directory, status `Kimi K3.1 Pro thinking: max  context: 0%`, prompt box `╭─╮`, cursor position) by width/height buckets.

### fontPreviewChrome.ts (19)
- `FontPreviewChrome = 'macos'|'windows'|'linux'|'plain'`; `fontPreviewChrome(platform)`; `FontPreviewBrandKey` injection key.

### fontSettingsLabels.ts (57)
- `FONT_TITLE_KEYS` {ui:`settings.uiFont`, transcript:`settings.transcriptFont`, code:`settings.codeFont`, terminal:`settings.terminalFont`}; `FONT_HINT_KEYS` {…Hint}; `useFontFamilyLabel()` maps system-ui/`settings.fontSystemUi`, system-mono/`settings.fontSystemMono`, Noto SC/`settings.fontNotoSansSc`, bundled label, metadata name, else family. `FONT_CHIP_ORIGINS` {system:`settings.fontOriginSystemDefault`(neutral), bundled:`fontOriginBuiltIn`(info), installed:`fontOriginInstalled`(success), manual:`fontOriginManual`(warning)}; `fontChipOrigin` inference.

### Composables
- `packages/app-core/src/composables/useFontPrefs.ts` (230): `FontMode='same'|'system'|'kimi'|'custom'` `:6`; `DEFAULT_FONT_MODE='kimi'` `:23`; `FONT_SIZE_MIN=9`, `FONT_SIZE_MAX=32`, `FONT_FAMILIES_MAX=16` `:19-21`; `KIMI_CODE_FAMILIES` {ui/transcript: Schibsted Grotesk Variable + Noto Sans SC Variable; code/terminal: JetBrains Mono Variable} `:41-46`; `systemFontKeyword` ui-monospace/system-ui `:52-54`; localStorage key `kimi-web.fonts` `:56`; sanitizers `sanitizeFontPrefs` `:125-133`; `effectiveFontPrefs` `:141-149`; CSS var map `TARGET_VARS` {ui:`--user-font-ui`/`--base-font`, transcript:`--user-font-transcript`/`--user-transcript-size`, code:`--user-font-mono`/`--user-code-size`, terminal:`--user-font-terminal`/`--user-terminal-size`} `:151-156`; `quoteFontFamily` w/ `SYSTEM_MONO_FAMILIES` fallback `:158-164`; `fontCssVars` `:166-172`; `applyFontPrefs` writes vars + `loadBundledFonts` `:190-201`; `useFontPrefs()` returns `{fontPrefs, setFontPref}` (`setFontPref` sanitizes + persists + DOM sync via effectScope watch + storage event) `:203-229`.
- `packages/app-core/src/composables/useLocalFonts.ts` (98): states idle/querying/ready/unavailable; `query()` via `window.queryLocalFonts()`; representative face per family (prefers upright); `ensureLocalFontsIfPermitted()` checks `navigator.permissions.query({name:'local-fonts'})`; `localFontSearchNames`.
- `packages/app-core/src/composables/loadBundledFonts.ts` (37): LOADERS map for the three bundled families (schibsted-grotesk, noto-sans-sc, jetbrains-mono via `@fontsource-variable` wght + italic), dedupes, then `document.fonts.load('1em "<family>"')`.
- `packages/app-client/src/composables/useFontMetadata.ts` `:26` — `useFontMetadata()` (metadata, `previewFontMetadata`, `releaseFontMetadata`, `ensureFontMetadata`).

---

## 9. Remote control

Files: `apps/desktop/src/renderer/components/remote-control/*` + `apps/desktop/src/renderer/composables/useRemoteControl.ts`.

### RemoteControlPanel.vue (394)
- Props `controller: RemoteControlController`, `signedIn` `:18-21`; emits `login` `:23-25`. On mount `controller.open()` `:52-54`; refresh devices when signedIn changes `:56-61`.
- Enable row: Switch (`remoteControl.title`/`statusOn` label; desc `remoteControl.enableHint`) → `onSwitch`; `onSwitch(true)` when not signedIn tracks `login_required` and emits `login`, else `enable()`; `onSwitch(false)` → `disable()` `:105-139`. Disabled while initialLoading/opening/closing.
- When enabled with url: `<RemoteControlShare :url source="panel">` + security note (`remoteControl.securityNote`, info icon) `:207-213`.
- Restore-state row: Switch (`remoteControl.restoreState`/`restoreStateHint`) → `controller.setRestoreEnabled` `:215-228`.
- Errors: `restoreStateError`, `toggleError`, initial `statusLoadFailed`+`statusError` w/ Retry (`remoteControl.retry`), refresh error w/ retry `:229-242`.
- Signed-in: `<RemoteControlDeviceList :devices :current-device-id :refresh :rename @confirm="requestConfirm">` `:245-257`.
- Conflict Dialog (`remoteControl.conflictTitle`, panel-class `rcp-conflict-dialog`): meta `conflictMeta{pid,time}`, hint `conflictHint`, `<RemoteControlShare :url source="conflict_dialog">`, error; footer Continue-using (`remoteControl.continueUsing`) + Takeover (`remoteControl.takeover`, loading `takingOver`) `:260-283`. `onTakeover` tracks outcomes `:82-103`; `closeConflictDialog` `:73-80`.
- `requestConfirm(device)` `:153-183`: offline→delete, else deactivate; confirm dialog (`remoteControl.deleteTitle|deactivateTitle{name}`, hint `deleteHint|deactivateHint{name}`, confirm `delete|deactivate`, cancel `remoteControl.cancel`, danger, initialFocus 'cancel'); tracks `deactivate|delete` with `ok|cancelled|error`.

### RemoteControlShare.vue (137)
- QR: `createRemoteControlQrDataUrl(url)` → `<img>` (`remoteControl.qrAlt`, caption `remoteControl.qrCaption`) `:23-32`, `:62-66`. Actions: copy link Button (`remoteControl.copyLink`/`copied`, icon copy→check) → `copyLink` (2 s reset; error `remoteControl.copyFailed`; tracks `copy_link`), Open page Button (`remoteControl.openLink`, external-link) → `window.open(...,'_blank','noopener,noreferrer')` (tracks `open_link`) `:34-54`, `:67-77`.

### RemoteControlDeviceList.vue (473)
- Head `remoteControl.devicesTitle` + refresh IconButton (`remoteControl.refreshDevices` aria, tooltip `remoteControl.refresh`) → `onRefresh` (tracks `refresh_devices`); spin animation `.rc-devices__refreshing` 700 ms linear when refreshing `:119-130`, `:288-293`.
- States: loading spinner; error `devicesLoadFailed`+detail+Retry; empty `emptyDevicesTitle`/`emptyDevicesHint` (device-desktop icon) `:132-148`.
- Rows `:150-233`: device icon; rename form (Input maxlength 50, placeholder `remoteControl.renamePlaceholder`, aria `rename`; save IconButton `save`, cancel IconButton `cancel`; Esc cancels) when renaming else info (name, current-device chip `remoteControl.currentDevice`, meta `platform · client_version`, status `online|offline` with StatusDot), more IconButton (`remoteControl.deviceMenu`, dots-horizontal) → anchored menu `:166-229`.
- Device menu (Teleport, transition `rc-device-menu-pop`): Rename (`remoteControl.rename`), Deactivate (online, `remoteControl.deactivate`, danger), Delete (offline, `remoteControl.delete`, danger) `:236-270`.
- Rename logic `:65-105`: max 50 chars, tracks `rename ok|cancelled|error`; error `remoteControl.renameFailed`.
- Menu animation keys `rc-device-menu-pop-*` (enter base, leave fast, scale(0.97) translateY) `:438-453`; reduced-motion disables `:464-471`.

### useRemoteControl.ts (309)
- `RemoteControlConflictHolder {pid, local_origin, device_id, url, started_at}` `:32-38`; conflict code `40928`, `alreadyRunningHolder` `:40-63`; `remoteControlErrorText` `:65-68`.
- `useRemoteControl(api=getKimiWebApi())` `:70-307` returns refs + methods: `status, statusLoading, statusError, toggleError, conflict, enabling, disabling, devices, devicesLoading, devicesRefreshing, devicesError, takingOver, conflictDialogOpen, restoreEnabled, restoreStateLoading, restoreStateSaving, restoreStateError, loadStatus, loadRestoreState, open, setEnabled, setRestoreEnabled, refreshDevices, renameDevice, deactivateDevice, deleteDevice, takeover, dispose`.
- `scheduleSettlePoll` polls every 1000 ms while state starting/stopping `:97-105`; `setEnabled` optimistic + conflict holder capture on `40928` `:188-217`; `takeover()` deactivates holder device then enables `:259-275`; restore-state bridge methods `getRemoteControlRestoreState`/`setRemoteControlRestoreState`/`onRemoteControlRestoreFinished` `:19-30`.

---

## 10. Dialogs opened from settings

### DockIconPicker.vue (115) — `apps/desktop/src/renderer/components/settings/`
- Radiogroup (`settings.appIcon` aria) of 2 options: `light`→`settings.appIconDefault`, `dark`→`settings.appIconBlack` `:27-30`. Each button `role="radio"`, BrandLogo variant tile + label; roving tabindex; ArrowLeft/Right/Up/Down/Home/End move+emit `:12-25`. Item transition background/color/box-shadow var(--duration-base); `.is-on` raised + shadow-xs `:87-97`.

### PlanUsageCard.vue (298) — props `onFetchUsage, active` `:18-21`
- Loads on mount; `quota`/`wallet`/`usageRows`/`breakdown` computeds; tracks `plan_usage_card_viewed{usage_bucket}` once `:71-80`.
- Renders `<PlanUpgradeCard>` when free-account error (402/403) `:93`. Otherwise usage rows (`settings.planUsage.title`) with label `formatQuotaLabel`, reset hint, legend (Kimi/Code swatches) for `monthTotal`, value `settings.planUsage.usedPct{pct}` + meter (stacked for monthTotal) `:95-140`; booster section (`settings.planUsage.boosterTitle`, monthlyUsed/boosterLimit/boosterBalance) `:142-176`. Loading spinner; error `settings.planUsage.loadFailed` + Retry (`settings.planUsage.retry`); empty `settings.planUsage.empty` `:98-107`.
- Meter width transition var(--duration-base) var(--ease-out) `:296`.

### RuntimeEnvironmentDialog.vue (169)
- Props `overrides`; emits `close`. Fields `:23-28`: `KIMI_CODE_HOME` (`settings.runtimeEnvironmentHome`, text), `KIMI_CODE_OAUTH_HOST` (`…OauthHost`, url), `KIMI_CODE_BASE_URL` (`…BaseUrl`, url), `KIMI_CODE_REMOTE_CONTROL_RELAY_URL` (`…RelayUrl`, url). Required (asterisk) except HOME.
- Dialog title `settings.runtimeEnvironmentTitle`, description `…Description`, `initial-focus` Home input, close-on-overlay false `:81-89`. Inputs disabled when busy, `:error`/`aria-invalid` when `invalidField`, error text `…InvalidHome|…InvalidUrl` `:92-121`.
- General error (role alert) `:123`. Footer: Reset (`settings.runtimeEnvironmentReset`, secondary) → `onReset`; Save (`settings.runtimeEnvironmentSave`, primary, submit, loading busy) → `onSave` `:124-131`. Save/reset call bridge `saveRuntimeEnvironmentOverrides`/`resetRuntimeEnvironmentOverrides`; failure text `…SaveFailed|…ResetFailed|…Unavailable` `:39-77`.

### LanguageSwitcher.vue (34)
- Props `panel` ('settings'|'mobile_settings'|'user_menu', default settings), `size` ('xs'|'sm'|'md', default md) `:9-15`. `<SegmentedControl :model-value="locale" :options="availableLocales" :size>`; `choose()` validates, `setLocale(code)`, tracks `settings_changed{language, source_panel}` `:23-28`.
- Locales (from `apps/desktop/src/renderer/i18n/index.ts`): `en` (English), `zh` (简体中文).

---

## Appendix A — Settings dialog animations / transitions inventory

| Where | Name/Property | Duration/Easing | Ref |
|---|---|---|---|
| Dialog panel height | `transition: height` | `var(--duration-slow) var(--ease-in-out)` | SettingsDialog.vue:1838 |
| Dialog panel height (reduced motion) | disabled | — | :1840-1842 |
| Settings tab button | background/color | `var(--duration-fast) var(--ease-out)` | :1629 |
| Body scrollbar thumb | background | `var(--duration-base) var(--ease-out)` | :1641 |
| `.settings-group > .row` | background-color/box-shadow | `var(--duration-slow) var(--ease-out)` | settings-common.css:26-29 |
| `.row.row-highlighted` | `settings-row-highlight` keyframe | `var(--duration-flash) var(--ease-out)` | settings-common.css:47-58 |
| Highlight auto-clear timer | 2200 ms | — | SettingsDialog.vue:292-295 |
| Body-scroll fade timer | 900 ms | — | :311-314 |
| Provider row flash | `pp-flash` keyframe | `1.2s var(--ease-out)`, timer 1200 ms | ProvidersPanel.vue:310-314, :77-83 |
| Host row flash | `re-flash` keyframe | `1.2s var(--ease-out)`, timer 1200 ms | HostsPanel.vue:788-792, :201-207 |
| Plugin actions menu | `menu-pop-enter/leave-active` + scale(.97) | enter base/leave fast, ease-out | PluginActions.vue:257-274 |
| Host row menu | `menu-pop` | same as above | HostsPanel.vue:743 |
| RC device menu | `rc-device-menu-pop` + scale(.97) | enter base/leave fast | RemoteControlDeviceList.vue:438-453 |
| RC refresh spin | `rc-device-refresh-spin` | `700ms linear infinite` | RemoteControlDeviceList.vue:288-293 |
| Dock icon item | background/color/box-shadow | `var(--duration-base) var(--ease-out)` | DockIconPicker.vue:87-89 |
| Font chip reorder | transform | `var(--duration-fast) var(--ease-in-out)` | FontSettingsPage.vue:670 |
| Secondary picker chevron | transform (rotate 180) | `var(--duration-base) var(--ease-out)` | SecondaryModelPicker.vue:478-480 |
| Model row / search-clear / star | background/opacity/visibility | `var(--duration-fast) var(--ease-out)` | ModelPicker.vue:361, :305 |
| Plan-usage meter | width | `var(--duration-base) var(--ease-out)` | PlanUsageCard.vue:296 |
| Copy "copied" flashes | check icon + timeout | 1200–2000 ms | HostTestResult.vue:47-58; RemoteControlShare.vue:45-48; SettingsDialog.vue:452-461 |

## Appendix B — Complete user-facing keyboard shortcut list

Rebindable (SettingsDialog → Shortcuts → `SHORTCUT_ACTIONS`, defaults from `keymap.ts:24-48`) — see table in §2b. Plus:
- Webview/build (no desktop bridge) hides browser/shortcuts/remoteControl tabs and treats browser-reserved bindings as unmatched (`matchShortcutAction` skips `isBrowserReservedBinding` when no bridge — `useShortcuts.ts`).
- Non-rebindable / hardcoded: `ctrl+s`|`mod+s` save, `ctrl+enter`|`mod+enter` send, `mod+f` find (`keymap.ts:400-410`); `mod+w` allowed as closeSessionView via `RESERVED_EXEMPTIONS` (`keymap.ts:351-353`).
- Terminal chords passing to pty rules: `terminalPassesChordToPty` (`useShortcuts.ts`); mac copy `mod+k` handled by `isTerminalClearChord`; non-mac copy `ctrl+c` by `isTerminalCopyChord`.
- Every one of the 24 `SHORTCUT_ACTION_IDS` (`apps/desktop/src/shared/action-ids.ts:24-49`) is gated by the active agent profile allowlist/`requiresSession` where applicable; global dispatch in `App.vue:677`.

Global-shortcut (OS-level, via desktop bridge) actions: `summonApp` always; `captureScreenshot` only when `isScreenshotSupported()` — `useShortcuts.ts:110-115`; suspended during recording via `setGlobalShortcutSuspended` (`useShortcuts.ts:165+`), menu accelerators via `setMenuSuspended` (ShortcutsPanel.vue:94-100).
