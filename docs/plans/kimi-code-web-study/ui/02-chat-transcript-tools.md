# Chat / Transcript / Tool Rendering — Source-Level Study

Source root: `/mnt/sda3/work/projects.old/cli/kimi-code/`

Paths below are absolute. All line numbers are from the current tree (`apps/desktop/...`, `packages/app-components/...`).

Two roots are involved:

- **Desktop renderer** — `apps/desktop/src/renderer/components/chat/*` (ConversationPane, ChatHeader, ChatDock, TranscriptSearch, SessionInfo*, ViewToggles, WorkspaceHome, ApprovalCard).
- **Reusable chat package** — `packages/app-components/src/chat/**` (ChatPane, every block/activity/tool component, DiffView, Media, TOC, dock). Imported by the renderer as `@moonshot-ai/app-components`.

Shared motion tokens live in `packages/app-ui/src/style.css`:

- `--ease-out: cubic-bezier(0.16, 1, 0.3, 1)` (line 502)
- `--ease-in-out: cubic-bezier(0.4, 0, 0.2, 1)` (503)
- `--duration-fast: 120ms` (504)
- `--duration-base: 160ms` (505)
- `--duration-slow: 260ms` (506)
- `--motion-panel-shift: 2px` (518), `--motion-panel-scale: 0.97` (519)

Global keyframes in `apps/desktop/src/renderer/style.css`:

- `kimi-card-in` (341–344): `from { opacity:0; transform: translateY(8px) scale(0.995) } to { opacity:1; transform: translateY(0) scale(1) }` — the universal "card entrance".
- `kimi-check-in` (345–351): pop-in for a check/copied glyph (`scale(0.4)` → 1.15 @60% → 1).
- `kimi-eye-look`/`kimi-eye-blink`/`kimi-eye-blink-once` (379–410): sidebar logo eyes.
- A global `@media (prefers-reduced-motion: reduce)` block (357–366) forces `animation-duration: 0.001ms !important; animation-iteration-count: 1 !important; transition-duration: 0.001ms !important` on `*`, `*::before`, `*::after`.

---

## 1. ConversationPane — `apps/desktop/src/renderer/components/chat/ConversationPane.vue` (1527 lines)

The desktop-level container that wires the transcript, dock, header, TOC, right-panel session info, trust dialog, and find bar. It is a `<section class="con">` and is `container-type: inline-size` (line 1113), so all the single-column/wide-table container queries key off it.

### 1.1 Props (58–72)

```ts
sessionId?: string; status: ConversationStatus; planMode?: boolean;
pendingQuestionActions?: Record<string,'answer'|'dismiss'>;
pendingApprovalActions?: Record<string,true>;
queued?: QueuedPromptView[]; working?: boolean; mobile?: boolean;
loadingMoreError?: boolean; rightPanelOpen?: boolean;
mainView?: 'chat'|'sessionAdmin'; panelTabs?: PanelTab[];
availableTabs?: PanelLauncherItem[];
```

### 1.2 Emits (74–96)

`submit[ComposerSubmitPayload]`, `steer[ComposerSteerPayload]`, `command[ComposerCommandPayload]`, `interrupt[]`, `continue[]`, `steerQueued[index]`, `pickModel[]`, `login[]`, `configureModel[]`, `openMedia[OpenMediaRequest]`, `editMessage[{text,attachments?,snapshot?,turnId}]`, `quoteAction[SelectionActionPayload]`, `screenshot[]`, `selectWorkspace[workspaceId]`, `addWorkspace[]`, `openPr[url]`, `openDiff[root]`, `activateTab[id]`, `openTab[type]`, `showTabs[]`, `togglePin[id]`.

### 1.3 Template structure (792–1103)

```
792 <template>
793  <section ref="conversationRootRef" class="con" :class="{ mobile }">
794   ChatHeader                (v-if !mobile && !(turns.length===0 && !sessionLoading))
803   .empty-drag               (v-else-if !mobile)   → macos drag region
808   ViewToggles .empty-toggles (v-if showEmptyToggles)
810   ConversationToc            (always; internal v-if visible)
821   .chat-layout
822    .chat-main
823     .panes.chat-scroll       class {is-following, scrolling} + 5 passive listeners
836      .content-wrap           class align-center|align-mobile, :style contentWrapStyle
837       template v-if empty  (turns.length===0 && !sessionLoading)
838        .empty-spacer
839        WorkspaceHome         (v-if showWorkspaceHome)
846        .empty-hint           (else)  → KimiCodeWordmark | Spinner+starting text
853        .ws-pill-row          → ws-anchor/ws-chip/ws-panel  (+ws-backdrop, +mascot)
931        Composer              ref=emptyComposerRef   (the hero composer)
959        .empty-spacer.empty-tail → WorkspaceRecentSessions
966       template v-else
967        ErrorBoundary → ChatPane ref=chatPaneRef
1008      ChatDock              ref=bindChatDock
1053      Transition name="pill" → .newmsg-pill (v-if showPill && turns.length>0)
1066     SessionInfoPanel       (v-if sessionInfoPanelVisible)
1085  WorkspaceTrustDialog
1094  TranscriptSearch         (v-if transcriptSearchOpen)
```

**Empty-state trio**: `WorkspaceHome` (workspace name + dirs + host badge + OpenIn + terminal), the `KimiCodeWordmark` logo, and the workspace-chip row (`.ws-pill-row`). `showWorkspaceHome` = `!mobile && !starting && draftEntry === 'workspace' && sidebarTabs` (198–200). `showEmptyToggles` = `!mobile && turns.length===0 && !sessionLoading` (785–787).

**Hero composer** (931–953): `<Composer>` with `hide-context`, `:interrupt-armed`, `:before-submit="gateSubmit"`, `:defer-submit-reset`, screenshot wiring, and `@submit/@steer/@steer-queued/@command/@interrupt/@continue/@focus-goal/@pick-model/@login/@configure-model`.

**Workspace chip dropdown** (854–923): `.ws-chip` toggles `wsPickOpen`; `.ws-panel` is positioned by `toggleWsPick` (219–239) which measures the chip vs `.panes` to decide `wsPickUp` and a max-height clamped to `min(calc(var(--space-8)*10), available px)`. Panel contains `.ws-search` (focused on open via watch 210–217), `.ws-list` of `.ws-row` (check icon when active), `.ws-divider`, and a `.ws-action` "add workspace". `.ws-backdrop` sits outside the composer card because `container-type` captures `position:fixed` (comment 954–956).

**Chat area** (966–1005): `<ErrorBoundary><ChatPane …>` with the full prop set: `session-id`, `fork-enabled`, `fork-pending`, `turns`, `window-history=true`, `history-state`, `render-all-history` (`transcriptSearchOpen || historySelection`), `cwd`, `approvals`, `questions`, `turn-active`, `working`, `session-loading`, `compaction`, `has-more-messages`, `loading-more`, `loading-more-error`, `is-following`, `queued`, `interrupted-turn-id`, `turn-failed`, `turn-error`, `turn-retry`. Events: `resume-turn`, `fork-turn`, `open-media`, `edit-message`, `quote-action`, `load-older-messages`, `edit-queued`, `reorder-queue`, `steer-queued`.

**ChatDock** (1008–1052) receives dock state, task arrays, running counts, `pending-question`, `pending-approval`, screenshot wiring, and a `#notice` slot with `HostNotice`.

**New-message pill** (1053–1064): `<Transition name="pill">` around `.newmsg-pill`, `bottom = dockHeight+12px`, `@click="scrollToBottom(true)"`, label `t('conversation.newMessages')`, chevron `arrow-down`. Transition (1515–1523): `opacity 0.2s ease, transform 0.2s ease`, enter-from `translateX(-50%) translateY(8px)`.

**SessionInfoPanel** (1066–1082): props `mode` (`sidebar|floating`), `ctx-used/max`, `model-id`, `running`, `tabs`, `available`; events `open-pr/open-diff/activate/open/show-tabs/compact`.

### 1.4 Right-panel / session-info state machine

`useSessionInfoLayout` (`apps/desktop/src/renderer/composables/useSessionInfoLayout.ts`): sidebar if host width ≥ 280+680 = 960 (lines 4–12); `visible` requires `enabled && eligible && activeSessionId` and not right-panel-collapsed (60–64). In ConversationPane `sessionInfoPanelVisible = sessionInfoVisible && !wideTableActive` (432).

`useWideTableToc` (`packages/app-components/src/chat/useWideTableToc.ts`): when a wide-table node exists, hides the TOC immediately; restores after `tableWidthTransitionMs()` (25–36). `isWideTableLayoutActive(tocHidden, width)` = `expanded && width ≥ 760` (line 11).

### 1.5 Dock-panel state machine (384–413)

`dockPanel = ref<'bash'|'subagent'|'todos'|'goal'|'plan'|null>`. `toggleDockPanel(panel)` is blocked while `pendingQuestion` exists (387), else toggles. A `watch` (399–413) auto-closes a panel whose backing data disappeared (e.g. goal removed, tasks done, plan disarmed and no plans). Derived task slices (318–326): `backgroundTasks`, `bashTasks` (kind bash, or tool not starting `question-`), `subagentTasks` (kind subagent), plus running counts. `hasDockWork` (378–383).

### 1.6 Context injection (provide)

`ResolveAgentTaskIdKey` (328–339), `ResolveAgentModelKey` (342–354), `ResolveAgentTaskStateKey` (355–366), `ResolveDetachableTaskKey` (367–372), `FetchTurnFileChangesKey` (373–376). ChatPane consumes these to open/label subagent detail.

### 1.7 Transcript search integration (458–489, 1094–1101)

`transcriptSearchOpen` toggled by `openTranscriptSearch` (465–474): no-op on empty turns, else records `searchPreFocus`, sets open, `track('search_opened')`. `closeTranscriptSearch` (476–482) restores focus. A watch closes search when the transcript empties (484–489). `TranscriptSearch` gets `:pane="panesRef"`, `:reveal="revealTranscriptRange"`, `@close`.

### 1.8 Scroll binding (490–524)

`useTranscriptScrollBinding` (see §1.9) returns `panesRef, dockRef, bindChatPane, bindDock, following, showPill, panesScrolling, dockHeight, contentWrapStyle, chatDockStyle, activeTurnId, onPanes*` handlers, `onTranscriptKeyDown`, `scrollToBottom`, `scrollToTurn`, `revealTranscriptRange`, `followAfterUserAction`, `handleLoadOlderMessages`. `keyScrollBlocked` ignores keys while composing, an overlay is open, or a composer popup is open. `useTranscriptStabilityProbe(panesRef)` (524).

### 1.9 Scroll composable — `apps/desktop/src/renderer/composables/useTranscriptScroll.ts` + `packages/app-client/src/composables/useTranscriptScroll.ts`

- `contentWrapStyle` = `paddingBottom: dockHeight + 48px` (TRANSCRIPT_DOCK_FADE_PX = 48) (40).
- `chatDockStyle` = `--panes-scrollbar-width` (41).
- `activeTurnId` (53–59): last user item when following, else the active row mapped through `turnQuestionIds`.
- `bindChatPane` also wires a `kimi-table-layout` DOM event → `syncWideTableToc` (61–67).
- `revealTranscriptRange` (81–89): if the range is inside a clamped `.u-text-wrap`, it clicks the `.u-text-toggle` (expand) first, then reveals.
- Underlying `useTranscriptScroll` (app-client) defines `TRANSCRIPT_FOLLOW_THRESHOLD_PX = 80` (20), `SCROLLING_CLASS_MS = 900` (21), `SNAPSHOT_LIMIT = 50`. It owns a `LayoutModel`, a `ScrollController`, and a DOM scroll adapter. `applyLayout` writes dock-height padding onto the scroller's first child and measures scrollbar width (122–142). `onScroll` sets `scrolling=true` for 900ms (adds the `.panes.scrolling` class) and refreshes the list (252–268). `navigateToTurn` uses `align:'center'` with smooth scroll unless reduced motion (274–276). `pinScroll` is provided for child components to hold scroll position (223).

### 1.10 Keyboard shortcuts (717–767)

`onKeyDown` (document-level):

- Delegates to `onTranscriptKeyDown` (space/arrows/page keys) unless blocked.
- **Escape** → if `working`, `event.preventDefault()` then `pressEscInterrupt()` (the `useEscInterrupt` arm/press/reset state machine, 677–690) — this is the double-Esc interrupt.
- **Find** (`isFindKeyEvent`, i.e. Cmd/Ctrl+F) → `openTranscriptSearch()`.
- **Select-all** (`isSelectAllKeyEvent`) outside editable targets → `selectAllRegion(event.target)` (704–715) which selects the nearest region (`.global-preview` or the whole `.chat`).
- Terminal host (`.terminal-host`) targets are ignored (718–719).

Composition listeners (`compositionstart/end`) are attached to `document` for IME (747–767). A `selectionchange` listener tracks transcript selection (`onTranscriptSelectionChange`, 699–702) which forces `historySelection=true` for full render.

### 1.11 Edit / queue / approval / question handlers

- `loadComposerForEdit` (256–273), `insertComposerQuote/PathMention/ScreenshotAnnotation` (275–301), `addComposerFiles` (296–301), `isComposerEmpty` (309–312), `clearComposerAfterDispatch` (314–316).
- `handleComposerSubmit/Steer/Command` all call `followAfterUserAction()` first (596–609).
- `handleEditMessage` (611–619) revives quote-block links in the text.
- `handleEditQueued` (621–626) loads the queued item into the composer then `client.unqueue(index)`.
- `handleReorderQueue` (628–630) → `client.reorderQueue`.
- `handleQuestionAnswer` (632–635) → `client.respondQuestion`.
- `handleApproval` (637–643) → `client.respondApproval`.
- `handleResumeTurn` (660–664) gated by `gateSubmit()`; `handleForkTurn` → `client.forkSession(sessionId, turnIndex)`.

### 1.12 Derived UI flags

`interruptedTurnId` (645–649) — last assistant turn with output when `turnEnd.outcome === 'interrupted'`. `turnFailed` (651–658), `forkPending` (671–675), `turnErrorMeta`/`turnErrorDisplayMessage` via ChatPane. `compaction` divider label handled in ChatPane.

### 1.13 defineExpose (789)

`loadComposerForEdit, insertComposerQuote, insertComposerPathMention, insertScreenshotAnnotation, addComposerFiles, hasInsertableComposer, isComposerEmpty, clearComposerAfterDispatch, focusComposer, notifyUndone, selectAllRegion, focusGoal, closeDockPanel, composerPopupOpen`.

### 1.14 Animations named here

- `.pill-enter/leave` — see §1.3.
- `ws-pop` (1352–1355): `translateY(-space-1) scale(0.99)` → `translateY(0) scale(1)`; `ws-pop-up` reversed; applied on `.ws-panel` at `var(--duration-base) var(--ease-out)`; `.up` variant uses `ws-pop-up`.
- `.ws-chip-chev` rotate(180deg) when open, `--duration-base var(--ease-out)` (1313–1317).
- Mascot peek entrance blink on `client.draftEntryNonce` change (`mascotRef.playEntrance()`, 252–254) → `KimiMascotPeek.peek-enter` blink animation (see §4.16).

---

## 2. ChatPane — `packages/app-components/src/chat/ChatPane.vue` (2749 lines)

The actual transcript renderer. Root: `<div class="chat" :class="{'chat-unwindowed': !windowHistory}" :data-first-kind="turns[0]?.role" ref tabindex="-1">` (1327).

### 2.1 Props (110–166)

`turns`, `sessionId`, `forkEnabled`, `forkPending`, `cwd`, `turnFilesInteractive`, `approvals`, `questions`, `turnActive`, `working`, `sessionLoading`, `compaction`, `hasMoreMessages`, `loadingMore`, `loadingMoreError`, `isFollowing`, `readOnly`, `undoable`, `selectionActions`, `inspector`, `windowHistory`, `renderAllHistory`, `historyState`, `queued`, `interruptedTurnId`, `turnFailed`, `turnError`, `turnRetry`.

### 2.2 Emits (485–496)

`openMedia`, `copyConversationCopied`, `editMessage`, `loadOlderMessages[options?]`, `editQueued[index]`, `reorderQueue[{from,to}]`, `steerQueued[index]`, `resumeTurn`, `forkTurn[{turnIndex}]`, `quoteAction`.

### 2.3 Turn grouping by daemonTurnId (232–264)

`assistantTurnGroups` groups **assistant** turns into `Map<string, ChatTurn[]>` keyed `d${daemonTurnId}` (else `turn.id`). `lastAssistantGroup` = last value. `groupSettled(group)`: daemonTurnState `completed|failed|cancelled`; else not settled if it contains the streaming turn; else if not working → settled; else settled iff it is not the last group. `forkEntryAvailable(turn)` (260–264) requires `forkEnabled && !readOnly && !inspector && daemonTurnId !== undefined && forkTurnIndex !== undefined` and that `turn` is the last in a settled group. `forkAssistantRun` emits `forkTurn`.

`liveTurnKeys` (271–280) tracks `sessionId:daemonTurnId` for unsettled groups (used to mark "pending" file stats).

### 2.4 The render loop (template 1355–1609)

ChatPane renders a **dynamic component** `historyList` (1032–1042):

- If `transcriptList` (i.e. `windowHistory && transcriptHost !== null`) → `TranscriptList` with props `{ scope: sessionId, state: historyState, items, itemKey: t=>t.id, estimate: estimateTurnHeight + (assistant?10:16), kind: role, renderAll }`.
- Else → `BlockList` with `{ items, itemKey }`.

The default slot receives `{ item: turn, index: ti }` and emits a `.chat-row` (1357) with `data-row-kind=role` and (unwindowed) `data-row-key=turn.id`. Row body branches by role:

- **user** (`1358–1472`).
- **compaction** (`1479–1492`).
- **cron** (`1496`) → `CronNotice`.
- **goal** (`1498`) → `GoalNotice`.
- **assistant** (`1503–1595`, the `v-else`).
- **interrupted divider** (`1598–1606`) when `turn.id === interruptedTurnId`.

After the list component: `turnFailed` card (1614–1624), standalone rating (`1626–1637`), compaction in-progress `ActivityNotice` (1643), `sending-placeholder` with `WorkingIndicator` (1645–1647), the inline queue stack `q-stack` (1652–1759), then `MediaLightbox` (1763), `SelectionActionBubble` (1780) and `TableSelectionContextMenu` (1796).

### 2.5 Assistant turn rendering (1503–1595)

```
1504 TurnFold          (v-if !inspector && turnFolding && fold.folded.length>0)
1522 BlockList items=assistantVisibleBlocks(turn) item-key=renderBlockKey scope="visible-blocks"
1523  ThinkingBlock     (blk.kind==='thinking')
1524  div.msg > Markdown (blk.kind==='text' && text)
1525  ActivityRun       (blk.kind==='activity-run')
1538  ToolCall          (blk.kind==='tool')
1539  NotificationCard  (blk.kind==='notification')
1540  RequestDebugRow   (v-for blk.debug)
1542 BrowserSources      (v-if !inspector && turn.id!==streamingTurnId && isAssistantRunEnd(ti))
1548 TurnFilesSummary    (v-if !inspector && turnFileChangesById.get(turn.id))
1559 .a-msg-ft           footer (copy/fork/time) + SessionRatingRow
```

`TurnFold` props: `items=fold.folded`, `mobile`, `streaming-tail-index`, `activity-run-tail-index`, `live` (`turn.id===streamingTurnId`), `parked`, `seed-ms=turnActivitySeedMs(turnBlocks(turn))`, `created-ms`, `ended-ms`, `duration-ms`, `resolve-file-path`, `resolve-image`; events `open-media`, `detach`. It is only rendered when `turnFolding` is on (localStorage `kimi-web.turn-folding`, default off; `useTurnFolding`). `assistantFold(turn)` = `splitAssistantFold(turn,{notifyUserEnabled})` (1291–1294). `assistantVisibleBlocks` (1296–1300) flattens the fold when `inspector || !turnFolding`, else returns `fold.visible`, and filters empty text blocks.

Footer gating (1559): rendered only when not inspector, not streaming, assistant-run-end, next turn not steered (or forkable), and there is output/time/fork. Contains copy `.a-cpbtn` (icon copy→check, `copiedTurn` 1400ms), fork `.a-cpbtn` (v-if forkEntryAvailable, `:disabled=forkPending`), `.a-time`, and the `SessionRatingRow` inside a `sr-fade` transition (1584–1593).

### 2.6 User turn rendering (1358–1472)

```
1360 .u-bub.turn-anchor  class {undoing}  data-turn-id
1361  MediaRail   (v-if mediaAttachments>0)
1368  .u-atts     file pills (button when att.url !== '' else span)
1397  .skill-act  plugin-command card (▶ /pluginId:commandName)
1409  .u-text-wrap class {is-clamped, u-text-wrap-args}
1415   ComposerText        ref registerUserTextEl(turn.id)   (or .skill-act-args)
1418   .u-text-toggle      (v-if clampable)  expand/collapse
1434 .u-meta      (v-if createdAt||canEditTurn||steerReceiptPhase)
1435  .u-steer-receipt   (steer receipt, phases sending/accepted/injected)
1446  .u-copy            (v-if canCopyUserTurn)
1457  .u-edit-wrap       (v-if canEditTurn)  → .u-edit (undo)
1469  MessageTime        (v-if createdAt)
```

**Clamp/expand**: `USER_TEXT_CLAMP_LINES = 10`, `QUEUE_TEXT_CLAMP_LINES = 3` (1092–1093). A `ResizeObserver` (`measureUserText` 1111–1123) adds ids to `clampableUserTurns` when content height exceeds `maxLines*lineHeight+1`; `toggleUserText` (1192–1199) records `pinScroll` on collapse. CSS clamp (1938–1950): `max-height: calc(10 * 1lh)` + a bottom mask gradient; queue uses `calc(3 * 1lh)`; toggle is a pill button centered at the bottom; car rotates 180° when expanded (1978–1981).

**File pills** mark `data-attachment-kind/name/url/file-id/media-type/size`; icon from `attachmentIconSvg()` (1382/1393). The pill renders as `<button>` when it has a URL, else `<span>`.

**Plugin command card** (1397–1402): arrow + `/pluginId:commandName`; args render adjacent (via `isCommandArgs` → `.skill-act-args`).

### 2.7 Compaction / cron / goal rows

- Compaction (1479–1492): `role="separator"`, two `.cd-line` spans, `.cd-label` — a `<button class="cd-btn">` when `turn.text && panelApi?.openCompaction`, showing `compactionDividerLabel(turn)` (824–839: `compactedAuto`/`compactedPlain` + optional `compactedTokens`) and `t('conversation.viewSummary')`; else inert `.cd-label`.
- Interrupted divider (1598–1606): `.compact-divider-interrupted` with `t('conversation.turnInterrupted')`.

### 2.8 Queue stack (1652–1759)

`.q-stack` → `.q-head` with `t('composer.queueLabel')` + `t('composer.queuePending',{n})`, then `.q-turn` rows (`draggable`). Each row: steer button `.q-send` (first item only, non-compact), `.q-grip` (drag handle), `.q-content` with `MediaRail`, `.q-clamp` body button, file chips `.q-file`, `.q-edit` (touch), `.q-rm`. Drag handlers (760–794): `onQueueDragStart`/`onQueueDragOver`/`onQueueDrop` compute before/after and emit `reorderQueue`. Drop indicators `.drop-before::before`/`.drop-after::after` = 2px accent line (2726–2748). Dragging row `.q-bub` opacity 0.45. `.q-send` active scale(0.92) (2566–2568). Queue media/attachments helpers (710–749): `queueMediaAttachments`, `queueFileAttachments`, `stripInlineAttachments`, `stripSnapshotAttachments`.

### 2.9 Assistant-run helpers

`assistantRunEndingAt` (943–951), `stableAssistantRun` (cached, 955–963), `assistantRunFinalText` (965–972), `assistantRunHasOutput` (974–976), `finalSummaryText` (978–983), `copyAssistantRun`/`copyUserMessage` (1057–1090), `copyConversation` (913–941, joins `**User**/**Assistant**` sections with `\n\n---\n\n`), `copyFinalSummary` (985–1004). Copy feedback uses `copiedTurn` (1400ms) / `copiedConversation` (2000ms).

### 2.10 Selection quote (504–637) & table quote

Selection detects a `SelectionQuoteAnchor` on mouseup/keyup/debounced selectionchange; `SelectionActionBubble` is teleported (rendered 1780). `TableSelectionContextMenu` (1796) with `@quote`. Enabled only when `SELECTION_QUOTE_ENABLED` and `selectionActions` prop.

### 2.11 Media resolvers & file path resolution

`turnResolvers(turn)` caches a `createChatFilePathResolver` + image resolver keyed by `cwd:blocks:tools` (665–688). `mediaAttachments` (1207–1209), `fileAttachments` (1211–1216), rail image list (`railImageAttachments`, 1222–1231) spanning turns + queue; `openRailMedia` sets `mediaLightbox/mediaLightboxImg/mediaLightboxIndex` (1261–1266).

### 2.12 Streaming / live indices (1268–1322)

- `isStreamingRenderBlock(turn, block)` = `block.sourceIndex === streamingTailIndex(turn)`.
- `isStreamingActivityRun` / `isLiveActivityRun` compare the last item's `sourceIndex`.
- `activityRunTailIndex(turn)` (1282) → `getActivityRunTailIndex(turn, streamingTurnId, approvals, questions)`.
- `turnParked(turn)` → `turnInteractionParked(...)`.
- `streamingTurnId` (226–230) = last turn id when `turnActive && last.role==='assistant'`.
- `estimateTurnHeight` (1302–1318) drives windowed list sizing.

### 2.13 Top sentinel / load older (181–224)

An `IntersectionObserver` with `rootMargin = clientHeight px 0 0 0` fires `emit('loadOlderMessages')` when the top sentinel intersects (guarded by hasMore/loading/error/sessionLoading/isFollowing). Template (1335–1353): `.top-sentinel` shows either a `.top-sentinel-btn` (`t('conversation.loadOlder')`) or a Spinner + `t('conversation.loadingOlder')`. Button transition `color 0.15s ease, border-color 0.15s ease`.

### 2.14 ChatPane CSS (1799–2749)

- `.chat` custom props: `--chat-turn-gap:16px`, `--chat-assistant-gap:10px`, `--chat-block-gap:10px`, `--chat-strip-gap:12px`, `--chat-group-gap:6px`, `--chat-strip-tight:4px` (1826–1831); padding `16px 14px 20px`; overridden later to `gap:0; padding:22px 20px 26px` (2499–2501) and `.chat{background:transparent}`.
- `.chat-row` padding-top = turn gap, assistant = assistant gap (1844–1852); first-child 0.
- `.chat-unwindowed` uses `content-visibility:auto; contain-intrinsic-block-size: auto var(--chat-block-placeholder-h)` for perf (1872–1878).
- `.u-bub`: `align-self:flex-end; max-width:min(640px,78%); background:var(--color-user-bubble-bg); border-radius:var(--radius-lg); padding:10px 12px` (1888–1897; re-declared 2502–2505).
- `.a-msg`: `align-self:flex-start` (2137–2141); `max-width:94%` then overridden to `max-width:100%; width:100%` (2506–2509).
- Inter-block margins are an elaborate matrix keyed on adjacent `.think/.tool-line/.ntf-list/.tool-group/.activity-run/.agent-group/.media-tool/.ask-receipt` combos and `.tool-line.open` (2223–2314), plus the `block-list > .history-row` variants for the windowed path. Same matrix is duplicated inside `TurnFold.vue` (314–406).
- Inline code style (2326–2333); wide-table full-bleed rules under `@container (min-width:760px)` (2335–2354).
- `.turn-failed` card (2085–2136): danger border/soft bg, `kimi-card-in var(--duration-slow)`.
- `.a-cpbtn` (2178–2203): `transition: opacity .12s, color .12s, background-color .12s`. `.a-time` `--text-base` muted.
- `.sr-fade-leave` transition (2164–2169): opacity `--duration-slow`.
- `.compact-divider` (2041–2077): two `.cd-line` (1px `var(--line)`), `.cd-view` accent + underline on hover.
- `.top-sentinel` (2470–2497).
- Assisted shell (2495–2516) hard-overrides some earlier rules.

---

## 3. `packages/app-components/src/chatTurnRendering.ts` (415 lines)

The pure render model. Imports `ChatTurn`, `TaskNotification`, `TurnBlock`, `ConversationRequestDebug`.

### 3.1 Types

- `ToolStackItem` (113–116): `{ tool: TurnBlock['tool']; sourceIndex: number }`.
- `ActivityItem` (120–123): `thinking | tool` each `& { debug?: ConversationRequestDebug[] }`.
- `AssistantRenderBlock` (125–130):

```ts
| { kind:'thinking'; thinking:string; startedAt?; durationMs?; sourceIndex; debug? }
| { kind:'text'; text:string; final?:boolean; sourceIndex; debug? }
| { kind:'tool'; tool; sourceIndex; debug? }
| { kind:'activity-run'; items: ActivityItem[] }
| { kind:'notification'; items: TaskNotification[]; sourceIndex }
```

### 3.2 Key functions

- `userTurnDisplayText` (7–12): if `skillActivations`, returns `skillActivationsBubbleText(...)` else `turn.text`.
- `canCopyUserTurn` (14–16).
- `estimateUserTurnHeight(text, attachmentCount, expanded, clampLines)` (18–26): `60 + (expanded?lines:min(lines,clamp)) * 24 + attachments*32`, `lines = ceil(len/50)`.
- `turnBlocks(turn)` (30–38): prefers `turn.blocks`; else builds `[thinking?, text?, ...tools]`.
- `streamingTailIndex(turn, liveTurnId, approvals, questions)` (40–57): only for the live turn; returns the last block index iff `last.streaming===true`, excluding a thinking block that has `durationMs`, and excluding a running tool that has a pending approval/question.
- `turnInteractionParked` (59–73): last block is a parked thinking (has duration + pending approval/question) or a running tool with a pending approval/question.
- `activityRunTailIndex` (75–86): null if parked; else last index when the last block is thinking or tool.
- `turnHasOutput` (88–96): any non-empty thinking/text, any tool, any notification.
- `latestSettledDaemonTurnIds(groups, isSettled, limit)` (98–111): walks groups backwards collecting settled `daemonTurnId`s (used for file-stats fetch).
- `rendersToolCard(block)` (132–135): true for browser tool, or not (`status==='ok' && media`) — i.e. successful media tools don't render as a tool card.
- `rendersProgressRow(block, notifyUserEnabled=true)` (137–139): a notify-user tool row (when enabled) that is not errored.
- `latestNotifyToolCallId(turns)` (141–150).
- `assistantRenderBlocks(turn, {notifyUserEnabled})` (152–219): walks blocks, coalescing consecutive `thinking`/non-card tools into an `activity-run`, coalescing consecutive `notification`s into a `notification` group, flushing runs/notifications at the boundaries. Key gate for tools entering a run: `rendersToolCard && !rendersProgressRow && normalizeToolName(name)!=='task'` (191–196). `task` tools always break out as standalone.
- `AssistantFold` (221–224) `{ folded, visible }`; `splitAssistantFold` (228–236) with WeakMap caches (`on`/`off`). `computeAssistantFold` (238–267): split at the **first** `text` with `final===true && non-empty`; else at the **last** non-empty text from the end; else at the first tool that is not a card or the first notification; else everything folded (visible empty).
- `flattenAssistantFold` (269–273): merges folded+visible and sorts by source index (activity-run uses first item's sourceIndex).
- `turnActivitySeedMs(blocks)` (275–284), `isoMs` (286–290), `turnWorkMs` (292–307), `turnFinalText` (309–313), `turnVisibleFinalText` (315–319).
- `turnToMarkdown(turn)` (321–348): builds markdown with thinking as blockquote (`> **Thinking**`), text via `stripAttachmentLinks(..., escapeMarkdownText)`, tool output as fenced `[name]`, notifications as quoted + `[output-preview]` fence.
- `turnTocTitle(turn, t)` (350–364): compaction → `compactedPlain`; user → `/name` (skill/plugin) or first 80 chars; assistant → text/thinking first 80 chars, else `N tools`, else `kimi`.
- `toolStackKey` (366–368), `renderBlockKey(block, index)` (370–376): `activity-run-<first sourceIndex>`, tool key, or `<kind>-<sourceIndex>`.
- `normalizePathKey(path)` (380–414): normalizes POSIX/Windows/UNC absolute paths, resolves `.`/`..`.

Re-exports: `formatTokens, formatDuration` (28) and `TurnFileChange` type (378).

---

## 4. Block & activity components

### 4.1 `ThinkingBlock.vue` (237 lines)

Props: `text`, `mobile`, `streaming`, `startedAt`, `durationMs`, `instantReveal`. Open state via `useHistoryState('thinking:open')` (default false). Watches `streaming` → closes on stream end (24–29); runs a 1s interval while streaming to tick `elapsedLabel` (32–43). `onHeadClick` (63–75): computes whether the body is taller than the viewport to decide `instant` (skip transition), toggles, `track('ui_element_toggled',{element:'thinking_block'})`, and pins scroll when not streaming.

Template: `.think` class `{mob, open, streaming}` → `.think-head` (thinking icon, title `t('thinking.streaming')`/`t('thinking.panelTitle')`, `.think-time`, `.think-car`) → `.think-body` (`:inert="!open"`) → `.think-text` `<pre>`.

Animations: `.think` `margin-top var(--duration-base) var(--ease-out)`; `.think-head` color base/ease-out; streaming title `think-breathe 1.6s var(--ease-in-out) infinite` (opacity 1→0.45→1); `.think-car` rotate 90° on open base/ease-out; `.think-body` `grid-template-rows minmax(0,0fr)→minmax(0,1fr) base/ease-out` (`.instant` disables); a left dotted rule via `repeating-linear-gradient` (210–222). Reduced-motion disables transition + breathe.

### 4.2 `ThinkingPanel.vue` (54)

Props `text`. A `<pre class="tp-body">` that auto-scrolls to bottom when the user is near the bottom (<24px) on text change (11–23). Empty → `t('panel.compactionUnavailable')`.

### 4.3 `ActivityRun.vue` (393)

Props: `items` (ActivityItem[]), `mobile`, `live`, `streaming`, `forceOpen`, `resolveFilePath`, `resolveImage`. Emits `openMedia`, `detach`.

- `currentItem` (45–53): streaming thinking or last running tool.
- `folded = foldBrowserRetries(items, contextOf)` (57) — folds browser retry sequences (see §9.9).
- `runStatus` (59–68): running while live/streaming or any tool running; error if any browser tool failed (and not recovered); else done.
- `open` history-key `activity:<first item key>` default `runStatus==='running'` (71–73). `activityRunFolding` (localStorage `kimi-web.activity-run-folding`, default on) makes `effectiveOpen = forceOpen || !folding || open`.
- Body mount/unmount mirrors TurnFold: rAF×2 to open, 200ms timeout to unmount (77–104).
- Timer: 1s interval while running; on leaving running, records `settledDurationMs` (124–145). Watch on `activityRunFolding` resets open to `runStatus==='running'` (147–149).
- `summarizeLive`/`summarizeActivity` produce the head summary clauses (`displayClauses`, 169–176) with an elapsed tail; `plainTitle` (178–184) is the tooltip; `showHead = forceOpen || folding`; `showLive = running && !forceOpen`.

Template (209–271): `.activity-run` `{open}` → `.ar-top` (Tooltip wrapping either a `<button class="ar-head">` or static `<div>` when forceOpen; sr-only status; `.ar-sum` clauses with `·` separators and faint tone; chevron) + `BrowserLiveEntry` (when live) → `.ar-body` (`:inert`) containing `BrowserReceiptStrip` and a `BlockList` of folded items (ThinkingBlock / BrowserRetryRun / ToolCall + RequestDebugRow), gap `index?4:0`.

Animations: root `kimi-card-in var(--duration-base) var(--ease-out)`; `.ar-head` color base/ease-out; `.is-static` cursor default/faint; `.ar-car` rotate 90° on open base/ease-out; `.ar-body` `grid-template-rows` base/ease-out; `.ar-body-inner` opacity 0→1 base/ease-out; reduced-motion disables both. `.ar-body-inner > .tool-line.open + *` margin-top 4px (389–392).

### 4.4 `ActivityNotice.vue` (26)

Props `label`. `<div class="activity-notice" role="status">` with `<Spinner size="sm">` + `.an-label`. Inline-flex, gap 9px, muted `--text-sm`. Used by ChatPane for "compacting" (1643).

### 4.5 `TurnFold.vue` (443)

Props: `items` (AssistantRenderBlock[]), `mobile`, `streamingTailIndex`, `activityRunTailIndex`, `live`, `parked`, `seedMs`, `createdMs`, `endedMs`, `durationMs`, `resolveFilePath`, `resolveImage`. Emits `openMedia`, `detach`.

- `streaming = live && !parked` (58); `visibleItems` filters empty text (59).
- `phase` (61–64): `settled | parked | live`.
- Open state history-key `'turn-fold'` (67–69); `effectiveOpen = streaming || open` (70). Body mount mirrors ActivityRun (rAF×2, 200ms unmount).
- `watch(phase)` (118–136): start/stop 1s ticker; when leaving `live` set `open=false`.
- `startMs = min(seedMs, createdMs)`; `spanMs = turnWorkMs(...)` (138–154). `label` = `formatDuration(spanMs)` → `t('conversation.fold.worked',{duration})` else `t('conversation.fold.workedUnknown')` (164–167).

Template (184–242): `.turn-fold` `{open, streaming}` → `.tf-head` button (v-if !streaming: `.tf-sum` title=label + chevron) → `.tf-body` (`:inert`) → `.tf-body-inner` → `BlockList` of `visibleItems` rendering ThinkingBlock / Markdown / ActivityRun / ToolCall / NotificationCard + debug rows.

Animations: `.tf-head` color base/ease-out; `.tf-car` rotate 90° base/ease-out; `.tf-body` grid-rows base/ease-out. Same inter-block margin matrix as ChatPane (314–406). Wide-table container rules (417–441).

### 4.6 `WorkingIndicator.vue` (97)

Props `label`, `idle`. Renders a Kimi "face" (`.wi-face` accent pill with two eyes) + optional `.wi-label`. Animations: `.wi-eyes wi-glance 2.4s var(--ease-in-out) infinite` (0→-2px→+2px→0); `.wi-eye wi-blink 2.4s ...` (scaleY 1→0.15); `.wi-label wi-breathe 1.6s ...` (opacity 1→0.45). `.idle` disables eye animations. Reduced-motion disables all. Used in ChatPane `sending-placeholder` (1645–1647), label = `workingLabel` (438–456) which switches among `workingRetry`, `steerSending`, `steerWaiting`, `steerInjected`, `working`, `requesting`.

### 4.7 `JumpToBottomPill.vue` (60)

Props `show`; emits `click`. `<Transition name="jump-pill">` → `.jump-pill` button with `arrow-down` icon + `t('conversation.backToBottom')`. Transition (51–59): opacity + transform base/ease-out; enter-from `translateX(-50%) translateY(8px)`.

### 4.8 `MessageTime.vue` (32)

Prop `time`. Renders `.msg-time` = `formatMessageTime(time, t('conversation.yesterday'))`. Styled 22px min-height, muted, opacity 0.7.

### 4.9 `StatusGlyph.vue` (43)

Prop `status: 'pending'|'run'|'done'|'fail'`. `run` → Spinner; `pending` → `circle-empty`; `done` → `circle-check-filled`; `fail` → `close`. Colors: run = text, done/pending = `--color-fill-4`, fail = danger. Exports `StatusGlyphStatus`. Used by `TodoTool`.

### 4.10 `RequestDebugRow.vue` (50)

Prop `debug: ConversationRequestDebug`. `summary` = `TTFT <ms> · <tps> tok/s · in <tokens> (cache N%) · out <tokens> · <finish_reason>` (10–23); `detail` = the timing/usage key-value pairs (title tooltip). Rendered as `.request-debug` monospace faint, ellipsized.

### 4.11 `HistoryRow.vue` (19)

Prop `state: Map`. `provide(HistoryStateKey, state)`; renders `.history-row` `flow-root` with a slot. This is the per-row state bucket for the windowed path.

### 4.12 `BlockList.vue` (50)

Generic `T`; props `items`, `itemKey`, `enabled`, `scope='items'`, `gap`. When `enabled`, wraps each item in a `HistoryRow` with `rowState(key)` (a per-row Map) and `role=list`/`listitem` + `aria-posinset/setsize`, optional `padding-top: gap(item,index)px`. Else renders a bare slot loop. Used heavily as `scope="visible-blocks"`, `scope="turn-fold"`, etc.

### 4.13 `TranscriptList.vue` (407)

The windowed transcript. Generic `T`; props `items`, `itemKey`, `scope`, `state`, `estimate`, `kind`, `tail=2`, `overscan=1.5`, `renderAll=false`. It talks to the injected `TranscriptScrollKey` host (`packages/app-client/src/composables/useTranscriptScroll.ts`) which owns the `LayoutModel` and scroll controller.

Key mechanics:

- `syncModel` (61–75): diffs keys, prunes row states, pushes row descriptors `{key, estimate>=1, kind}` into the host model, bumps `modelRevision`.
- `computeView` (121–154): in follow mode keeps rows from `bottom` forward with overscan (`max(400px, viewport*overscan)`; touch uses 3×), protected by interaction/requested rows; anchored mode keeps the anchor row; `navigateToTurn` centering; calls `model.range(top, top+viewport, { overscanPx, tail, protected })`. Returns slots with `gapBefore` and a trailing spacer flag.
- Spacer height management (`spacerHeights`/`writeSpacers`/`setHeight`, 200–242).
- `refresh` (177–198) has a cascade limiter (`MAX_CASCADE=8`) that defers to the next frame.
- `protectInteraction` (296–320): keeps any row that contains the focused element or a selection endpoint; drives `refresh`.
- `reveal(key)` (326–332) → host.navigate `{align:'start'}`; `release()`; `navigateTo` focuses the row.
- Watches: items → sync model + view; items in follow mode → `host.sync()`; `renderAll` → refresh. `measureFresh` measures freshly-mounted rows.
- Row state scopes limited to `ROW_STATE_SCOPES=4` (32–38).

Template (382–395): `.transcript-list` → `.transcript-measure` → slots; each slot is a `HistoryRow` (or a spacer for gaps), with prev/next navigation buttons (`historyPrevious`/`historyNext`) that are visually 1px until focused (`history-navigation:not(:focus)` fades in, 406) — a keyboard-only affordance.

### 4.14 `VirtualList.vue` (140)

Generic fixed-size virtualizer used by the TOC. Props `items`, `itemKey`, `itemSize`, `gap`, `enabled`, `overscan`, `scrollRoot`. Computes a visible window from `viewport` (top/height), keeps `pinned`/`focused` keys, emits spacer heights for the gaps and trailing space. `reveal(key)` pins, `release()` unpins. `watch(keys)` preserves scroll position across model shifts.

### 4.15 `CronNotice.vue` (134)

Props `text`, `cron?`, `turnId?`, `createdAt?`. Renders a right-aligned `.cn` with a `.cn-head` (`clock` icon + `title` = `cron.missed`/`cron.fired` + schedule + status detail; `title` attr = `cron.job`), an optional `.cn-bubble` with the prompt, and `MessageTime`. `.cn-head.error .cn-head-ico` danger. Tooltip on head.

### 4.16 `GoalNotice.vue` (142)

Props `text`, `turnId?`, `createdAt?`. `expanded` history-key `'goal:prompt:open'`. `.gn-head` (`target` icon + `conversation.goal.continuation`), `.gn-bubble` with an eye toggle (`IconButton`, label `conversation.goal.hidePrompt`/`showPrompt`) + `conversation.goal.bubble`, and an optional `<blockquote class="gn-quote">`. Toggle calls `pinScroll`. `MessageTime` at the bottom.

### 4.17 `NotificationCard.vue` (382)

Props `items: TaskNotification[]`. `openKeys = useHistoryState('notification:open', new Set())` (26). Renders one `ToolDisclosure`-style row per notification with leading icon (`robot` for subagent, else `terminal`), status title, subject/description, duration, and expandable panels (`OutputPanel` of the output preview + a `<dl>` of fields). `QuestionNotificationCard` is used for question receipts. Rendered from ChatPane's `notification` render block (1539) and TurnFold (237).

### 4.18 `TaskNotification` variants

Helpers imported from `@moonshot-ai/app-core/client`: `notificationStatus`, `notificationVariant`, `stockNotificationDisplay`, `cleanNotificationRest`, `splitNotificationWallTime`, `formatNotificationDuration`, `isStockNotificationTitle`, `compactNotificationOutputPath`. Variant `warn` → warning notice; `err` → error; `killed` → cancelled.

---

## 5. Diff: `DiffView.vue`, `TurnDiffPanel.vue`, `TurnFilesSummary.vue`

### 5.1 `DiffView.vue` (690)

Props: `changes[{path,status}]`, `gitInfo{branch,ahead,behind}|null`, `fileDiff?`, `fullTexts?`, `emptyFile?`, `selectedDiffPath?`, `fileDiffLoading?`, `mode='full'|'list'|'detail'`, `hideBack`, `stale`, `refreshing`, `cwd`, `roots`. Emits `open[path]`, `back`, `refresh`, `openFile[path]`, `selectRoot[root]`.

- `badgeKind` (46–59) maps status→kind; `BADGE_GLYPH` (61–71): M/+/−/→/C/I/·/?; `.badge.<kind>` color classes (588–596).
- `renderDetail` (90–92): `mode==='detail' || (mode==='full' && showingDiff)`.
- `buildTree`/`flatTree` (124–177) build the directory tree; `collapsedPaths` tracks expansion; `toggleFolder` (179–187); indent via `--tree-base-indent`/`--tree-indent-step` (189–198, 487–491) with `repeating-linear-gradient` guides (535–548).
- `viewMode` list|tree persisted via `loadDiffViewMode`/`saveDiffViewMode` (109–114).
- `codeWrap` resets when the selected path changes (96–97).

Template:
- **Detail** (203–263): `PanelHeader` (title = selectedDiffPath, back button, refresh button hidden except when stale, wrap toggle, open-file), body `Transition name="diff-content" mode="out-in"` between loading spinner (`diff.loading`), `HighlightedCode :lines line-numbers` (256–257), and empty (`diff.emptyFile`/`diff.noDiff`). `.dv-detail-body.dim` when refreshing.
- **List/tree** (266–370): header has `FileTreeRootSelect` OR branch info with ahead/behind, `formatFileCount`, and a `SegmentedControl` (`diff.list`/`diff.tree`). List rows `.ch-row` (badge + right-truncated `fpath`); tree rows `.tree-row` with folder toggle, badges, `TransitionGroup name="tree-collapse"`. Empty states `diff.clean` (with check) / `diff.empty`.

Animations: `diff-content` (654–661) opacity base/ease-out; `tree-collapse` (500–518) animates `block-size` (base/ease-out) + `opacity` (fast) + `translateY(-3px)`; `.tree-node` uses `interpolate-size: allow-keywords` (498).

### 5.2 `TurnDiffPanel.vue` (171)

Props `change: TurnFileChange`, `daemonTurnId?`, `sessionId?`, `cwd?`. Emits `openFile[path]`.

- Injects `FetchTurnFileContentKey`; on `[daemonTurnId, change, sessionId]` (watch 41–102): fetches `start` and `end` file contents in parallel, bails on binary or beyond `MAX_TURN_DIFF_CHARS`, then spins a **web worker** `new Worker(new URL('./turnDiff.worker.ts', import.meta.url), {type:'module'})`, posts `{before,after}`, receives `{lines, unavailable}`. Cleans up the worker on unmount/change. `logWarn('turn file diff unavailable', {reason,…})` records failure reasons (`fetcher_missing`, `turn_id_missing`, `snapshot_missing`, `binary_snapshot`, `character_limit`, `empty_diff`, `exception`).
- `watch(trueDiff)` scrolls the body to the first changed line minus 3 (34–40).
- Template (111–142): `PanelHeader` (title = displayTitle, raw path tooltip, wrap toggle when `hasDiff`, `HtmlOpenActions` when `.html`, open-file), body → `HighlightedCode` (no line numbers, wrap) / spinner (`turnFiles.rebuilding`) / unavailable (`turnFiles.diffUnavailable` + open-file button).

`turnDiff.worker.ts` (13 lines): single `onmessage` running `buildWholeFileDiffLines(before, after, cb, 20_000)` and posting `{lines, unavailable}`.

### 5.3 `TurnFilesSummary.vue` (332)

Props `changes`, `turnId`, `daemonTurnId?`, `sessionId?`, `cwd?`, `interactive=true`, `expected?`. Renders a `Card`:
- Head: pencil icon, title (`turnFiles.titleOne`/`titleOther` with count), total `+add/−del` and a `.diffbar` (two flex-grow segments add/del) (117–125).
- List `ul.tf-list`: skeleton rows when `loading` (`expected !== undefined && changes.length===0`), else up to `PREVIEW_COUNT=3` rows (or all when expanded) each a button/span `.tf-file` (base + rtl-truncated dir) with `+/−` stats. Hover underlines the base/dir.
- Foot: `.tf-more` toggle (`showLess`/`moreOne`/`more` with count), `aria-expanded`, chevron rotates 180° when open (`--duration-base`).
- `expanded = useHistoryState('files:expanded', false)` (55). Rows open the turn diff via `panelApi.openTurnDiff`.

---

## 6. Media

### 6.1 `MediaRail.vue` (53)

Props `attachments`, `label`; emits `activate[attachment, img]`. Renders `.media-rail` role=list of `MediaThumb size="rail"` for image/video attachments. Horizontal scroll, hidden scrollbar.

### 6.2 `MediaThumb.vue` (420)

Props: `kind`, `name?`, `url?`, `thumbnailUrl?`, `fileId?`, `sessionId?`, `uploading`, `error`, `ordinal?`, `mentionable`, `mentionLabel?`, `removable`, `removeLabel?`, `size='default'|'composer'|'rail'`, `reorderable`, `dragging`. Emits `activate[img]`, `mention[]`, `remove[]`.

- `onActivate` (36–40) blurs then emits the inner `img`.
- `accessibleLabel` (49–56) appends `uploading`/`uploadFailed` status.
- Renders thumbnail (`thumbnailUrl` img) / `VideoRailPreview` (remote video) / `AuthMedia` (image or local) / placeholder tile; a centered badge (spinner / info icon on error / play icon for video).
- Dock (`107–142`): ordinal chip, and on hover/focus (composer size) an actions overlay with mention (`@`) and remove (trash) buttons.

Animations: `.media-thumb-btn` border-color fast; `.media-thumb-dock.has-tools::before` scrim opacity fast/ease-out (base on hover); `.media-thumb-actions` opacity fast/ease-out; `.media-thumb-tool` background/transform fast; `:active` scale(0.96); ordinal opacity fast. Touch variant makes the dock buttons always visible at `--touch-target-min`. Reduced-motion disables dock/actions/ordinal transitions.

### 6.3 `MediaLightbox.vue` (456)

Props `media`, `originImg?`, `images?`, `index?`; emits `close`. Two modes:
- **Image**: delegates to `openImagePreview({api, images: gallery, index, thumbImg, labels, onOpen, onClose, onSlideChange, onImageContextMenu})` (270–294) and only renders a floating close button plus an optional context menu.
- **Video/other**: renders a real modal (`Teleport to body`), focus trap (`onKeydown` 226–247 with `FOCUSABLE` list), `openDialogCount` bookkeeping, `.media-lightbox-card/frame/name`, `AuthMedia`.

Context menu (355–369) `Menu` with: `copyImage`, `copyPath` (v-if hasPath), `saveAs`, `reveal` (canReveal), `openDefault` (canOpenDefault). `copyImage` uses the Clipboard API then falls back to a canvas PNG. `saveAs` downloads a named file (`fileNameFor`). Errors push `warningsStore.pushWarning`. Keyboard: Escape closes, Tab traps, ArrowUp/Down/Home/End move the menu focus. `menuStyle` clamps to viewport.

### 6.4 `VideoRailPreview.vue` (26)

Props `fileId`, `sessionId?`. Uses `useVideoRailPreview` → `<img>` of the generated thumbnail.

`useVideoRailPreview.ts` (49): IntersectionObserver with `rootMargin:'200px'`; fetches up to 2 MiB prefix, `createVideoThumbnail`, aborts on unmount.

### 6.5 `AuthMedia.vue` (113)

Props `url`, `kind`, `alt?`, `fileId?`, `sessionId?`, `mediaClass='u-img'`, `controls=true`, `muted`. When `fileId` is set, lazily resolves a blob (session vs file blob) via IntersectionObserver (`rootMargin:'200px'`), creates an object URL, revokes on resolution/unmount; `is-resolving` hides the img. Renders `<video>` or `<img loading=lazy>`.

---

## 7. TOC — `ConversationToc.vue` (484)

Props `items: ConversationTocItem[]`, `sessionId?`, `activeTurnId`, `mobile?`, `sessionLoading?`, `tableExpanded?`, `windowHistory?`. Emits `select[turnId]`.

- `ConversationTocItem = { id; role; no; title }` (8–13), built in ConversationPane (419–428) from user turns with `turnTocTitle`.
- Layout constants: `RAIL_ROW_HEIGHT=8`, `DIRECTORY_ROW_HEIGHT=36`, `DIRECTORY_ROW_GAP=4`, `EXPANDED_WIDTH=260`, `MIN_EXPANDED_WIDTH=160`, `RIGHT_INSET=12` (37–42).
- `visible` (221–223): `!mobile && !sessionLoading && items.length > 2`.
- Rail: a `VirtualList` of `.toc-row` buttons each with a `.toc-bar` whose scale is `barScale(id)` = `1 + 2.5*proximity^1.5` where proximity is distance-to-hover/3 (140–145). Hover/`mousemove`/focus call `highlightItem` (178–196) which sets `hoveredId`, opens the directory, and updates `railWavePosition`. `scrollFromRail` (123–134) wheel-scrolls the panel list.
- Directory panel: a `Card.toc-directory` with `.toc-list` of `.toc-entry` rows each a `.toc-link` button (`tocId`, `aria-current`). `VirtualList` virtualizes when `items.length>80` (`virtualDirectory`, 58).
- Collapse: `openDirectory`/`closeDirectory` (160–176); closes on `mouseleave`, blur-to-outside (`clearPreviewOnBlur`), `Esc`, and session change.
- `measure()` (206–219) computes available width from the parent (minus 44 + right inset), `fits`, and `panelHeight` (`max(80, min(360, parentHeight-160, parentHeight*0.7))`).
- Active tracking: `watch(activeTurnId)` (245–259) reveals the active item in the panel (when open and not manually browsing) or in the rail (when collapsed), re-centred.
- `syncRail` (78–97) scrolls the rail so the nearest visible directory entry stays centered.
- Scroll-shadow guards: `::before`/`::after` gradients shown via `.can-scroll-up`/`.can-scroll-down` (400–421).

Animations: `.toc-bar` `transform var(--duration-base) var(--ease-out)`, scaleX up to 3.5 on focus; `.toc-directory` `toc-directory-in var(--duration-fast) var(--ease-out)` (from `translateX(-space-1)`); gradient overlays opacity fast. Reduced-motion disables. `.toc-clipped` hides the whole TOC (visibility:hidden) when it does not fit or a wide table is open.

---

## 8. TranscriptSearch — `apps/desktop/src/renderer/components/chat/TranscriptSearch.vue` (461)

Props `pane: HTMLElement|null`, `reveal: (range: Range)=>void`, `mobile?`; emits `close`.

- Timings: `SEARCH_DEBOUNCE_MS=800`, `MUTATION_DEBOUNCE_MS=400`, `STREAM_REFRESH_MAX_WAIT_MS=1500` (26–28).
- State: `query`, `searching`, `matches: Range[]`, `current`, `ringRects`.
- `runSearch` (133–180): debounced; uses `collectMatchRanges(root, query)` (root = `.chat` inside the pane) → `{ranges, truncated}`; highlights via `setSearchHighlights(ranges, current)`; on `reveal==='first'|'backward'` picks the first in-view match and calls `revealMatch`.
- `firstMatchInView` (182–190): first range whose last rect bottom ≥ pane top.
- Highlight rectangles: `updateRings` (62–80) converts the current range's `getClientRects()` to coordinates relative to the pane (accounting for scroll), used by `Teleport to pane` `.tsearch-rings > .tsearch-ring` boxes (337–341, styled 448–460). Ring thickness `--p-findring-w`, color `--color-warning`.
- Keyboard: Enter steps (`step`, 199–203) or commits with Shift for backward; Escape closes; IME-aware.
- Re-scan observers (232–272): a `MutationObserver` on the pane (`subtree, childList, characterData, attributes:[inert,style,class]`) refreshes search on transcript mutation (ignoring its own ring overlays via `isIgnorableMutation`/`isRingOverlayMutation` 82–97), throttled to 400ms and forced every 1500ms during streaming; a `ResizeObserver` on the pane + `.content-wrap` re-runs `updateRings`; pane scroll re-runs after 120ms.
- Counter label (39–45): `conversation.search.noResults` / `results` / `resultsCapped` with `{current,total}`.
- Track: `search_opened` (ConversationPane), `search_executed` with `result_count_bucket` (126–131, 155–160).

Template (287–342): `.tsearch` `role=search` (Esc handler) → `.tsearch-main` (search icon, input `conversation.search.placeholder`, spinner while searching, separator, close IconButton `conversation.search.close`) → `.tsearch-foot-wrap` (grid), `.tsearch-foot` (prev/next IconButtons disabled when total 0, `.tsearch-count` role=status) → teleported rings.

Animations: `.tsearch` `kimi-card-in var(--duration-slow) var(--ease-out)`; focus ring `::after` opacity `--duration-slow var(--ease-in-out)`; `.tsearch-foot-wrap` `grid-template-rows 0fr→1fr var(--duration-slow) var(--ease-out)`.

---

## 9. Tool-call renderers — `packages/app-components/src/chat/tool-calls/**`

### 9.1 Registry — `toolRegistry.ts` (83)

`resolveToolRenderer(tool, {notifyUserEnabled})` (29–82), evaluated in order:

1. `isBrowserTool(tool)` (`name === 'mcp__desktop_browser__run'`) → **BrowserTool**.
2. `tool.media && status==='ok'` → **MediaTool**.
3. `switch (normalizeToolName(tool.name))`:
   - `bash` → BashTool
   - `read` → ReadTool
   - `edit` | `write` | `multi_edit` → EditTool
   - `grep` | `search` → GrepTool
   - `glob` | `ls` → GlobTool
   - `web_fetch` → WebFetchTool
   - `todo` → TodoTool
   - `task` → AgentTool
   - `agentswarm` → SwarmTool
   - `askuserquestion` → AskUserTool
   - `exitplanmode` → PlanTool
   - `creategoal` | `getgoal` | `setgoalbudget` | `updategoal` → GoalTool
   - `waitfor` → WaitForTool
   - `tasklist` | `taskoutput` | `taskstop` → BackgroundTaskTool
   - `croncreate` | `cronlist` | `crondelete` → CronTool
   - `notifyuser` → (status error || !enabled) ? GenericTool : NotifyUserTool
   - `skill` → SkillTool
   - `select_tools` → SelectToolsTool
   - default → GenericTool

`normalizeToolName` (`packages/app-core/src/lib/normalizeToolName.ts` 39–42) lowercases, replaces spaces/dashes with `_`, and applies `NAME_ALIASES` (2–37): e.g. `shell|run|exec→bash`, `ripgrep|rg→grep`, `find→glob`, `fetch|webfetch→web_fetch`, `list→ls`, `agent|subagent→task`, `websearch→search`, `create_goal→creategoal`, `task_list→tasklist`, etc.

### 9.2 `ToolCall.vue` (68) — dispatcher

Props `tool`, `mobile`, `resolveFilePath`, `resolveImage`. `Renderer = resolveToolRenderer(...)`. `forwardsResolver` is true only for NotifyUserTool/PlanTool (26), so most renderers do **not** receive the file-path resolver. Preserves scroll positions of `.op/.hl-code/.tp-body.scroll` surfaces across remounts via `historyState` (30–53). Renders `<component :is="Renderer" …>` and forwards `open-media`/`detach`.

### 9.3 `ToolDisclosure.vue` (304) — the row shell

Props `status: 'running'|'ok'|'error'|'suspended'|'cancelled'`, `open`, `expandable`. Emits `toggle`. `toggle()` tracks `ui_element_toggled {element:'tool_call'}` and pins scroll (23–29). `chevronLabel` = `tools.disclosure.collapse`/`expand`.

Template (36–73): `.tool-line` `{open, expandable, err}` → `.tl-head` (`.tl-ic` leading slot, `.tl-main` → `.tl-lead` (default slot + `.tl-car` chevron button) + `.tl-tail` (trailing slot + status glyph: close icon for error/cancelled, `StatusDot` suspended/running)) → `.tl-body` (`:inert`) → `.tl-body-inner` (dotted left rule via gradient) → `.tl-body-content` (body slot).

Animations (75–208): `.tool-line` `margin-top base/ease-out`; `.tl-car-ic` rotate 90° base/ease-out; `.tl-body` grid-rows base/ease-out; `.tl-body-inner` dotted vertical rule. Slotted style hooks: `.tl-name/.tl-dim/.tl-faint/.tl-mono/.tl-file/.tl-chip/.tl-add/.tl-del/.tl-pill` (214–303).

### 9.4 `ToolPanel.vue` (133)

Props `title`, `meta`, `copyText`, `flush`, `scroll`, `compact`. Head (slots `head`/`actions`) + a copy IconButton (`common.copy`, flips to check for 1500ms). Body slot; `.tp-body.scroll` capped at `13lh` with `overscroll-behavior:contain`. Background `--color-fill-1`, radius `--radius-md`. Card used by nearly every tool. `.tp-body :deep(.hl-code)` uses `--content-font-size`/`1.571`.

### 9.5 `OutputPanel.vue` (42)

Props `lines?`, `emptyText?`. `.op` monospace pre-wrap, `max-height: 12lh`, scroll, ligatures off; `.op-empty` italic faint.

### 9.6 `toolArgs.ts` (50)

`parseArgRecord` (partial JSON), `argFallbackText`, `str`, `num`, `argFilePath` (`path|file_path|filePath|filename`), `pathDirname`, `urlHost`.

### 9.7 `BashTool.vue` (221)

Header: `terminal` icon, `tools.label.bash`, command (`tl-mono`) when collapsed. Trailing: detach "pip" button when a detachable task exists (`ResolveDetachableTaskKey`), timing chip. Body: two `ToolPanel`s (flush+jump) — a command panel (`HighlightedCode path="command.bash"`, wrap toggle) and an output panel (`OutputPanel`, empty text `tools.output.waiting`/`tools.output.empty`). Open state history-key. `createCodeScrollbars` syncs the two scroll surfaces. `.bash-cmd` capped at `8lh+space-2`.

### 9.8 `ReadTool.vue` (95)

Header: `file-text`, `tools.label.read`, clickable filename (opens the file in the panel at `startLine`), `:start-end` range chip (`tl-faint`), line count (`tools.chip.lines`). Body: `ToolPanel` with `HighlightedCode` (code + line numbers) once `everOpened`, else `OutputPanel` (`tools.output.waiting`). Parses output via `parseReadOutput`.

### 9.9 `EditTool.vue` (155)

Header: `file-plus`(write)/`pencil`(edit), `tools.label.write`/`edit`, filename/`+add/−del` when collapsed, "created" chip for writes without stats. Body: `ToolPanel flush scroll` with a head of dirname+filename+stats and `HighlightedCode` of the edit diff or the written content (`showDiff`/`showContent`), else `OutputPanel`. Uses `buildEditDiffLines`/`buildWriteContent`/`diffStats`. `DIFF_PREFIX` maps add/del/context/hunk for copy text (52–62).

### 9.10 `GrepTool.vue` (149)

Header: `search`, `tools.label.grep`/`search`, pattern (`tl-mono`), scope (`tl-faint`), result chip (`tools.chip.results`). Body: for content search, a `.match-list` of clickable `.match-row` (path:line + text) opening the file at that line; else `OutputPanel`. Matches parsed by regex `^(.+?):(\d+)[:-](.*)$` (44).

### 9.11 `GlobTool.vue` (113)

Header: `tree-view`(glob)/`list`(ls), pattern/dir, file count chip. Body: `.file-list` of clickable `.file-row` opening each path; else `OutputPanel`.

### 9.12 `WebFetchTool.vue` (51)

Header: `globe`, `tools.label.web_fetch`, host (`urlHost`). Body: `ToolPanel` titled host, meta url, copy url, `OutputPanel`.

### 9.13 `TodoTool.vue` (138)

Header: `check-list`, `tools.label.todo`, current item (`tl-dim`), `done/total`. Body: a `ToolPanel scroll` with a head (current + count) and a `.todo-list` of `.todo-row` each `StatusGlyph` + title; in-progress bold, done quaternary. Parses `todos`/`items` array (22–39).

### 9.14 `AgentTool.vue` (204)

Header: `sparkles`, `tools.agent.backgroundAgent`/`foregroundAgent`, `done/1`. Trailing detach button. Body (`expandable`, default expanded true): a `.ag-card` (button when an agent target exists) with `robot` avatar, title (description / subagentType / tool label), model line (`agentType · model · effort`), and a running spinner. Opens the agent detail panel.

### 9.15 `SwarmTool.vue` (560)

Header: `sparkles`, `toolLabel`, description, `done/total`. Body: a head `ToolPanel` (avatar + title + headerMeta + count), then a scrollable `.sw-members` list of `.sw-member` rows (`.sw-row` button when operable): name, phase state (spinner/icon + label via `ROW_STATUS_KEYS`), 2-digit index, chevron; expandable `.sw-body` detail; edge fade overlays driven by scroll state; fallback output or `tools.swarm.waiting`. Rows open agent panels or expand. `openRows` history-key. `buildSwarmCardRows` + `parseSwarmResult` drive phases. Row states: running/queued/suspended/error/cancelled/finished (215–248) with icons `clock/pause/alert-triangle/close/circle-check`.

### 9.16 `AskUserTool.vue` (176)

Three render modes:
- Recognized+ok+dismissed/unanswered → flat `.ask-receipt.rc-flat` text.
- Recognized+ok → `AskAnswerReceipt` (tool-call styled disclosure of question/answer rows).
- Else (running/background/error) → `ToolDisclosure` with `help-circle`, `tools.ask.background` or label, summary and chip (`tools.ask.waiting|dismissed|answer(s)`), body shows the question list (background) or raw output.

Parse helpers in `askUserToolParse.ts` (136): `parseAskBackground`, `parseAskInput`, `parseAskOutput`, `answerFor`, `resolveAnswer` (option labels → indexes, `opt_<q>_<o>` ids, "other" text).

### 9.17 `PlanTool.vue` (128)

Header: tool glyph, `toolLabel`, review-state label (`tools.plan.review.<state>`), timing. Body: `ToolPanel scroll` (copy = plan.plan) with a head path button (opens file with plan content), `.plan-content` Markdown, else `OutputPanel` (`tools.output.empty`); plus a `.plan-review` block (selectedOption / feedback).

### 9.18 `GoalTool.vue` (116)

Header: `target`, `toolLabel`, headline (objective for create / status label for update / budget for setBudget), active chip. Body: `ToolPanel scroll` with `.goal-block` (objective + criterion) and `OutputPanel` (filtered for `updategoal`). Budget units: turns/tokens/milliseconds/seconds/minutes/hours.

### 9.19 `WaitForTool.vue` (182)

Header: `clock`, `toolLabel`, headline (waiting task/any, finished description, timed-out, etc.), chip (waited/timing). Trailing Badge: `timed_out`→warning, completed→`statusBadgeVariant` (success/danger/warning/neutral). Body: `ToolPanel scroll` with a `.wf-fields` `dl` of 10 possible fields and an optional `OutputPanel` of the preview. Uses `parseWaitForResult`.

### 9.20 `BackgroundTaskTool.vue` (167)

Glyph `list`/`stop`/`file-text` per kind; header subject + chip; body `ToolPanel scroll` — a `.bt-list` of tasks (list mode), a `.bt-fields` `dl` (read/stop), truncated note, and `OutputPanel`. `DETAIL_FIELDS` = status/kind/command/pid/exit_code/subagent_type/model/reason/stop_reason/output_path (57).

### 9.21 `CronTool.vue` (182)

Header: tool icon, `toolLabel`, summary. Body `ToolPanel scroll`: a `.cron-fields` `dl` (create/delete result: id/cron/schedule/prompt/recurring/nextFireAt), else `.cron-list` of `.cron-job` rows (list mode), else args; `OutputPanel` when unparsed. Uses `parseCron*Result`, `humanizeCronSchedule`, `formatZonedDateTime`, `toolSummary`.

### 9.22 `NotifyUserTool.vue` (89)

Header: `.pg-dot` (accent dot with a soft ring), title (`parseNotifyUserArgs().title` or `tools.notifyUser.posting`). Trailing time chip. Body: Markdown message. `open` is `userChoice ?? isLatest` where `isLatest` uses `LatestNotifyToolCallIdKey` — the newest notify row is expanded by default. Class `.progress-row`.

### 9.23 `SkillTool.vue` (63)

Header: `bolt`, `tools.label.skill`, summary, timing. Body: `ToolPanel` (title skillName, copy args) with args text or full summary; error output only.

### 9.24 `SelectToolsTool.vue` (149)

Header: `tool`, summary (running/loaded/alreadyAvailable/unknown/failure/empty/fallback), requested names while running. Body: `ToolPanel scroll` with a `.sts-fields` `dl` (requested/loaded/alreadyAvailable/unknown) and raw notes. Parse in `selectToolsTool.ts` (63): `parseSelectToolsNames`, `parseSelectToolsResult` (`Loaded:`/`Already available:`/`Unknown tool:` lines).

### 9.25 `GenericTool.vue` (99)

Header: `v-html` glyph (`toolGlyph`), `toolLabel`, `toolSummary`, chip or timing. Body: `ToolPanel scroll` with a `.gt-fields` `dl` (`computerUseArgFields`), full-summary args, and `OutputPanel`.

### 9.26 `MediaTool.vue` (155)

Rendered when `tool.media && status==='ok'`. `.media-tool` with a title (path · mimeType · bytes · dimensions), an image button (opens lightbox on click, `openMedia{media, originImg}`), a video button (static tile + play badge when remote, else `AuthMedia`), or an `<audio controls>`.

### 9.27 `BrowserTool.vue` (56) + browser/*

BrowserTool header: glyph (`browserToolGlyph().icon`, class `tl-chip` when a "quiet" op else `tl-name`), presentation label/detail, trailing receipt thumb + timing. Body: `BrowserToolDetails` (only when open).

`browserToolPresentation.ts` (372):
- `actions` map (35–75): every `page.*`/`tab.*`/`browser.*` operation → a short action key (`e.g. 'tab.navigate'→'navigate'`, `'page.visual.click'→'click'`). `browserToolAction` (288–296) derives the key and special-cases create_tab-with-query→search, set_checked false→uncheck, double-click/right-click.
- `dataByTool`/`dataById` caches parse results (122–161); `browserToolData`, `browserToolReceipt` (validates `r-<12hex>`), `browserToolFailed`, `browserToolTab`.
- `icons` map (274–281) and `quietOperations` (283–286) → `browserToolGlyph`.
- `browserToolPresentation` (312–366) computes the label/detail per action, e.g. search→query, navigate→host, type/fill→`tools.browser.textInElement`, press→keys, select→option, drag→from→to, scroll→direction, elements→count, inspectBrowser→tabs count. Label key `tools.browser.actions.<action>.<phase|status>`.
- `browserToolContexts(turns)` (189–265) is the big pre-pass that walks all browser tool calls, tracks pages/tabs/elements/shots, and produces per-tool `BrowserToolContext {sessionId, element, page, url, address, title, previousTab, shot}` used for labels and shots.
- `browserApprovalPresentation` (369–372).

`browserToolView.ts` (572): builds `BrowserToolView { operation, sections, rest, resultUnreadable }`. `BrowserSection` union (72–88): error / request / receipt / result / shot / candidates / elements / text / table / page / tabs. `browserToolView(...)` (521–572) assembles: error, request facts, receipt, snapshot shot from context, candidate rows, elements section, text blocks, tables (history/downloads/deviceProfiles via `TABLES` 424–459), result facts, result shots (`visual`/`crop`), page section, tabs. `BrowserValue` union (4–16) covers text/code/url/keys/number/bool/duration/time/bytes/point/size/region/element.

`BrowserFacts.vue` (70): rows or chip layout of facts. `BrowserValueView.vue` (93): renders each `BrowserValue` type (text/code/url via `BrowserUrl`/keys via `Kbd`/element/geo/number). `BrowserTable.vue` (92): a table with auto-hidden blank columns, `states` cells, and `BrowserValueView` cells. `BrowserUrl.vue` (133): parses an http(s) URL into scheme/host/path/query chips + hash, with expand/collapse for long query params. `BrowserShot.vue` (209): a zoomable screenshot with absolutely-positioned box/point/arrow marks (SVG lines + arrowheads) and labels. `BrowserReceiptThumb.vue` (164): animates a zoomed crop of the receipt (row/frame variants) with a point dot / box ring; `useBrowserReceipt` (browserReceipts.ts 56) lazily reads base64 receipts (IntersectionObserver, 96-entry cache). `BrowserReceiptView.vue` (58): full receipt shot or skeleton/missing note. `BrowserReceiptStrip.vue` (79): horizontal strip of ≥2 frame thumbs. `BrowserLiveEntry.vue` (88): a "view" button + live receipt thumb shown when the live browser view is hidden. `BrowserRetryRun.vue` (110): a ToolDisclosure folding a failed-and-retried browser action sequence, with a `tools.browser.retry.chip`. `BrowserFold.vue` (77): a simple disclosure with rotating chevron. `BrowserSources.vue` (402): the "sources visited" panel — a pill summarising visited/read pages + handled dialogs, expanding into grouped rows with favicons, tags, open-sidebar/external/copy actions.

Retry folding: `browserRetries.ts` (160) folds a recoverable failed browser call together with its later successful retry of the same intent into a single `BrowserRetryItem { tool, attempts, retries }`.

`browserActivity.ts` (343): `digestBrowserActivity` produces visited pages + action/operation counts; `browserHandledDialogs` extracts handled JS dialogs; `browserClauseProvider` supplies activity-summary clauses. `browserPages.ts` (86): URL normalization/keying and `BrowserPageTracker` (title trust tracking).

---

## 10. Dock, session-info, home, toggles

### 10.1 `ChatDock.vue` — `apps/desktop/src/renderer/components/chat/ChatDock.vue` (960)

Props (29–53): `interruptArmed`, `sessionPlans`, `dockPanel`, `bashTasks`, `subagentTasks`, `bashRunning`, `subagentRunning`, `todoDoneCount`, `hasDockWork`, `todos`, `pendingQuestion`, `questionBusyKind`, `pendingApproval`, `approvalBusy`, `mobile`, `statusNote`, `beforeSubmit`, `deferSubmitReset`, screenshot wiring. Emits `ComposerEmits & { answer, approval, 'toggle-dock-panel', 'close-dock-panel' }`.

- Pill labels (122–143): `dockTasks`/`dockBash`, running counts, `dockSubagent`, `todoProgressTitle done/total`, plan review label.
- Work panel (template 429–576): `<Transition name="dock-panel">` around `.dock-work-panel` (`:key=dockPanel`, `transformOrigin: panelOriginX 100%`), head per panel via `WorkPanelHead` (goal head has edit/pause/resume/cancel/close; plan head has open/power/close), body renders `TasksPane` / `SubagentGrid` / `TodoCard` / `GoalPanel` / `PlanPanel`. `panelOriginX` set from the clicked pill (174–183).
- Workbar (579–652): `WorkPill` for goal/plan/bash/subagent/todos with `data-pill`, `active`, collapsed class, and meta spans (`dw-running` with StatusDot, `dw-count`, goal status color).
- Pills collapse automatically: `measurePillCollapse` (337–370) uses `planDockPillCollapse` with measured pill widths/priorities; re-measured on label/font changes (379–389) and on dock resize.
- Question/Approval (653–677): teleported (`:to="pfcHost"`) `QuestionCard`/`ApprovalCard` inside `KeepAlive :max=1`; composer is hidden while a card is present (`hasPendingCard`).
- Composer (679–703): a `Teleport` into the panel host when the panel is expanded (focusComposer), keeping one line of input in the dock otherwise.
- Interactions: `onDocumentMouseDown` closes the panel on outside click (but not `.ui-pill`); `onDocumentKeydown` closes on Esc (IME/repeat/overlay guarded); `bodyScrolledUp` drives a top mask on the panel body; dock metrics published via `createDockMetricsPublisher` (312–314) and `ResizeObserver`.

Animations: `.dock-panel-enter/leave` (947–959): enter `opacity+transform base/ease-out`, leave `fast/ease-out`, from `translateY(--motion-panel-shift) scale(--motion-panel-scale)`. `.dock-workbar :deep(.ui-pill)::after` opacity base/ease-out for hover/active. `.dock-work-panel.body-scrolled-up .dock-work-body` mask-image fade. Dock `::before` gradient fade 48→72px.

Dock subcomponents (`packages/app-components/src/chat/dock/`):
- `WorkPill.vue` (19): `Pill` + Icon + slot + meta slot.
- `WorkPanelHead.vue` (86): icon + title + meta + actions; touch sizing rules.
- `TodoCard.vue` (78): empty state (`tasks.emptyTodo`) or `.tc-row` per todo with spinner/check glyph.
- `TasksPane.vue` (262): task rows with status glyph, name, meta, model/effort, duration, stop button; clickable rows open the agent.
- `SubagentGrid.vue` (263): card grid of subagents with number, name, description, model, status, duration, cancel button (opacity 0→1 on hover, base/ease-out).
- `GoalPanel.vue` (171): Markdown objective with an edit mode (`Textarea autosize`, save/discard, Enter saves, Esc cancels, error when > max length) + completion criterion.
- `PlanPanel.vue` (115): review rows + Markdown plan + path-only fallback/open, empty state (`planEmptyArmed`/`planEmptyIdle`).

### 10.2 `SessionInfoPanel.vue` (156)

Props `sessionId`, `mode`, `ctxUsed`, `ctxMax`, `modelId`, `running`, `tabs`, `available`. Renders an `<aside class="session-info is-sidebar|is-floating">` with `SessionInfoFolder` list (when `showFolders`, delayed 150ms while loading), `SessionInfoContext` (when the context inspector is enabled), and `SessionInfoTabs`. Sidebar width 280px; floating is absolute top-right with a card style and shadow. Observes/unobserves folders and context per session.

`SessionInfoFolder.vue` (183): per-folder section — heading with basename + optional Primary badge + chevron, loading skeleton, error/non-git states, or git info (branch line with ahead/behind, diff button with `+add/−del`, PR button with state chip `pr-open/merged/closed/draft`). `SessionInfoContext.vue` (116): collapsible heading (title, usage summary when collapsed, chevron rotate -90° when collapsed) wrapping `ContextSummaryBody`. `SessionInfoTabs.vue` (95): "opened tabs" section (first 5 + "more" when >5) and "available tabs" section; each a `.sit-link` with icon + name.

### 10.3 `ViewToggles.vue` (77)

`IconButton` terminal toggle (`terminal.open`/`close`, tooltip with shortcut) and, when no right panel is open, a "open panel" button (`panel.openPanel`, `panel-expand-right`). Toggles the native terminal store / right panel; tracks `session_menu_action {action:'togglePanel'}`.

### 10.4 `WorkspaceHome.vue` (161)

Props `workspaceName`, `workspaceRoot`, `workspaceDirs`, `workspaceHostId`. Renders `.ws-home` with a title row (`WorkspaceIcon` + name + host label), a dir list (first dir gets a Primary badge when >1), and actions (`OpenInMenu` when local + terminal toggle). Empty-draft hero heading.

### 10.5 `WorkspaceRecentSessions.vue` (145)

Props `sessions: Session[]`. Renders `.wrs-caption` (`conversation.recentSessions`), a `.wrs-row` per session (open/done icon, title, time, click → `client.selectSession`), and a `.wrs-more` footer (`conversation.viewMoreSessions`) opening the session-admin view.

### 10.6 `ChatHeader.vue` (542) — `apps/desktop/src/renderer/components/chat/ChatHeader.vue`

Props `sessionInfoEnabled`, `sessionInfoDisabled`. Emits `copyAll(onCopied)`, `copyFinalSummary(onCopied)`, `togglePin(id)`, `toggleSessionInfo`.

- Left `.ch-id`: DEV badge, workspace name, separator, session title (inline rename input `ch-rename` with Enter commit / Esc cancel / blur commit), tooltip title.
- Kebab `.ch-act-more` opens a session menu (native overlay menu via `registerBrowserOverlayMenu` if available, else a Vue `Menu` inside a `Transition name="menu-pop"`). Items (template 350–395): rename, pin/unpin, fork, separator, copy-all, copy-final-summary, copy-session-id, export, reload, (restore), (archive/mark-done). Copy items flip to a check via `copyFeedback` (1500–2000ms). Menu placement math in `toggleMenu` (138–177).
- Right: `ch-spacer`, `OpenInMenu` (local only), session-info IconButton (`:aria-pressed`, tooltip `header.hideSessionInfo`/`showSessionInfo`/`sessionInfoWideTable`), `ViewToggles`.
- Animation: `menu-pop` (519–534) enter base/ease-out, leave fast/ease-out, from `scale(0.97) translateY(--menu-pop-shift)`.
- CSS: header is a `container-type: inline-size` flex bar 48px tall, `-webkit-app-region: drag` on macOS; sidebar-collapsed padding transition `0.28s cubic-bezier(0.4,0,0.2,1)` (444–458); `@container (max-width:720px)` hides workspace/sep; hidden below 640px.

---

## 11. Animation & transition index (name → duration/easing → location)

| Name | Motion | Location |
|---|---|---|
| `kimi-card-in` | opacity + `translateY(8px) scale(0.995)`→rest | style.css 341–344; used by ActivityRun 277, ChatPane turn-failed 2094, QuestionCard 499, BrowserSources 269, BrowserLiveEntry 81 |
| `kimi-check-in` | `scale(0.4)`→`1.15`→`1` | style.css 345–351 |
| `.pill-enter/leave` | opacity + transform `0.2s ease` | ConversationPane 1515–1523 |
| `ws-pop` / `ws-pop-up` | `translateY(∓space-1) scale(0.99)`→rest | ConversationPane 1352–1359 |
| `.ws-chip-chev` | rotate 180° `--duration-base --ease-out` | ConversationPane 1313–1317 |
| `menu-pop` | enter base/ease-out, leave fast/ease-out; `scale(0.97)` | ChatHeader 519–534 |
| `dock-panel` | enter base/ease-out, leave fast/ease-out; `translateY(2px) scale(0.97)` | ChatDock 947–959 |
| `tf-body` / `ar-body` / `think-body` / `tl-body` | `grid-template-rows 0fr↔1fr` `--duration-base --ease-out` | TurnFold 296–305, ActivityRun 357–373, ThinkingBlock 192–203, ToolDisclosure 181–189 |
| chevrons (`.tf-car`, `.ar-car`, `.think-car`, `.tl-car-ic`, `.bfold-car`, `.bsrc-car`, `.sw-go`, `.u-text-toggle-car`, `.tf-more-car`, `.sic-chevron`, `.sif-chevron`) | rotate 90°/180° `--duration-base --ease-out` (fast/ease-out for session-info) | respective components |
| `think-breathe` | opacity 1→0.45→1, `1.6s --ease-in-out infinite` | ThinkingBlock 160–171 |
| `wi-glance`/`wi-blink`/`wi-breathe` | eyes + label, 2.4s/2.4s/1.6s infinite | WorkingIndicator 71–89 |
| `jump-pill` | opacity+transform base/ease-out, `translateY(8px)` | JumpToBottomPill 51–59 |
| `.sr-fade-leave` | opacity `--duration-slow` | ChatPane 2164–2169 |
| `.a-cpbtn` `.u-copy` `.u-edit` `.q-rm` | `opacity/color/background 0.12s` (some `.12s`) | ChatPane 2191, 2009, 2684 |
| `toc-directory-in` | `translateX(-space-1)`→0 fast/ease-out | ConversationToc 394–399 |
| `.toc-bar` | `scaleX(var(--toc-bar-scale))` base/ease-out | ConversationToc 371–383 |
| `tree-collapse` | `block-size base/ease-out` + opacity/translateY | DiffView 500–518 |
| `diff-content` | opacity base/ease-out (`mode=out-in`) | DiffView 654–661 |
| `.tsearch` / `.tsearch-foot-wrap` | `kimi-card-in slow`; grid rows slow/ease-out; focus ring slow/ease-in-out | TranscriptSearch 356, 419–426, 361–374 |
| `.media-thumb-dock/actions/ordinal/tool` | opacity/background/transform fast→base | MediaThumb 238–333 |
| `peek-enter-blink` | eyes `scaleY` 0.24s `--ease-in-out` (0.45s delay) | KimiMascotPeek 72–78 |
| `top-sentinel-btn` | color/border `0.15s ease` | ChatPane 2484–2491 |
| reduced-motion | global 0.001ms override (style.css 357–366) + per-component opt-outs | many |

---

## 12. i18n key inventory (interactive element → key → handler)

Notable keys and their handlers (abbreviated by file):

- ConversationPane: `conversation.newMessages`/`jumpToLatestAria` (scrollToBottom), `conversation.switchWorkspace`, `workspace.projectSearchPlaceholder`, `workspace.projectSearchNoResults`, `conversation.addWorkspace` (emit addWorkspace), `conversation.starting`, `conversation.undo`/`undoConfirm`/`undoTooltip` → onUndo/editMessage, `conversation.forkFromHere` → forkAssistantRun, `conversation.userMessage.expand|collapse` → toggleUserText, `filePreview.copy` → copyUserMessage/copyAssistantRun, `conversation.steer*` receipts, `conversation.viewSummary` → openCompaction.
- ChatPane footer/queue: `filePreview.copy`, `conversation.forkFromHere`, `composer.queueLabel`, `composer.queuePending{n}`, `composer.queueSteer[Mobile]`, `composer.editQueued`, `composer.queuedAttachments{n}`, `composer.remove`, `composer.queueDragTitle`, `conversation.loadOlder`/`loadingOlder`, `conversation.turnFailed[MaxSteps]`/`turnFailedResume`, `conversation.turnInterrupted`, `conversation.compacting`, `conversation.historyPrevious`/`historyNext`.
- Tools: `common.copy`, `tools.disclosure.expand|collapse`, `tools.output.waiting|empty`, `tools.chip.lines|results|files`, `tools.label.*`, `tools.agent.backgroundAgent|foregroundAgent`, `tools.ask.*`, `tools.plan.review.*|selectedOption|feedback`, `tools.goal.*`, `tools.waitfor.*`, `tools.bgTask.*`, `tools.cron.*`, `tools.notifyUser.posting`, `tools.selectTools.*`, `tools.browser.*` (actions/facts/columns/states/errors/retry/live/sources), `tasks.*` (dock labels, running, stop, toBackground, openDetail, emptyTasks/_Todo), `status.*` (goal statuses/labels, plan labels, time units).
- Header: `header.options`, `header.renameSession`, `header.pinSession|unpinSession`, `header.forkSession`, `header.copyAll`, `header.copyFinalSummary`, `header.copySessionId`, `header.copied`, `header.exportSession`, `header.reloadSession`, `header.reopenSession`, `header.archiveSession|markSessionDone`, `header.showSessionInfo|hideSessionInfo|sessionInfoWideTable`, `header.sessionInfo*Tabs`, `header.devBadge`.
- Diff/media/search: `diff.*`, `filePreview.refresh`, `conversation.wrapCode|unwrapCode`, `conversation.turnFiles.*`, `mediaPreview.*`, `model.close`, `composer.attachmentImage|Video|uploading|uploadFailed`, `conversation.search.*`.

---

## 13. CSS variable / token index (visual system used by these components)

Layout/color/space tokens referenced heavily: `--color-user-bubble-bg`, `--color-line`, `--color-line-strong`, `--color-hover`, `--color-selected`, `--color-well`, `--color-surface(-raised|-sunken)`, `--color-text(-muted|-faint|-on-accent)`, `--color-accent(-hover|-soft)`, `--color-danger(-soft|-bd)`, `--color-success(-soft|-bd)`, `--color-warning(-soft|-bd)`, `--color-done(-soft)`, `--color-diff-add-fg/-del-fg/-add-bg/-del-bg`, `--radius-xs/sm/md/lg/2xl/full`, `--space-*`, `--text-xs/sm/base`, `--ui-font-size*`, `--content-font-size`, `--code-font-size`, `--leading-*`, `--font-ui`, `--font-mono`, `--font-mono`, `--shadow-xs/sm/md/menu/xl`, `--z-sticky/raised/dropdown/modal/modal-dropdown`, `--p-hairline`, `--p-focus-ring`, `--p-ic-md/sm/dock`, `--icon-button-sm/xs`, `--touch-target-min`, `--panel-head-h`, `--read-max`, `--chat-*` gaps, `--p-menu-backdrop`, `--p-findring-w`, `--browser-shot-*`, `--browser-receipt-*`, `--browser-sources-*`, `--tool-target-*`/`--markdown-code-action-*` for wide tables.

---

*End of study.*
