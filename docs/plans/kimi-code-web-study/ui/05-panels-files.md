# 05 — Right-Hand Panel Framework & File Surfaces

Source root: `/mnt/sda3/work/projects.old/cli/kimi-code/`
All paths below are relative to that root. Package aliases: `@moonshot-ai/app-client` = `packages/app-client/src`, `@moonshot-ai/app-components` = `packages/app-components/src`, `@moonshot-ai/app-ui` = `packages/app-ui/src`, `@moonshot-ai/app-core` = `packages/app-core/src`.

Key geometry tokens live in `packages/app-ui/src/style.css`:
`--panel-tab-h: 28px` (:401), `--panel-tab-pad-x: 10px` (:398), `--panel-tab-max-w: 168px` (:399), `--panel-tab-x-size: 18px` (:400), `--panel-launcher-w: 288px` (:402), `--panel-default-w: 460px` (:406), `--panel-head-h: 48px` (App.vue:2995), `--panel-tab-selected-bg` (:185/:814), `--p-content-max: 760px` (:700).
Motion tokens: `--ease-out: cubic-bezier(.16,1,.3,1)` (:502), `--ease-in-out: cubic-bezier(.4,0,.2,1)` (:503), `--duration-fast: 120ms` (:504), `--duration-base: 160ms` (:505), `--duration-slow: 260ms` (:506), `--side-width-anim: width .28s cubic-bezier(.4,0,.2,1)` (:507). z-index: `--z-sticky:100`, `--z-dropdown:200`, `--z-max:9999` (:467–478). Hairline `--p-hairline: 0.5px` (:655; 1px on non-retina at :759).

---

## 1. Panel framework (`packages/app-client/src/panel/*` + composables)

### 1.1 `panelRegistry.ts` — tab types, policies, `keyOf`

- `PanelTabType` union (:5–16): `'file' | 'files' | 'diff' | 'turn-diff' | 'compaction' | 'agent' | 'btw' | 'term' | 'browser' | 'inspector' | 'context'`.
- `PanelTabPolicy = 'singleton' | 'keyed' | 'always'` (:18). `PanelTabDef` (:20–29): `type, policy, keyOf?, title(payload,t), icon, i18nKey, restorable, expandable?`.
- `PanelLauncherType = 'diff'|'browser'|'term'|'files'|'btw'|'inspector'` (:31); launcher order `['diff','browser','term','files','btw','inspector']` (:33).
- Payload interfaces: `DiffTabPayload{root?}` (:35), `FileTabPayload = FilePreviewRequest` (:39), `AgentTabPayload{sessionId,subagentId,shellTask?}` (:41), `TurnDiffTabPayload{turnId,daemonTurnId?,sessionId?,cwd?,change:TurnFileChange}` (:47), `CompactionTabPayload{turnId,text?}` (:55), `BtwTabPayload{parentId,agentId,seq}` (:60), `TermTabPayload{cwd?,ptyId?,title?,error?}` (:66), `BrowserTabController{run:{agentId,generation,turnId},profile?,description?}` (:73), `BrowserTabPayload{browserId,customTitle?,controlled?,title?,favicon?,loading?}` (:79).
- `baseName()` helper strips directory (:88–91).
- `panelRegistry` (:93–196), per type:
  - `diff` — policy `singleton`, title `t('panel.tabs.diff')`, icon `file-diff`, restorable (:94–101).
  - `file` — policy `keyed`, `keyOf = payload.path`, title `baseName(path)`, icon `file-text`, restorable (:102–110).
  - `files` — `singleton`, `t('panel.tabs.files')`, icon `folder-closed`, restorable (:111–118).
  - `agent` — `keyed`, `keyOf = payload.subagentId`, `t('panel.tabs.agent')`, icon `robot`, restorable (:119–127).
  - `turn-diff` — `singleton`, `t('panel.tabs.turnDiff')`, icon `file-edit`, restorable (:128–135).
  - `compaction` — `keyed`, `keyOf = payload.turnId`, `t('panel.tabs.compaction')`, icon `list`, restorable (:136–144).
  - `btw` — `always`, title `t('sideChat.title')` (seq===1) else `t('sideChat.title') + ' ' + seq`, icon `message`, i18nKey `sideChat.title`, restorable (:145–155).
  - `term` — `always`, title `payload.title ?? t('panel.tabs.term')`, icon `terminal`, restorable (:156–166).
  - `browser` — `always`, title `payload.customTitle || payload.title || t('panel.tabs.browser')`, icon `browser`, restorable (:167–178).
  - `inspector` — `singleton`, `t('panel.tabs.inspector')`, icon `microscope`, restorable (:179–186).
  - `context` — `singleton`, `t('inspector.title')`, icon `list-numbers`, restorable, **expandable: true** (:187–195).

Note: `expandable` is only set on `context`; all others imply expandable because `panelCanExpand` treats `expandable !== false` as true (usePanelTabs.ts:155).

### 1.2 `panelApi.ts` — the DI surface

`PanelApi` interface (:6–27): `openFile(req)`, `openAgent(id)`, `openContext?()`, `openTurnDiff(payload)`, `openCompaction?(target)`, `openDiff()`, `openBtw()`, `openTerm()`, `isVisible()`, `isExpanded()`, `activeTabType(): PanelTabType|null`, `activeTabPurePreview(): boolean`, `pfcHost(): HTMLElement|null`, `togglePanel()`. Injection key `panelApiKey = Symbol('panelApi')` (:29). Provided by the host app; `AgentDetailPanel.vue:37–46` re-provides a patched copy whose `openTurnDiff` forces `turnId: 'agent:'+member.id` and `openCompaction: undefined`.

### 1.3 `panelPersistence.ts` — snapshot store

- Storage prefix `PREFIX = 'kimi-web.panel-tabs.v1:'` (:17). Limits: `GLOBAL_STORAGE_LIMIT = 1 MiB` (:18), `SNAPSHOT_COUNT_LIMIT = 100` (:19), `INLINE_CONTENT_LIMIT = 64 KiB` (:117), `INLINE_SNAPSHOT_LIMIT = 256 KiB` (:118).
- `StoredPanelSnapshot` (:8–14): `workspaceId?, tabs, activeIndex, visible, expanded`. `PanelStorage` = subset of `Storage` (:16).
- Listener registries: `destroyedListeners` via `onPanelContextDestroyed` (:23); `btwDestroyedListeners` via `onPanelBtwDestroyed` (:28); `workspaceDestroyedListeners` via `onPanelWorkspaceDestroyed` (:78).
- `removeStoredBtwTab(storage, sessionId, agentId)` (:33–61): rewrites the snapshot dropping btw tabs matching agentId, remaps activeIndex, sets `visible = kept.length>0 && current.visible`, `expanded = visible && current.expanded`.
- `destroyPanelBtwTab` (:63–69) also fires listeners. `destroyPanelContext(key)` (:71–74) removes `PREFIX+key` and fires listeners.
- `panelContextsOfWorkspace` (:83–93) filters stored entries by `workspaceId`. `destroyPanelWorkspace(workspaceId)` (:95–99) destroys all context keys plus `__draft__:${workspaceId}`.
- `storedEntries(storage, except)` (:101–115): enumerates `PREFIX*` keys (skips `except`), records `{key,size,savedAt}`, sorted oldest-first.
- **Payload whitelisting** `payloadOf(type, value)` (:124–150): object-only; per type:
  - `diff`/`files`/`inspector`/`context` → `{}` (payload discarded).
  - `browser` → requires `browserId` matching `/^[A-Za-z0-9:_-]{1,128}$/`; keeps `title`/`customTitle` sliced to 512.
  - `file` → keeps `path` (string), optional `content` string, optional integer `line`.
  - `agent` → keeps `sessionId` + `subagentId` strings.
  - `btw` → `parentId`, `agentId` strings + safe-int `seq > 0`.
  - `compaction` → `turnId` + optional `text`.
  - `term` → only `title`, `cwd`.
  - `turn-diff` → `turnId` + `change{path,added,removed}` + optional `sessionId/cwd/daemonTurnId`.
- `defaultPanelStorage()` (:152–155) = `window.localStorage` or undefined.
- `readPanelSnapshot` (:157–175): parses, validates `tabs` array and boolean `visible`, re-runs `payloadOf` on each item (dropping invalid), maps stored activeIndex to surviving index, returns `{workspaceId?, tabs, activeIndex, visible, expanded: data.expanded===true}`.
- `withoutInlineContent(tab)` (:177–184) strips `file.content` / `compaction.text`.
- `writePanelSnapshot` (:186–228): no-op if `tabs.length===0 && !visible` (removes key). Applies inline budget: per tab, if string content length `> INLINE_CONTENT_LIMIT` or `> inlineBudget` it is stripped, else debited from `INLINE_SNAPSHOT_LIMIT`. Encodes with `savedAt: Date.now()`. If over global limit, strips all inline content; still over → removes the key. Evicts oldest entries (`storedEntries`) while total > global limit or `entries.length >= SNAPSHOT_COUNT_LIMIT`. `setItem` fallback loop evicts oldest and retries.

### 1.4 `panelCloseTargets.ts`

`PanelCloseAction = 'close'|'others'|'right'|'all'` (:1). `panelCloseTargets(tabs, action, id)` (:3–10): `'all'` → all tabs; else locate by id (return `[]` if missing); `'close'` → `[tab]`; `'right'` → slice after; `'others'` → filter out id.

### 1.5 `sideChatCloseGuard.ts`

`createSideChatCloseGuard({hasActivity, confirm, t})` (:12–43). Uses a `pending` latch. Filters candidate tabs to type `btw` with string `agentId` where `hasActivity(agentId)`; if none → resolves true. Otherwise confirm with title `sideChat.closeConfirmTitle`, message `closeConfirmMultipleMessage` (with `{count}`) or `closeConfirmMessage`, confirm `sideChat.closeConfirmAction`, cancel `common.cancel`, `variant: 'danger'`.

### 1.6 `draftContextKey.ts` & `index.ts`

`DRAFT_CONTEXT_KEY_PREFIX = '__draft__:'` (:1). `index.ts` re-exports panelApi, panelRegistry, draftContextKey, panelCloseTargets, sideChatCloseGuard (:1–5).

### 1.7 `usePanelTabs.ts` (1469 lines) — the panel state machine

Constants: `MAIN_AGENT_ID='main'` (:82), `PREVIEW_WIDTH_KEY='kimi-web.file-preview-width'` (:83), `PREVIEW_MIN=320` (:84), `MAX_PARKED_BROWSER_TABS=16` (:85). `panelDraftContextKey(workspaceId)` (:86).

Module-level: `activePanelSessionSnapshotDestroyer` (:88), `activePanelSessionForker` (:90); `forkPanelBrowserTabs(source,target,clone)` (:92), `destroyPanelSessionSnapshot(sessionId)` (:96).

`PanelTab` (:40–46): `{id,type,title,payload?,presentation?}`. `PanelTabPresentation` (:33): `{title?,icon?,favicon?,status?:{icon,label}}`. `PanelTabsClient` (:55–80) is the injected host contract (turns, activeAppTasks, session/workspace ids, auxiliaryConversations, file/media URL builders, `loadGitStatus`, `loadFileDiff`, `clearFileDiff`, `getDraftPromotion`, agent task APIs, side-chat open/close).

**Width / resize model** (:116–140): `previewAreaWidth = viewport - sideWidth`; `previewMax = panelMaxWidth(area, MIN, MIN)`; `clampPreviewWidth` rounds and clamps; `previewDefaultWidth = area/2`; `previewWidth` ref starts at MIN; `previewPanelWidth` clamped. `panelDragging` ref.

**Core state** (:142–149): `panelTabs` (shallowRef), `browserTabOpeners` map, `revealedTabId` (shallowRef), `activeTabId`, `panelVisible`, `panelExpanded`, `panelInteractionVersion`.
- `activeTab` computed (:151–153). `panelCanExpand` (:155): active tab exists and `panelRegistry[type].expandable !== false`. Watch collapses expanded if tab not expandable, `flush:'sync'` (:156–158).
- `LOCALIZED_TITLE_TYPES` set (:160–170) — titles re-localized on locale change (`agent,diff,files,turn-diff,compaction,btw,term,browser,inspector`) (:171–179).
- `nextTabId()` yields `panel-tab-<n>` (:181–185). `tabKey(tab)` uses policy `keyOf` (:187–190). `makeTab`/`createTab` (:192–205).

**Agent title/shell logic** (:207–237): `agentTaskOf`, `agentTaskDescriptionOf`; `tabTitle` special-cases `agent` to use tool metadata name or task description (:215–222). `isShellTab` from task kind bash or `shellTab` flag. `agentOutputStreamTarget` computed for the active agent tab when panel visible and shell task (:231–237). `releaseStreamedOutput`/watch (:241–263) subscribe/unsubscribe `watchTaskOutput`.

**Agent conversation sync** (:269–320): `shouldActivateConversation`, `resolveAgentTarget`, `syncAgentConversation()` activates/deactivates auxiliary conversation for the visible agent tab. Watch on `activeAppTasks` updates agent titles and re-syncs.

**`openTab(type,payload)`** (:322–346): singleton → find first of type; keyed+payload → find matching key. If found and payload differs, refresh title+payload in place; else `createTab`. Then `activateTab`. Returns tab.
**`activateTab(id)`** (:348–354): sets activeTabId, `panelVisible=true`, bump interaction, sync agent conversation.
**`moveTabAfter(id, afterId)`** (:356–364). **`renameBrowserTab`** (:366–373) trims to 512, recomputes title. **`updateBrowserTabTitle`** (:375–385), **`updateBrowserTabLoading`** (:387–394), **`updateBrowserTabFavicon`** (:396–403). **`addTabInBackground`** (:405–412) creates tab; if none active, sets active but `panelVisible=false`.

**Browser-tab multi-session management** (:414–563): `sessionBrowserTabs`, `updateSessionBrowserTabs`, `openedTabIndex` (chooses insertion after opener + its clustered children), `addSessionBrowserTab` (opens in active context via `addTabInBackground` then splices at opener index and sets `revealedTabId`; parked sessions go into `snapshotBySession`), `closeSessionBrowserTab` (honours `expectedLeaseId`), `controlBrowserTab` (assigns `randomUUID()` lease; marks suspended browser unsuspended), `releaseBrowserTab`, `releaseBrowserRun`, `releaseBrowserMainControl`, `browserTabOwner`, `isBrowserSessionControlled`, `controlledBrowserSessions`, `syncBrowserControls` (releases control when turn ended).

**`closeTab(id, options)`** (:565–588): btw → `client.closeSideChat(agentId,parentId)` unless `skipSideChatClose`; diff → resetDiffState + `clearFileDiff`. Splice; if closed was active pick `min(index, len-1)`; if last tab and not `keepVisible` → hide+unexpand; bump; `onTabRemoved`; sync.
**`cycleTab(direction)`** (:590–596): requires visible and ≥2 tabs, wraps modulo. **`moveTab(id,index)`** (:598–603) uses `reorderedPanelTabs`. **`closeOtherTabs`** (:605–607), **`closeTabsToRight`** (:609–611), **`closeAllTabs`** (:613–615).
**`hidePanel()`** (:617–624), **`showPanel()`** (:626–630), **`toggleExpanded()`** (:632–637; also forces visible), **`leaveChatView`** (:639–642), **`bumpInteractionVersion`** (:644–646).

**Compaction** (:648–657): `compactionPanelTextOf(turnId)` finds turn or tab payload text; `openCompactionPanel(target)` opens with text.

**Agent panel projections** (:659–829): `agentConversationStateOf`, `agentToolMetadata(agentId)` parse `tool.arg` JSON for description/subagent_type/prompt/model/thinking (:667–695), `subagentPanelPrompt` (:697–705), `agentPanelMemberOf` (:707–784) builds an `AgentMember` (bash vs subagent, phases working/cancelled/failed/queued/completed, streamed output), `agentPanelTurnsOf` uses a weak-mapped `createConversationProjector` (:786–801), plus `agentPanelLoadingOf/LoadErrorOf/LoadingMoreOf/LoadMoreErrorOf/HasMoreOf/RunningOf`, `loadOlderAgentMessages`, `openAgentPanel` (:823–829).

**Diff** (:831–870): `detailDiffMode` (`'list'|'detail'`), `detailDiffPath`; `diffStatusTarget` computed + watch loads git status (with/without root); `resetDiffState`, `openDiffDetail(root?)`, `closeDiffDetail`, `selectDiffFile(path, root?)` (sets detail mode + loads file diff).
**`openTurnDiff(target)`** (:872–909): if the active turn-diff tab matches session+turn+path, closes it (toggle); else opens. **`openFilePreview`** (:911–913), **`openFilesPanel`** (:915–917).
**`openSideChatTab(prompt?)`** (:919–963): records interaction/workspace at call; `present()` opens or backgrounds depending on interaction version; boots a session if none.
**`snapshotBtwFor`** (:965–980). Snapshot infra: `PanelSnapshot` (:982–988), `snapshotBySession` (shallowReactive), `destroyedContexts`, `snapshotOrder`, `suspendedBrowsers`, `destroyedBeforeLoad` (:990–994); `touchSnapshot` (:996–1000); `discardSnapshot` (:1002–1009); `trimParkedBrowserTabs` (:1011–1044) caps parked browser tabs at 16 (suspend hook or remove); `destroySessionSnapshot`/`forkBrowserTabs` module registration (:1046–1094).
**`captureSnapshot`** (:1096–1117), **`hydrateStoredSnapshot`** (:1119–1127; restores side-chat targets), **`withNativeBrowserTabs`** (:1131–1154), **`restoreSnapshot`** (:1156–1202) — dedups by key, filters dead btw, reattaches ids/presentation, restores active/visible/expanded.

**Context switching** (:1204–1254): `panelContextKey` = activeSessionId or `__draft__:workspaceId`. Watch captures old snapshot (or promotes draft) and restores new; drops non-restorable tabs; resets diff; clears destroyed flag.
**Browser persistence load** (:1256–1290): `persistenceLoaded`, `browserPersistenceReady` merges native browser tabs, marks them suspended. **Save watcher** (:1292–1312, `flush:'post'`) serializes all snapshots to `browserPersistence.save`. **`destroyContext(key)`** (:1314–1330) drops tabs, storage, resets panel. Listeners for context/btw/workspace destruction (:1331–1376). Restore + `saveCurrent` + `pagehide`/`onScopeDispose` (:1377–1387). `updateTabPresentation` (:1389–1391), `updateTabPayload` (:1393–1395).

Returns (:1397–1468) — a large object: `browserPersistenceReady, PREVIEW_WIDTH_KEY, PREVIEW_MIN, previewDefaultWidth, previewMax, previewWidth, previewPanelWidth, panelDragging, panelTabs, activeTabId, activeTab, panelVisible, panelExpanded, panelCanExpand, panelInteractionVersion(readonly), revealedTabId(readonly), openTab, closeTab, updateTabPayload, updateTabPresentation, closeOtherTabs, moveTab, cycleTab, closeTabsToRight, closeAllTabs, activateTab, updateBrowserTabTitle, renameBrowserTab, moveTabAfter, updateBrowserTabFavicon, updateBrowserTabLoading, sessionBrowserTabs, browserTabOwner, addSessionBrowserTab, isSessionDestroyed, closeSessionBrowserTab, syncBrowserControls, controlledBrowserSessions, isBrowserSessionControlled, controlBrowserTab, releaseBrowserTab, releaseBrowserRun, releaseBrowserMainControl, addTabInBackground, hidePanel, showPanel, toggleExpanded, compactionPanelTextOf, openCompactionPanel, agentPanel*Of, loadOlderAgentMessages, openAgentPanel, detailDiffMode, detailDiffPath, openDiffDetail, closeDiffDetail, selectDiffFile, openTurnDiff, openFilePreview, openFilesPanel, openSideChatTab, leaveChatView, bumpInteractionVersion`.

### 1.8 `usePanelSlide.ts` — width slide animation driver

`usePanelSlide({visible, enabled, element, onGeometryChange?, context?})` (:3–87). Returns `{contentVisible, sliding, onTransitionEnd}`.
- `contentVisible` mirrors visible except during slide (:10). `sliding` ref.
- `finish()` (:34–41): clears frame/timer, `sliding=false`, `contentVisible=visible`, nextTick geometry callback.
- `switching` guard from `context` watch (sync) cancels slide when context changes (:43–52) — prevents animating a panel that switched session.
- Main watch (:54–73): if switching, disabled, previously-disabled, unchanged, or no element → `finish()`. Otherwise set `sliding=true`, `contentVisible=true`, nextTick, read computed `transitionDuration` from element's style, parse to ms (suffix `ms` → ×1 else ×1000), if ≤1ms finish immediately; else `trackGeometry` + `setTimeout(finish, ms+50)`.
- `trackGeometry` (:24–32) loops rAF calling `onGeometryChange` while revision matches.
- `onTransitionEnd` (:75–77): finishes only when target is the element and `propertyName === 'width'`.

### 1.9 `usePanelTabDrag.ts` + `lib/panelTabDrag.ts` — tab drag mechanics

`usePanelTabDrag` (:11–248) returns `{draggingId, indicatorLeft, preview, styleFor, onPointerDown, consumeClick}`.
- Builds `slots` from DOM `[data-panel-tab-id]` on `begin` (:197–200), pointer captured; `grabOffset`/`grabY` recorded (:209). `gap` from computed `columnGap`.
- `updatePreview` (:44–70): computes bar-relative point; `inside = withinBar(rect)` (tolerance = half bar height, :72–75). Calls `external.hover` for cross-panel drop (e.g. move term tab to bottom). Outside/external → reset translate, show ghost at pointer (`showGhost`, :77–107 clones the tab, strips ids, fixed-positioned, `zIndex: var(--z-max)`, `pointer-events:none`, translated via `translate3d`). Inside → clamp `translateX` within neighbours, compute `dropIndex` via `panelTabDropIndex`, `indicatorLeft` via `panelTabSlotStart`.
- `updateFrame` (:119–134): edge auto-scroll using `panelTabScrollSpeed` (max ±720 px/s, 48px edge zones), elapsed clamped to 32ms.
- `styleFor(id)` (:136–147): width/min/max pinned to slot size, `translate3d` offset; dragged tab gets preview offset + `opacity: var(--opacity-hint)` when ghost shown.
- `end(dropped,point)` (:166–190): commits external drop or reorders via `move`; then `settleDraggedElement` animates the tab back (uses `--duration-fast` / `--ease-in-out`, skipped under `prefers-reduced-motion`).
- `onPointerDown` (:231–237) cancels any running settle. Watches cancel drag on tab-id-list change or `enabled` false (:244–245).
- `usePointerDragSession.ts` (:24–147): threshold 4px (:26), ignores touch unless `allowTouch`, requires primary button; `settleDraggedElement` (:135–147) uses Web Animations API.

`lib/panelTabDrag.ts` pure helpers: `panelTabDropIndex` (:7–15, first slot whose midpoint is right of pointer), `panelTabInsertLeft` (:17–22), `reorderedPanelTabs` (:24–33), `panelTabSlotStart` (:35–40), `panelTabPreviewOffset` (:42–46, shifts intervening tabs by ±(draggedSize+gap)), `panelTabScrollSpeed` (:48–57).

---

## 2. `PanelTabs.vue` (desktop, `apps/desktop/src/renderer/components/panel/PanelTabs.vue`, 665 lines) — right-panel chrome

Props (:37–49): `panel` (usePanelTabs return), `sidebarCollapsed`, `filePreview`, `openFile?`, `onOpenMedia`, `onOpenBtw`, `onOpenTerm`, `canOpenTerm`, `canOpenBrowser`, `browserOccluded`, `onQuoteAction`. Emits (:50–52): `openBrowserSettings: [section]`.

- `slideEnabled = !isMobile && !panelExpanded && !panelDragging` (:59). Two `usePanelSlide` instances: main (`rootEl`, context = activeSessionId??activeWorkspaceId) (:60–66) and `sidebarSliding` for sidebar collapse (:67–72).
- `presentedTabs` (:75–83): filters out `browser`/`term` when no desktop bridge (web build); for `term` tabs, substitutes title from the terminal store's `binary ?? shell ?? payload.title`.
- `moveTerminalToBottom(tabId,index)` (:85–89): moves a term tab into the native bottom terminal panel, then `closeTab(keepVisible)`.
- Close guards: `approveClose = createTerminalCloseGuard` (:90), `approveSideChatClose = createSideChatCloseGuard` (:91–98; `hasActivity` checks sideChatRunning/Sending/turns>0).
- `requestClose(action,id)` (:99–115): computes targets, runs terminal guard then side-chat guard with session/workspace re-checks between awaits, then closes each surviving tab and focuses after close.
- File staleness: `useFileStaleness` (:117); `previewTracker` (:119–138) and `diffTracker` (:140–155) mark loaded against markers on seq changes.
- `adapterCtx` (:157–165) feeds `panelTabProps`.
- `activeBinding` (:167–186): null unless `contentVisible`; null for term/browser; maps via `panelComponents[type]`; key for turn-diff is compound `id:turnId:change.path`; `cached` true only for `agent` tabs (KeepAlive).
- `termBindings` (:188–195), `browserBindings` (:197–204); `browserStates` map (:205–212) pruned to live tab ids.
- Rename dialog overlay `registerBrowserOverlayDialog({id:'browser.tab.rename',...})` (:213–223).
- `browserPanelRefs` map + `setBrowserPanelRef` (:224–229), `browserActive(tabId)` = contentVisible && active (:230–232).
- `openBrowserUrl(url)` opens a browser tab then `navigateTo` (:234–240). `focusPanelTab` focuses `.ptb-tab-main[data-tab-id=...]` (:242–246).
- `runBrowserTabAction(tabId, action)` (:252–311): `new-right` (open + `moveTabAfter` + `focusAddress`), `duplicate` (native bridge clone with session/interaction re-checks + `clonedBrowserTabPayload`), `rename` (overlay dialog), `copy-url/open-external/mute/unmute` (bridge `browserTabCommand`), `fork` (activate + `client.forkSession`), `reload`, `close` (closeTab), else close-others/right via `requestClose` + refocus.
- Watches: reload file preview for active `file` tab (:313–323); auto-close `inspector` tab when trace disabled (:325–331).
- `onAddTab(type)` (:333–394): for `browser` opens+focus; else dispatches (diff → `openDiffDetail`, files → `openFilesPanel`, inspector → `openTab`, term → `onOpenTerm`, else `onOpenBtw`); installs a one-shot user-action disarm (pointerdown/keydown/blur/visibilitychange capture) and, if unchanged and launcher had focus, focuses the new tab or side-chat input.
- `browserShortcut(action)` (:408–418): `new-tab`/`reload`/`focus-address` gated on `canOpenBrowser` & not mobile.
- `defineExpose({focusSideChatInput, openBrowserUrl, browserShortcut, requestClose, openLauncherTab, rootEl, pfcHostEl})` (:421).
- `pfcHostH` measured by `ResizeObserver` on `pfcHostEl` (:420–435) and exposed as `--pfc-host-h` on `.pt-shell` (:482).
- `setPreviewWidth` writes `--preview-w` on root/shell (:440–455), with immediate watcher.

Template (:458–562): `<aside class="global-preview" :class="{open,mobile,expanded,sliding,'sidebar-sliding'}" @transitionend=onTransitionEnd role=complementary :aria-label=t('layout.detailPanelAria') :aria-hidden :inert>`. `<ResizeHandle v-if="visible && !mobile && !expanded" class="panel-resize" :storage-key=PREVIEW_WIDTH_KEY :default-width=previewDefaultWidth :min=PREVIEW_MIN :max=previewMax reverse :aria-label=t('layout.resizePreviewAria') :apply-live=applyPreviewWidthLive @update:width @update:dragging>` (:469–481). `.pt-shell` hosts `PanelTabBar` (:483–508) with all capability flags and every handler (`@activate @move @move-to-bottom @close @close-others @close-to-right @close-all @add @browser-tab-action @toggle-expanded @hide`). `.pt-body` contains `PanelBrowserTab` v-for (v-show active) (:510–523), `PanelTermTab` v-for (:524–532), a `KeepAlive :max="6"` for the cached (`agent`) active component (:533–541), the uncached active component (:542–548), and `PanelLauncher` when no active binding and no tabs (:549–557). Empty `.pfc-host` div (:559) is the slot for the focus-composer.

Styles (:564–665): `@property --preview-w` (length, non-inheriting, initial 0) (:565–569). `.global-preview` grid-column 4, grid-row 1/-1, width 0 (:571–581). `.sliding` → `transition: width var(--duration-slow) var(--ease-in-out)` (:582–584). `.sidebar-sliding` (and its `.pt-shell`) → `transition: var(--side-width-anim)` (:585–588). `.open` → width `var(--preview-w)` (:589–591). `.open:not(.mobile):not(.expanded)` overflow visible (:592). `.expanded` → width auto (:595–597). `.mobile` fixed inset 0, z-sticky, no transition, top border (:598–608). `.pfc-host` absolute bottom, `z-index: var(--z-sticky)`, max-width `--p-content-max`, centered (:646–660).

---

## 3. `PanelTabBar.vue` (desktop, 802 lines) — tab strip

Props (:17–31): `tabs, activeTabId, revealedTabId?, expanded, visible, canExpand, canOpenDiff, canOpenFiles, canOpenTerm, canOpenBrowser, canForkBrowser, browserStates, canOpenBtw`. Emits (:33–48): `activate[id]`, `move[id,index]`, `moveToBottom[id,index]`, `close[id]`, `add[type]`, `browserTabAction[tabId,action]`, `closeOthers[id]`, `closeToRight[id]`, `closeAll[]`, `toggleExpanded[]`, `hide[]`.

- `pendingBrowserIds` from `browserApprovalBrowserIds` (:53); `awaitsPermission(tab)` (:55–57); `iconOf` from registry (:59–61); `controlStatus`, `tabTooltipText`, `controlLabel` (browser.controlPaused/controlUnknown/controlledTab) (:63–75); `browserLoading`, `faviconOf`, `brokenFaviconUrls` set + load/error handlers (:77–111).
- Drop-target: `useTabBarDropTarget(rightPanelDropTargets, rootEl, tabsEl, () => visible)` → `externalDropLeft` (:115). `isMovableTerminal(id)` (:117–122).
- `usePanelTabDrag` (:123–134) with external move-to-bottom for term tabs; `activateFromClick` consumes click from drag (:135–137). Watch activeTabId scrolls the active tab into view (:138–146).
- `tabEls` map / `setTabRef` (:148–157). `enteringTabIds` set for reveal animation + `onTabAnimationEnd` (:159–174).
- `onTabKeydown` (:176–207): Alt+Left/Right reorders and refocuses; `ContextMenu`/Shift+F10 opens the tab context menu at the tab's rect; Arrow/Home/End moves focus and activates.
- Context menu: `usePanelTabContextMenu({id:'panel-tabs.context', items: panelTabContextItems(...), select, trigger})` (:209–218). `selectContextAction` (:220–228) handles `move` (to bottom), `close*`, then `focusAfterTabClose`. `openContextMenu` (:229–233) routes browser tabs to the overlay menu. `closeContextMenu` (:234–236); closes on list change (:237).
- Add menu: fallback `addOpen`, `addBtnRef`, `addMenuRef` (:239–241). Overlay registration `registerBrowserOverlayMenu({id:'panel-tabs.add', width:220, placement:'bottom-end', offset:4, items: addItems, onSelect: pickAdd})` (:243–262). `addOpen` prefers overlay (:263–265).
- Browser context overlay menu `{id:'panel-tabs.browser-context', width:280, placement:'bottom-start'}` driving `browserTabMenuItems` (:267–287). `openBrowserTabMenu(tab, point, initialFocus)` (:289–307); `onTabContextMenu` (:309–314).
- Outside-click / Escape handlers for the fallback menu (:316–327). `openAddMenu`/`openAddMenuFromKeyboard`/`toggleAddMenu`/`closeAddMenu` (:329–371). `onMenuKeydown`/`onMenuFocusLeave` (:373–391). Watches close menus on hidden/inactive (:393–409). Unmount removes listeners (:411–414). `pickAdd` refocuses (:416–419); `onCloseTab` (:421–424); `onHide` focuses the closed-panel toggle (:426–429).
- `openSingletonTypes` (:431–433); `addItems = panelLauncherItems(...)` (:435–446); `addMenuItems` filters out already-open singletons (:447–449).

Template (:452–579): `.panel-tab-bar.is-drop-target` toggled by external drop. `PanelContextMenu`. `.ptb-tabs role=tablist` with two `.ptb-drop-indicator` spans (internal drag + external). Each `.ptb-tab` (:458–522) carries classes `on / awaiting-permission / is-dragging / is-entering`, `data-panel-tab-id`, `:style=drag.styleFor`, `@contextmenu`, `@animationend`. Inside `Tooltip` + `<button class="ptb-tab-main" role=tab :aria-selected :aria-busy :tabindex :aria-label ... @click=activateFromClick @pointerdown=drag.onPointerDown @dragstart.prevent @contextmenu=onTabContextMenu @keydown=onTabKeydown aria-keyshortcuts="Alt+ArrowLeft Alt+ArrowRight">`. Browser tabs render Spinner when loading, else Favicon, else icon, plus title, permission dot (`alert-triangle` inside `Tooltip`), and control dot (`pause`/`help-circle`/`robot`). Non-browser tabs use `PanelTabLabel`. The `.ptb-x` close button (:513–521, `aria-label=t('panel.closeTab')`). `.ptb-drag-fill` spacer. `.ptb-tail` (:525–558): add `IconButton` (`plus`, `t('panel.newTab')`, `aria-haspopup=menu`, ArrowDown/Up to open at first item), expand toggle (`expand`/`collapse`, `t('panel.expand'|'panel.collapse')` shown when `canExpand && tabs.length>0`), hide button (`t('panel.hide')`, icon `panel-collapse-right` or `close` on mobile). Fallback `Menu` with `MenuItem`s + `Kbd` shortcuts (:559–577).

Styles (:581–802): `.panel-tab-bar` height `--panel-head-h`, flex, gap `--space-05`, padding `0 var(--space-4) 0 var(--space-2)`, bottom hairline border (:589–598). `.is-drop-target` → `background: var(--color-hover)` (:599–601). `.ptb-tabs` row with gap `--space-05`, padding-inline `--browser-permission-glow-gutter`, hidden scrollbar (:602–618). `.ptb-tab` (:624–638) height `--panel-tab-h`, radius `--radius-md`, `transition: background var(--duration-fast) var(--ease-out)`; hover → `--color-selected`. `.ptb-tab.is-entering` → `animation: ptb-tab-enter var(--duration-base) var(--ease-out)` (:643–645). Keyframe `ptb-tab-enter` from `{opacity:0; transform:translateY(var(--space-1))}` to `{opacity:1; transform:none}` (:646–649). `.ptb-tab.on` → `--panel-tab-selected-bg`, `--color-text`; active main font-weight `--weight-medium` (:650–653, 675–677). `.ptb-tab.awaiting-permission::before` breathing ring `animation: browser-permission-breathe var(--browser-permission-breathe-duration) var(--ease-in-out) infinite` (:654–662); keyframe `browser-permission-breathe` toggles `--browser-permission-glow-rest`↔`--browser-permission-glow-peak` (:668–671); disabled under `prefers-reduced-motion` (:672–674). `--browser-permission-breathe-duration: 2.8s` (style.css:265). `.ptb-favicon` 16px. `.ptb-tabs.is-reordering .ptb-tab` → `transition: transform var(--duration-fast) var(--ease-in-out), background ... var(--ease-out)`; `.is-dragging` → z-dropdown, `--color-selected-hover`, no transition (:708–715). `.ptb-drop-indicator` (:716–727): 2px wide, height `--panel-tab-h`, rounded, `transition: left var(--duration-fast) var(--ease-in-out)`. `.ptb-tab.is-drag-ghost` (:731–735). `.ptb-tab-main:focus-visible` focus ring (:739–743). `.ptb-x` (:744–765) 18px square, hover `--color-well`. `.panel-add-menu` absolute `top: calc(--panel-head-h - --space-1-5)` right `--space-4` (:773–781). Touch-target expansions under `@media (hover: none), (max-width:640px)` (:786–801).

---

## 4. `PanelLauncher.vue` + `lib/panelLauncher.ts` — empty-state quick-open

`PanelLauncher.vue` (:1–71): props `canOpenDiff/Files/Term/Browser/Btw`; emit `open[type]`. Renders `role=group :aria-label=t('panel.launcherAria')` with `MenuItem` per `panelLauncherItems`, `:size="isMobile?'lg':'md'"`, `@click=emit('open')`, `Icon` + label + `Kbd`. Styles: `.pl` centered column, gap `--space-3`, width `min(--panel-launcher-w, 100%)` (:56–69).

`lib/panelLauncher.ts`: `panelLauncherShortcutKeys(type)` (:8–23) — diff `resolvedBindingKeys('openDiffTab')`, browser `['mod','t']`, term `resolvedBindingKeys('toggleTerminal')`, btw `resolvedBindingKeys('toggleSideChat')`, files `resolvedBindingKeys('toggleFilesPanel')`, inspector `[]`. `panelLauncherItems(canOpen,t)` (:33–49): filters out browser/term without desktop bridge and inspector unless trace enabled; maps to `{type, icon, label: t(registry.i18nKey), keys: desktop?shortcutKeys:[], disabled: type!=='inspector' && !canOpen[type]}`.

---

## 5. `panelComponents.ts` / `panelAdapters.ts` — type→component map

`panelComponents.ts` (:15–25): `file→FilePreviewPanel`, `files→FilesPanel`, `diff→DiffView`, `turn-diff→TurnDiffPanel`, `compaction→ThinkingPanel`, `agent→AgentPanel`, `btw→SideChatPanel`, `inspector→InspectorPane`, `context→ContextPanel`.

`panelAdapters.ts` `panelTabProps(tab, ctx)` (:62–240) builds props per type:
- `file` (:81–135): builds `preview` (file/loading/error/line/downloadUrl/mediaUrl/displayPath/closable/externalActions/assumed/stale/refreshing + open/close/openExternal/reveal/refresh handlers) and `tree` (available/sessionId/roots/root/cwd/selectedPath/onSelectRoot/onSelectFile; select reuses an existing file tab matching the normalized tree path).
- `files` → `{}` (:136–137).
- `diff` (:138–179): mode/changes/gitInfo/roots/fileDiff/fullTexts/emptyFile/selectedDiffPath/loading/stale/refreshing/cwd + onSelectRoot/onOpen/onOpenFile/onBack/onRefresh.
- `turn-diff` (:180–189): change/daemonTurnId/sessionId/cwd/onOpenFile.
- `compaction` (:190–194): `{text}`.
- `agent` (:195–211): member/turns/running/loading/loadError/hasMore/loadingMore/loadMoreError/cwd/onClose/onLoadOlderMessages/onOpenMedia.
- `btw` (:212–232): turns/running/sending/turnFailed/turnError/agentId/cwd/onSend (gated by `useWorkspaceTrust().gateSubmitForTrust()`)/onInterrupt/onOpenMedia.
- `inspector` → `{}` (:233–234). `context` → `{sessionId}` (:235–236).
- `toTreePath` normalizes case on Windows and relativizes to cwd (:69–78).

---

## 6. File tree

### 6.1 `FileTree.vue` (`packages/app-components/src/FileTree.vue`, 392 lines)

Props (:15–26): `childrenOf(path)`, `loadingOf`, `failedOf`, `expanded: Record<string,boolean>`, `selectedPath: string|null`, `cwd?`, `rootPath='.'`. Emits (:28–32): `toggle[path]`, `select[path]`, `retry[path]`.

- `flatRows` computed (:45–67): recursive flatten; pushes error rows (`error:<path>`) for failed non-root dirs, `empty:<path>` for empty dirs, `entry:<path>` per entry, descending into expanded directories.
- `treeRowStyle(depth)` (:69–74): paddingLeft `calc(var(--tree-base-indent) + depth * var(--tree-indent-step))` + `--tree-depth`.
- `onRowClick` toggles dirs / selects files (:76–79). `isSelected` case-insensitive on Windows (:81–87). `onRowKeydown` Enter/Space (:89–93). `onRetry` (:95–97).
- Context menu: `useAnchoredMenu`, `showAnchored(event,'right')` (:99–126). Actions: `addRowToChat` (injects `InsertPathMentionKey`, kind folder/file) (:109–116), `copyRowPath` (clipboard + `copied` flag with 1400 ms timer + warning on fail) (:134–152), `revealRow` (injects `RevealInFolderKey`, warning on fail) (:154–160).

Template: `.file-tree @contextmenu=openFileContextMenu`. `<TransitionGroup name="tree-collapse" tag="ul">` rows (:167–216). Row content: loading Spinner, else chevron (`chevron-down`/`chevron-right`), else `fileTypeIcon`; name span; symlink icon (`folder-symlink`/`file-symlink` with localized label); `.tree-more` `IconButton` (dots-horizontal, `t('filePreview.moreActions')`) that appears on hover/focus. Error row → `t('fileTree.loadError')` + retry `Button`. Empty row → `t('fileTree.emptyDir')`. Teleported `Menu` with items: Add to chat (`at`), Copy path/Copied (`copy`/`check`), Reveal (`folder`).

Data attributes on rows (:178–180): `data-file-path`, `data-file-kind="folder|file"`, `data-file-symlink`.

Styles: `.tree-list` padding `--space-1` (:250–254). `.tree-node { interpolate-size: allow-keywords }` for animated height (:256–259). `tree-collapse-enter/leave-active` → `transition: block-size var(--duration-base) var(--ease-out), opacity var(--duration-fast) var(--ease-out), transform var(--duration-base) var(--ease-out)` (:261–267); enter-from/leave-to `{block-size:0; opacity:0; transform:translateY(-3px)}` (:269–274). `.tree-row` height `--file-tree-row-h`, radius `--file-tree-row-radius` (:283–299). Indent guides drawn via `::before` repeating-linear-gradient (:301–314). Hover `--color-hover`; selected `--color-selected`; focus-visible 2px accent outline (:316–328). `.tree-more` opacity 0 → 1 on hover/focus-within (:352–360). Error/empty styling (:362–383).

### 6.2 `FileTreeSidebar.vue` (286 lines)

Props (:14–20): `sessionId:string|null, workspaceId?, cwd, root?, selectedPath`. Emits `select[path]`.

- Tree base computed from root vs cwd (:30–34); `treeKey` = sessionId or `workspace:<cwd>`; `workspaceScope` (:35–37); `treeState` from `filesStore().fileTreeBySession[treeKey]` (:38); `expanded` maps prefixed paths when base ≠ '.' (:39–48); `anyLoading`, `rootFailed` (:49–50).
- Path helpers `toStorePath`, `childrenOf`, `loadingOf`, `failedOf` (:52–66).
- `ensureRoot` (:68–73), `refresh` (:75–85), `retryRoot` (:87–89), `onToggle`/`onRetry`/`onSelect` (:91–101).
- Search: `query`/`debouncedQuery` with 300 ms debounce (:103–117); `watch(debouncedQuery)` runs `store.searchFiles(value,{root})`, filters out directories, seq-guarded (:119–133). `pickResult` clears query + selects (:139–142). Watch resets search on key/base change and ensures root, immediate (:144–154).

Template (:162–213): `.fts-head` with `Input` (`t('fileTree.searchPlaceholder')`) + refresh `IconButton` (`t('fileTree.refresh')`, icon spins via `fts-spinning` while `anyLoading`). Error banner with retry. `ScrollArea.fts-body`: `FileTree` when not searching; else a result list of `MenuItem`s with `fileTypeIcon`, name, dir; spinner hint while searching; `noResults` otherwise.

Styles (:215–286): `.fts-spinning` `animation: fts-spin 0.7s linear infinite` (:277–285). Row/gap tokens as elsewhere.

### 6.3 `FileTreeSidebarFrame.vue` (84 lines)

Props `position='right'`. `TREE_WIDTH_KEY='kimi-web.file-tree-width'` (:11). Reads `--file-tree-panel-w`(224)/`min`(160)/`max`(400) from CSS (:13–21). Renders `<aside class="fts-frame fts-frame--{position}" :style=width>` with `ResizeHandle` (`reverse: position==='right'`, `aria-label=t('fileTree.resize')`), slot body. Left/right border per position (:54–60); resize handle positioned on the inner edge (:62–74).

### 6.4 `FileTreeRootSelect.vue` (155 lines)

Props `roots`, `root`. Emits `select[root]`. `useAnchoredMenu`; trigger is a button (`files-root-select`) showing folder icon + `basename(root)` + chevron, `aria-label=t('fileTree.switchRoot')`, `aria-expanded`, `aria-haspopup=menu`. `Tooltip :text=root`. `Transition name="menu-pop"` menu of `role=menuitemradio` items with `aria-checked` and check icon for current. `menu-pop` transition: enter `opacity+transform var(--duration-base) var(--ease-out)`, leave `var(--duration-fast)`, from `{opacity:0; transform:scale(.97) translateY(var(--menu-pop-shift,-2px))}` (:138–153).

### 6.5 `FileTreePositionMenu.vue` (88 lines)

Settings `IconButton` (`t('fileTree.settings')`, `aria-haspopup=menu`), `useAnchoredMenu`. Menu with header `t('fileTree.positionTitle')` and two `menuitemradio` items Left/Right, check icon when active. `useFileTreePosition` for state. Same `menu-pop` transition.

### 6.6 `composables/useFileTreePosition.ts`

`FileTreePosition='left'|'right'`. `TREE_POSITION_KEY='kimi-web.file-tree-position'` (:6). Module-level ref seeded from storage (:8–10); `setPosition` persists. Returns `{position, setPosition}`.

### 6.7 `fileTypeIcon.ts` (`packages/app-core/src/lib/fileTypeIcon.ts`)

`EXTENSION_ICONS` big map ext→`ft-*` icon (:2–114), `SPECIAL_FILENAMES` (:116–129), `PREFIX_ICONS` ordered prefixes (:131–146). `fileTypeIcon(name)` (:148–159): basename lowercased, special filename → icon, prefix match → icon, else extension lookup, default `ft-file`.

### 6.8 `FilesPanel.vue` (278 lines)

Props none; injects client. Derives `sessionId`, `workspace`, `cwd`, `registeredWorkspaceId`, `fileTreeKey` (`sessionId` | `workspace:<id|cwd>`), `workspaceName` (:20–37). `treeRoots` = [workspace.root, ...additionalDirs]; `treeRoot` via `resolveFileTreeRoot`; `pickTreeRoot` via `selectFileTreeRoot` (:39–50). Tree open persisted as `kimi-web.file-tree-open` ('1'/'0') (:52–56). `treePosition` from `useFileTreePosition` (:58). `previewClient` adapts read/download/reveal for session vs host (:60–72). `useFilePreview` destructured (:74–92). Staleness tracker `files-panel-preview` (:94–107). `restorePreview(key)` reopens a saved preview target on mount (:109–117). Watches reset preview on key/root change (:119–126) and persist target (`setFilePreviewTarget`) (:128–131). `onSelectFile`/`onOpenFile` (:133–139).

Template (:142–244): `.files-panel` with `container-type: inline-size`. If no key → `EmptyState` (`fileTree.noSession`). Else `PanelHeader` when no preview (title=workspaceName, tooltip=cwd) with tree toggle `IconButton` (`folder-tree`, `t('fileTree.treeShow'|'treeHide')`, `pressed`) and `FileTreePositionMenu`; body shows `EmptyState` (`fileTree.emptyTitle`/`emptyHint`, folder-tree icon) plus a `FileTreeSidebarFrame` (with root select when >1 root and `FileTreeSidebar`). When a preview target exists → `FilePreview` with all bindings and `#sidebar` slot containing the frame/root-select/sidebar.

Styles: `panel-file-head.css` shared (:246). `.files-panel-aside-left { order: -1 }` for left position (:269–271).

### 6.9 Staleness — `composables/useFileStaleness.ts` + `lib/fileStaleness.ts`

`fileStaleness.ts`: `EDIT_KINDS = {edit,multi_edit,write}` (:7). `completedEditToolIds`/`runningEditToolIds` (:9–27). `toolPathKeys` normalizes and adds cwd-joined absolute key (:29–34). `turnFileEditCounts` (:36–53), `editedFileCount` (:55–68), `editedFileMarkers(turns,cwd,isHistoryTool?)` → map pathKey→`"${turnId}:${count}"` (:70–87), `isStaleSince` (:89–95).

`useFileStaleness.ts`: module-level `historyToolKeys`, `seenRunningToolIds`, `latestMarkers`, `savedSnapshots`, `lastSessionId` (:12–16). `syncSession` resets on session change (:22–34). `isLiveBaselineTurn` uses session start time (:36–39). Watches mark history tool keys and derive `markers` (:41–81). `createTracker(id, paths)` (:83–111): restores saved snapshot, exposes `stale` ref + `markLoaded(markersOverride?)`, recomputes staleness on marker change. Returns `{markers, createTracker}`.

Note: **git-status tints are NOT applied in FileTree** — `FileTree.vue` has no git-status class/tint hooks (grep found none). Git status lives in `filesStore.gitStatusBySession`/`gitStatusForRoot` (`stores/files.ts:84–85,256–257`) and is consumed by the diff panel, not the tree.

---

## 7. File preview

### 7.1 `FilePreview.vue` (884 lines)

Props (:51–68): `file, loading, error?, line?, downloadUrl?, mediaUrl?, displayPath?, closable?, externalActions?, assumed?, stale?, refreshing?, treeAvailable?, treeOpen?, treePosition?, openFile?`. Emits (:70–76): `close, openExternal, reveal, refresh, toggleTree`.

- Markdown injection/provide: `ResolveImageKey`, `OpenFileLinkKey`, image/link resolution (:22–49).
- `contentKind` (:86–102): markdown/json/html/pdf/csv/image/text/binary per mime/lang/ext.
- `decodedContent` decodes base64 (:104–121). `prettyJson`, `lines`, `sourceText`, `jsonReformatted`, `lineNumberList`, `highlightPath` (only when ≤ `MAX_HIGHLIGHT_CHARS`) (:123–151).
- `scrollToLine(line, reset)` centers the target line row (:153–171), driven by a watcher on path/line (:167–171). `lineClass(lineNo)` marks `target` (:173–175). `formatSize` (:177–181).
- `copiedPath` + 1400 ms timer (`copyPath`) (:183–193).
- View modes: `htmlMode`, `markdownMode`, `imageFit`, `codeWrap` refs; `showWrapToggle` computed; setters; reset watcher on kind change (:195–223).
- `imageSrc` (mediaUrl/base64/svg) (:225–234); `pdfSrc` (mediaUrl/base64/downloadUrl with `#toolbar=0&navpanes=0`) (:236–245); `htmlSrcdoc` wraps content in a CSP'd html doc (`default-src 'none'; img-src data: blob:; style-src 'unsafe-inline'; font-src data:`) (:247–255).
- CSV: `parseCsvLine` + `csvRows` (max 200 rows) (:257–279). `fileTitle` strips leading slash (:281). `openTargetPath` (:283).
- Default-app/injections: `openInService`, `localFiles`, `hostActions`, `openWithDefaultApp`, `canOpenInDefaultApp` (office docs) (:285–292). `openInDefaultApp` (:294–302).
- Menu: `menuOpen`, `menuTriggerRef`, `menuRef`, `menuStyle`, `downloadRef`; `hasMenuItems` (:304–315). Outside-click/scroll/resize/blur/Escape + `openMenu` positions the menu under the trigger, flipping if needed (:317–363). `closeMenu` + unmount cleanup (:365–378). Actions `menuOpenExternal`, `menuCopyContent` (copies `sourceText`), `menuDownload` (clicks the anchor) (:380–394).

Template (:397–649): `.file-preview.panel-file-head` (adds `fp-refreshing` when refreshing). `PanelHeader` when file/loading/error, title=fileTitle, tooltip=openTargetPath. Leading/actions: tree toggle (`folder-tree`, `tree-toggle-left` class), refresh `Button` (visibility toggled by `stale`, disabled when `!stale || refreshing`), HTML/markdown/image `SegmentedControl`s, `HtmlOpenActions` for html, wrap toggle `IconButton` (`text-wrap`/`text-wrap-disabled`), `OpenInMenu` or copy-path `IconButton` (`link`/`check`), reveal `IconButton` (`folder`) when hostActions, and a "more" `IconButton` (dots-horizontal) opening a `Menu` with Open (`external-link`), Copy (`copy`), Download (`download`). `FileTreePositionMenu` when treeAvailable. Hidden download anchor. Assumed-path banner (`filePreview.assumedResolution`) and truncated banner (`filePreview.truncatedNotice`). `.fp-content` body dispatches by kind: markdown (`Markdown` preview or `HighlightedCode` source), json (`HighlightedCode`, `data-quote-display-lines` when reformatted), html (`iframe sandbox="" srcdoc` or source), pdf (`iframe` or binary card), csv (`table.fp-table` with line numbers as `<th>` + `data-line`), image (`img.fp-image` fit/actual), text (`HighlightedCode`), binary (binary card with Open-with-default-app button). `#sidebar` slot rendered in `.fp-sidebar` (order -1 when left).

Styles (:651–884): `.file-preview` column, `font-family: var(--mono)`, `container-type: inline-size`. `@container (max-width:360px)` hides sidebar/toggles (:687–693). `.fp-assumed` banner (:706–714). `@keyframes spin` + `.spinner` (:861–871). Focus rings/tokens per app-ui.

### 7.2 `FilePreviewPanel.vue` (85 lines)

Adapter component used as the panel's `file` binding. Props `preview` (FilePreviewPanelPreview) + `tree` (FilePreviewPanelTree). `TREE_OPEN_KEY='kimi-web.file-tree-open'`, default false here (`=== '1'`) (:42–49), persisted. Renders `FilePreview` with the tree props and a `#sidebar` slot containing `FileTreeSidebarFrame`, optional `FileTreeRootSelect`, `FileTreeSidebar`.

### 7.3 `HighlightedCode.vue` (297 lines)

Props (:10–23): `code?: string|string[]`, `lines?: DiffViewLine[]`, `path?`, `lineNumbers?: boolean|number[]`, `framed=true`, `fullTexts?`, `lineClass?`, `wrap=false`, `boldWords?`. Derives `language` (`codeLanguageFromPath`), `isDiff`, diff gutters, `plainRows`, `diffTexts` (before/after full-text fallback). Shiki highlighting via dynamic `import('shiki')` (`codeToTokens`), theme `github-dark`/`github-light` by `useIsDark()` (:60–90). Throttled to `HIGHLIGHT_INTERVAL_MS = 200` (:55–99). Watches re-run on text/lang/theme change (:105–110). `gutterCh` width from max line number (min 4) (:119–130). `rowTokens` maps diff rows to before/after tokens (:132–158). `tokenStyle` maps color/fontStyle(italic=1,bold=2/3,underline=4) (:160–170). `sign()` per line type (:172–174).

Template (:177–198): `.hl-code` with class `gutter / plain-pad / framed / wrap`, `--gutter-ch`. Diff rows render old/new gutters + sign + tokenized text; plain rows render gutter + tokenized text with `:data-line` and lineClass.

Styles (:200–296): `.hl-code` framed variant has hairline border, radius, `--color-well` bg, `max-height: calc(24 * 1.5 * var(--ui-font-size))`, `overscroll-behavior: contain`, mono font, `font-variant-ligatures: none` (:201–213); unframed strips border/radius/bg max-height (:214–220). `.hl-body` width max-content (:221–225). Row gutters `.hl-gutter` content-box min-width var(:236–246). Diff row tints: `.row-add` `--color-diff-add-bg` / sign `--color-success`, `.row-del` `--color-diff-del-bg` / sign `--color-danger`, `.row-hunk` sunken (:272–289); `.hl-code.gutter` adds inset left-edge box-shadow per add/del (:290–295).

### 7.4 `HtmlOpenActions.vue`

Props `{path}`. Injects `OpenWithDefaultAppKey` + `OpenHtmlFileInPanelKey`. For `.html?` paths in a local workspace renders "Open in system browser" (`external-link`) and, when a panel opener exists, "Open in side panel browser" (`browser`) buttons. Errors push a warning (`filePreview.openFailed`).

---

## 8. Diff / turn-diff / compaction / agent / side-chat / inspector / context panels

### 8.1 `DiffView.vue` (690 lines)

Props (:19–36): `changes[{path,status}]`, `gitInfo{branch,ahead,behind}|null`, `fileDiff?`, `fullTexts?`, `emptyFile?`, `selectedDiffPath?`, `fileDiffLoading?`, `mode:'full'|'list'|'detail'='full'`, `hideBack=false`, `stale?`, `refreshing?`, `cwd?`, `roots=[]`. Emits (:38–44): `open,back,refresh,openFile,selectRoot`.

- `formatFileCount` uses `diff.fileCountOne`/`fileCountOther` (:14–17). `badgeKind`/`BADGE_GLYPH`/`badgeGlyph` (:46–75): glyphs M,+,−,→,+,C,I,·,?. `truncateLeft` (:77–80). `hasGitInfo`, `hasChanges`, `showingDiff`, `selectedFileDeleted`, `renderDetail`, `diffLines`, `loading` (:82–94). `codeWrap` reset on file change (:96–97).
- Tree builder `buildTree` (:124–151) groups by '/', dirs by trailing slash. `collapsedPaths` set; `isExpanded`, `flatTree`, `toggleFolder`, `treeRowStyle` (:153–198).
- View mode `loadDiffViewMode`/`saveDiffViewMode` (`DiffViewMode`) (:109–114).

Template (:201–371): detail mode shows `PanelHeader` (title=selectedDiffPath, `data-file-path`, `data-file-deleted`) with back `IconButton` (`arrow-left`, `diff.back`), refresh `Button` (stale visibility gating), wrap toggle, open-file (`folder-jump`, `conversation.turnFiles.openFile`); body `<Transition name="diff-content" mode="out-in">` between loading spinner, `HighlightedCode` (`data-quote-display-lines`), and empty states (`diff.emptyFile`/`diff.noDiff`). List mode: header with `FileTreeRootSelect` or branch heading (`git-fork` icon + ahead/behind arrows) + file count + `SegmentedControl` list/tree; flat list of `.ch-row` (badge + truncateLeft path) or tree (`TransitionGroup tree-collapse`) with folder/file rows; clean (`diff.clean`) and empty (`diff.empty`) states.

Styles (:373–690): `.badge.modified/added/deleted/renamed/untracked/conflicted/ignored/clean/unknown` color mappings (:588–596). `.fpath` uses RTL ellipsis trick with `\200E` markers (:598–612). `tree-collapse` transitions same as file tree (:500–518). `diff-content-enter/leave` `transition: opacity var(--duration-base) var(--ease-out)` (:654–661). `.dv-detail-body.dim { opacity:.6 }` while refreshing (:645–647).

### 8.2 `TurnDiffPanel.vue` (172 lines) + `turnDiff.worker.ts`

Props (:16–21): `change: TurnFileChange`, `daemonTurnId?`, `sessionId?`, `cwd?`. Emit `openFile[path]`. `displayTitle` (`displayFilePath`) vs `rawTitle` (`absoluteFilePath`) (:27–28). Injects `FetchTurnFileContentKey`; fetches start+end snapshots (`Promise.all`), rejects binary or over `MAX_TURN_DIFF_CHARS`, spawns `new Worker(new URL('./turnDiff.worker.ts', import.meta.url), {type:'module'})`, resolves via `onmessage`/`onerror`/`onmessageerror` with `cancel` to resolve null and terminate on cleanup (:30–102). `trueDiff` scrolled to first change minus 3 rows (`flush:'post'`) (:34–40). `hasDiff`, `isHtml`, `codeWrap` (:104–108).

`turnDiff.worker.ts` (:1–13): on message `{before,after}` calls `buildWholeFileDiffLines(before, after, captureUnavailable, 20_000)` and posts `{lines, unavailable}`.

Template (:111–141): `PanelHeader` (displayTitle/rawTitle, `data-file-path`, `data-file-deleted`) with wrap toggle (`hasDiff`), `HtmlOpenActions` for html, open-file (`folder-jump`). Body `data-quote-display-lines`: `HighlightedCode` when hasDiff, else loading (`conversation.turnFiles.rebuilding`), else unavailable (`conversation.turnFiles.diffUnavailable` + open-file button).

### 8.3 `ThinkingPanel.vue` (compaction binding, 55 lines)

Prop `{text: string|null}`. Auto-scrolls to bottom when already at bottom (`<24px` threshold) (:11–23). Template: `.tp > pre.tp-body` rendering text or `t('panel.compactionUnavailable')`. Styles: mono-free UI font, `padding-bottom: max(12px, var(--pfc-host-h, 0px))`, `white-space: pre-wrap` (:32–53).

### 8.4 `AgentPanel.vue` (40 lines) → `AgentDetailPanel.vue` (451 lines)

`AgentPanel` switches: bash member → `BashTaskPanel`, else `AgentDetailPanel` (:23–39). Props/emits passed through.

`AgentDetailPanel` props (:16–26): `member, turns, running, loading, loadError, hasMore, loadingMore, loadMoreError, cwd?`. Emits `loadOlderMessages`, `openMedia`. Re-provides patched `panelApiKey` (:37–46). Prompt clamp: `PROMPT_CLAMP_LINES=6`, `measurePromptClamp`, `ResizeObserver`, `togglePrompt` (:50–87). `transcriptTurns` removes the duplicated first user turn matching the prompt (or blanks text if it has legacy attachments) (:89–101). `promptAttachments` (:103–107). `panelScroll` (`usePanelScroll`) + `jumpToBottom` (:109–115). `working` computed (:117–123). Content readiness double-rAF (:137–168). `fallbackOutput` dedupes suspendedReason/text/outputLines, skipping the `$ cmd` placeholder (:169–186). Output state (`outputLoading`, `showEmptyOutput`, `showOutputState`) (:189–197). `modelDisplay`/`subagentEffort` injections → `typeLabel`/`modelLabel`/`metaLabel` (:201–217).

Template (:220–291): `.agent-panel` > `.agent-transcript` (scroll) > `.agent-transcript-inner`: optional meta row; optional prompt section (user bubble, `ComposerText` or raw command, clamps with mask-image gradient and `agent-prompt-toggle` with rotating chevron, label `tasks.expand`/`tasks.collapse`); when `contentReady`, either `agent-fallback` (error / `OutputPanel` / empty state `tools.output.empty` / waiting spinner `tools.output.waiting` / `WorkingIndicator`) or `ChatPane` with `read-only inspector`. `JumpToBottomPill`.

Styles (:294–450): prompt bubble `--color-user-bubble-bg` (:336–344); clamped text `max-height: calc(6 * 1lh)` + mask gradient (:360–365); toggle pill radius-full, `transition: box-shadow var(--duration-base) var(--ease-out)`, chevron rotates 180° `.open` (:367–405); `.agent-transcript-inner` max-width `--p-content-max` centered (:413–420); disables transitions in nested think/activity/output bodies (:421–427).

### 8.5 `SideChatPanel.vue` (291 lines)

Props (:26–36): `turns, running, sending, agentId, turnFailed?, turnError?, cwd?, onSend(...), onInterrupt?`. Emit `openMedia`. Module-scoped reactive `sideChatInflight` set + `sideChatScrollSnapshots` map (:1–7). `usePanelScroll` (identity=agentId) (:49); `applyDockLayout` writes `--sc-composer-h`/`--sc-dock-space` (:58–65). `submitting`, `sideChatWorking` (:69–70). Esc-interrupt via `useEscInterrupt` (:72–96). Submit snapshot restore + draft-empty check (:98–125). `onComposerSubmit` adds to inflight, jumps to bottom, restores on failure (:127–143). `onResumeTurn` sends `conversation.turnFailedResumeText` (:145–148). `seedDraftFromHandoff` (:150–163). Provides `PinScrollKey`, `FetchTurnFileChangesKey: undefined` (:165–167). `focusInput` exposed (:169–173).

Template (:176–220): `.sc` > `.sc-body` (scroll) with `EmptyState` (`sideChat.title`/`sideChat.empty`, side-chat icon) or `ChatPane` (read-only, no approvals/selection/undo, `turn-files-interactive=false`) + `.sc-dock-space`. Absolute `.sc-composer` with `Composer variant="side-chat"` (`placeholder=sideChat.placeholder`, `submit-disabled=running||sending`, submit/interrupt handlers). `.sc-jump` positioned at `bottom: composerH` hosting `JumpToBottomPill` (`showJump`).

Styles: `.sc-body` `mask-image: linear-gradient(to bottom, black calc(100% - var(--sc-composer-h) - 48px), transparent calc(100% - var(--sc-composer-h)))` (:231–246); `.sc-jump` z-sticky, pointer-events none (:279–289).

### 8.6 Inspector — `InspectorPane.vue` (513 lines), `InspectorHttpDetail.vue` (386), `InspectorJson.vue` (26)

`InspectorPane`: constants `HEARTBEAT_STALE_MS=20_000`, `KEY_FAILURE_EVENT`, `DEFAULT_HIDDEN_TYPES={'item.delta','ping','pong'}` (:31–33). Filters `sourceFilter/sessionFilter/agentFilter/textFilter/errorsOnly/follow/typeModes` and `selected/httpTab/copied` (:37–47). `all` from `traceEntries()` + `traceVersion` (:49–52). `entryType`, `isError`, `distinct`, option lists (:54–87). `typeMode`/`cycleType` cycle none→include→exclude (:88–97). `filtered` applies all filters + text haystack (:99–116). 1s clock + heartbeat computed (stale >20s) (:118–131). `entrySnapshot`/`httpSnapshot`/`snapshot` build JSON detail (:133–149). `selectEntry` toggles (:156–159). `copySelected` (1500 ms copied) (:161–168). Follow/scroll (:170–181). `badgeClass`/`badgeLabel` (:183–195). `clearAll` (:197–200).

Template: toolbar (count `panel.inspector.count`, heartbeat, pause/clear/download buttons), filters (source/session/agent `Select`s, text `Input`, errors-only + follow `Pill`s, type chips with include/exclude/none classes), list of `.insp-entry` rows (timestamp, badge, label, agent), detail header (badge, method/path or type, timestamp, copy/close) with `InspectorHttpDetail` (HTTP) or `InspectorJson` (JSON).

Styles: badge classes `b-rest/b-in/b-out/b-life/b-app/b-err` (:454–459); `.insp-type.include` accent ring, `.exclude` 0.45 opacity + line-through (:398–406); `.insp-entry.on` selected bg + inset left accent (:436–439).

`InspectorHttpDetail`: props `{exchange,now,tab}`, emit `update:tab`. Tab options headers/payload/response/timing. Status variant (`neutral/danger/warning/info/success`), timing math (`queueMs/requestMs/totalMs`), URL parse + cross-origin, sorted headers, JSON bodies, timestamps, phases waterfall (`left/width` %) (:19–108). Template: summary (Badge dot + code badge + duration + `SegmentedControl` tabs) then payload/response/timing/headers sections. Styles: `.http-waterfall` grid; `.http-track` 8px bar; `.http-segment.queue` faint / `.request` accent (:347–384).

`InspectorJson`: if `json.length <= 100_000` renders `HighlightedCode` with `path="entry.json"`, else a plain `<pre>`.

### 8.7 Context panel — `apps/desktop/src/renderer/inspector/`

`ContextPanel.vue` (353 lines): prop `{sessionId}`. Pagination constants `PAGE_LIMIT=100`, `MAX_REQUEST_LIMIT=500` (:22–23). `fetchContext(mode,'more'/'refresh')` pages the API (:62–98). Watches sessionId (reset) and status/activity (refresh) (:100–123). Role filter toggling; `selectAllRoles` (:125–137). `itemLabel`, grouped tools, `navigableItems`, `navigateItem` (:139–181). Renders `ContextComposition` overview (with refresh + filter clear), column header, then grouped `system`/`definition` rows and item rows; `ContextItemDialog` when an item is selected.

`ContextItemDialog.vue` (243 lines): loads detail via `getSessionContextItem`; `mode` parsed/source; copy state; arrow-key navigation (160 ms debounce); builds a tool-definition view from raw JSON schema. Template: `Dialog size=lg height=fixed` with header (role marker, title, position, prev/next/close), toolbar (`SegmentedControl` parsed/source, token count, copy button), and body (`ContextPartView` list or source `<pre>`).

`JsonTree.vue` (70 lines): recursive `<details>` expander; auto-open heuristics; long-string truncation with `+N`/`−` toggle; syntax-colored values.

`ContextPartView.vue` (131 lines): per-part rendering (think/text/definition/function/media) with copy button, tool parameter tables, and `JsonTree`.

---

## 9. Browser + terminal panel tabs (desktop shells)

These are desktop-only. The web build renders `EmptyComponent.vue` stubs (`apps/desktop/src/renderer/web-stubs/EmptyComponent.vue`) and `PanelTabs.vue` filters browser/term tabs out when there is no desktop bridge (PanelTabs.vue:75–77). `panelLauncherItems` and `presentedTabs` likewise drop browser/term without the bridge (panelLauncher.ts:37–40).

### 9.1 `PanelBrowserTab.vue` (826 lines)

Props `{browserId, active, occluded}`; emits `titleChange/stateChange/faviconChange/loadingChange/openSettings`. Local device background persisted under `kimi-web.browser-device-background` (:22–28). Empty-state items `browse/read/interact/layout/recall` with icons (:47–53). Native bridge `getNativeBrowserBridge()` (:57). `adoptState(next)` emits title/favicon/loading and syncs see-through (:175–184). Bounds/occlusion/visibility sync with rAF and ResizeObserver (:186–253). Navigation actions `navigate/goBack/goForward/reload` (:255–275). Toolbar menu registration (`id: browser.toolbar.<id>`, width 240, `bottom-end`) with items find/print/zoom (custom `kind:'zoom'` with decrease/increase/reset)/device-mode/emulate-focus/screenshot/downloads/history/clear-data/settings (:80–173). `runBrowserMenuAction` dispatches each (:277–318), including `updateDeviceMode` chained through `deviceUpdateChain` (:320–329). `openInDefaultBrowser` (:331–341), annotation pick toggling (:343–346), find-in-page (`runFind`/`closeFind` with watch on query) (:354–368), `retry` (:370–373), `requestClearData` confirm (`danger`) (:375–388), address focus/blur handlers (:390–398), `focusAddress`/`navigateTo` via `createBrowserFocusRequest` (:400–412). `defineExpose({focusAddress, navigateTo, reload, syncBoundsNow})` (:414). Mount/unmount register `onBrowserState`, ResizeObserver, resize/visibility listeners (:431–464).

Template (:467–601): `.panel-browser` `<section @aria-label=browser.ariaLabel>` containing `<form class="pb-toolbar" @submit.prevent="navigate">` with nav group (`arrow-left`/`arrow-right`/`refresh` buttons, `disabled` by canGoBack/Forward/url empty), `BrowserAddressBar` (with `BrowserSiteInfo` site slot), `BrowserDownloadButton`, "Open in default browser" (`external-link`), annotation pick (`crosshair`, `pressed`), menu button (dots-horizontal, `aria-haspopup`), loading `ProgressBar`. Optional error `Banner`. Find bar (`form.pb-find`) with search `Input`, previous/next/close buttons and Shift+Enter for previous. `BrowserDeviceToolbar` when device. `.pb-viewport` with `BrowserViewportResize` (when active && responsive), bridge-unavailable message, error message (retry), or empty state (`EmptyState` with items grid).

Styles (:603–826): toolbar hairline bottom, no-drag region; `.pb-loading` absolute bottom; `.pb-viewport` relative overflow hidden, `.is-device` sunken bg; `.pb-empty` container-type size; responsive `@container` queries collapsing the empty list layout (:786–825).

### 9.2 Browser toolbar sub-components

- `BrowserAddressBar.vue` (294 lines): combobox `Input` with history suggestions overlay (`registerBrowserOverlayMenu` width 360, `bottom-start`, `preserveFocus`), suggestion grouping/matching/highlighting/clipping, keyboard nav, focus/blur handling, `defineExpose({focus, select})`. Focus-within styling switches to accent border + focus ring (:288–292).
- `BrowserSiteInfo.vue` (154 lines): site-permissions overlay menu (`browser.site.<uuid>`, width 180), with autoplay/sound `choices` plus `BROWSER_SITE_PERMISSIONS` choices, cookie note, delete-data (danger item) with confirm, and settings item. Permission icons map (:25).
- `BrowserDownloadButton.vue` (225 lines): download bubble menu (`browser.downloads.<id>`, width 340) listing recent downloads (pause/resume/retry/cancel/show actions, progress bars), "See all", auto-open/auto-close on completion (`BROWSER_DOWNLOAD_AUTO_CLOSE_MS`), unseen badge; renders `ContextRing` progress or plain download icon; `.is-unseen` accent color (:221–223).
- `BrowserDeviceToolbar.vue` (484 lines): device profile menu (`browserDeviceMenuItems`, width 460), scale menu (`fit` + `BROWSER_DEVICE_SCALE_OPTIONS`), background color picker + menu, width/height number inputs with enter/blur commit and orientation derivation, rotate, close. Styles: control pill buttons with `transition: background/color var(--duration-base) var(--ease-out)` (:431–444); color input swatch (:481–482).
- `BrowserViewportResize.vue` (92 lines): width/height/both pointer-capture resize handles with keyboard nudging (shift=10px), `frameStyle` centered, dashed handle visuals (:66–91).
- `BrowserSettingsTab.vue` (808 lines): segmented tab nav (settings/downloads/history/sites). Settings section: agent control / subagent / local-files switches, search-engine/autoplay/sound selects, downloads-prompt switch, agent download location/limit, default zoom select, plus `BrowserUserAgentSettings`. Downloads section: refresh/clear, search, date-grouped download list with per-row pause/resume/retry/cancel/copy-link/show/remove buttons + progress bars. Sites section: `BrowserSitesPanel`. History section: refresh, search, date-grouped history rows (favicon/title/url/time), clear. Uses `settings-common.css`.
- `BrowserSitesPanel.vue` (150 lines): list/detail of site settings, autoplay/sound/permission selects, cookie count, delete-data confirm flow.
- `BrowserUserAgentSettings.vue` (573 lines): segmented default/custom mode, textarea draft with validation, copy button, preset menu with built-in/saved presets, save-preset dialog (name validation), delete-preset confirm, keyboard navigation, positioned menu with flip.
- `BrowserControlSurface.vue` (326 lines): the agent-control overlay (separate `browser-control.html` surface). Streams `onSurface/onPointer/onActivity/onResizing/onDialogs`. Renders bloom/edge spectrum glow, activity scans, click rings, held ring, pointer cursor with label, activity target rect, and a bottom toolbar (status title + elapsed + records popover + take-over button). Rich animation set (:305–322): `control-blocked` (2×260ms), `control-hold` (160ms), `control-appear` (260ms), `control-spectrum` (8s linear infinite rotation), `control-click` (780ms scale 1→2 fade), `control-target` (fade in), `control-scan` (scanline translateY), plus reduced-motion variants (`control-scan-reduced`, `control-click-reduced`) gated by `.reduced` and `surface.reducedMotion`. Disables interaction (pointerdown/contextmenu/wheel/touchmove/keydown warn-blocked with a 1s red flash).

### 9.3 Terminal

- `PanelTermTab.vue` (49 lines): panel-host wrapper. When `ptyId` present renders `TerminalView panel-host` (emits `quoteAction`); else shows `error`. `.ptt` has `border-bottom: var(--pfc-host-h, 0px) solid transparent` to reserve composer space (:30–37).
- `TerminalView.vue` (399 lines): loads xterm + fit/web-links/webgl addons lazily, theme from CSS tokens, font prefs, `fitAndResize`/`scheduleFit` (100 ms debounce), key handler for clear/copy chords and shortcut passthrough, screen-reader mode, exit message printing, moved-instance adoption preserving scroll, `defineExpose({fit, focus})` (:130–363). Template: absolute `.terminal-host` with `SelectionActionBubble` for quote actions.
- `TerminalPanel.vue` (469 lines) — the bottom dock panel: tabs toolbar (`role=tablist`) with per-tab `terminal` icon + binary/shell label, close button, add (`plus`) button, restart (`undo`) when exited, collapse (`chevron-down`). Uses `usePanelTabDrag` (move) + `useTabBarDropTarget(bottomPanelDropTargets)` and external drop to the right panel (`rightPanelDropTargets`). Same context menu (`panelTabContextItems`, `panelCloseTargets`) and close guard (`createTerminalCloseGuard`). Bodies render `TerminalView` per active bucket tab; empty button `terminal.empty`. Styles: `.tp-drop-indicator` `transition: left var(--duration-fast) var(--ease-in-out)` (:330–341); `.is-reordering .tp-tab` transitions transform+background (:319–326).
- `TerminalResizeHandle.vue` (97 lines): vertical-axis `useResizable` (axis 'y', reverse) with keyboard ArrowUp/Down stepping via `resizeHandleStep(shift)`; `.trh-bar` `transition: background var(--duration-fast) var(--ease-out)`, hover `--color-selected`, dragging `--color-line-strong`.
- `TerminalDropZone.vue` (62 lines): registers a bottom-panel drop target that reveals a dashed "Drop to open in the bottom terminal panel" (`terminal.dropToOpen`) zone; `.over` uses accent border + accent-soft gradient + focus ring.

---

## 10. Cross-cutting notes for a faithful rebuild

- The panel column is CSS-grid column 4 (`PanelTabs.vue:571–581`); width is driven by `--preview-w` and the ResizeHandle persists to `kimi-web.file-preview-width` (`usePanelTabs.ts:83`, `ResizeHandle.vue:27–34`). `PREVIEW_MIN=320`; max = viewport − sidebar width.
- Right-panel slide uses a computed `transitionDuration` read off the element (`usePanelSlide.ts:68–72`) — the animation is pure CSS `width` transition (`--duration-slow --ease-in-out`), the composable only toggles visibility around it and drives `syncActiveBrowserBounds`.
- Two independent drag realities: panel-tab drag (`usePanelTabDrag`) with a DOM ghost + auto-scroll + Web Animations settle, and native terminal-tab drag (same composable in `TerminalPanel.vue`) with cross-panel drop targets.
- Close semantics: btw close triggers side-chat confirmation (`sideChatCloseGuard.ts`), diff close clears file-diff state (`usePanelTabs.ts:572–575`), close last tab hides the panel (`:581–584`), term close routes through native busy-process guard (`terminalCloseGuard.ts`).
- Persistence drops payload for singleton types and whitelists keyed payloads (`panelPersistence.ts:124–150`); file content/compaction text are inline-budgeted and stripped first (`:190–207`).
- Web build: browser/term tabs and launcher entries are filtered out without `hasDesktopBridge()`; the launcher also hides the inspector unless trace is enabled.
- Staleness banners in preview/diff are computed from edit-tool markers (`fileStaleness.ts` + `useFileStaleness.ts`) and only shown (a hidden-by-visibility refresh Button + `fp-refreshing`/`dv-refreshing` dim) while the panel is open.
