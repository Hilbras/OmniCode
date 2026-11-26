# UI Study 04 — Chat Dock, Approvals, Questions, Task Panels

Source root: `/mnt/sda3/work/projects.old/cli/kimi-code/`
Everything below is source-derived (`.vue`/`.ts`/`.css`). Line numbers are 1-based and refer to the
files as they exist in the tree. CSS custom-property values live in
`packages/app-ui/src/style.css` (shared tokens) and `apps/desktop/src/renderer/style.css`
(app-specific). Keyframes are global in `apps/desktop/src/renderer/style.css`.

---

## 0. Token glossary (needed to read every animation below)

`packages/app-ui/src/style.css`:

- `--ease-out: cubic-bezier(0.16, 1, 0.3, 1)` (:501)
- `--ease-in-out: cubic-bezier(0.4, 0, 0.2, 1)` (:503)
- `--duration-fast: 120ms` (:504), `--duration-base: 160ms` (:505), `--duration-slow: 260ms` (:506)
- `--motion-panel-shift: 2px` (:518), `--motion-panel-scale: 0.97` (:519)
- `--radius-dock-pill: 10px` (:329), `--radius-2xl: 20px` (:327)
- `--p-scroll-seam-h: 18px` (:675), `--p-menu-backdrop: blur(24px) saturate(1.8)` (:492),
  `--p-card-backdrop: blur(12px)` (:493), `--shadow-input: 0 5px 16px -4px rgba(0,0,0,.07)` (:496)
- `--color-dock-panel-bg: color-mix(in srgb, var(--color-bg) 90%, transparent)` (:357)
- `--color-bg-translucent: rgba(255,255,255,.7)` (:225 light / :846, :947 dark)
- `--p-hairline: 0.5px` (:655; `1px` at :759 for hidpi)
- `--p-ic-dock: 18px` (:649), `--p-ic-sm: 14px` (:643), `--p-ic-md: 16px` (:644)
- `--p-chip-num: 20px` (:696), `--p-empty-ico: 28px` (:652)
- `--icon-button-sm: 26px` (:682), `--icon-button-xs: 20px` (:683), `--touch-target-min: 44px` (:687)
- `--p-focus-ring: 0 0 0 var(--p-focus-ring-w) var(--color-accent-soft)` (:625)
- `--leading-solid: 1` (:584), `--leading-caption: 1.4` (:588)
- `--menu-scroll-fade: var(--space-5)` (:392); `--p-content-max: 760px` (:700)
- `--space-05: 2px` (:247), `--space-1-5: 6px` (:249)
- `--color-attention:#ff9f0a` (:227), `--color-hover: rgba(0,0,0,.03)` (:188; dark `rgba(255,255,255,.05)` :815),
  `--color-user-bubble-bg:#f5f5f5` (:196; dark `#292929` :818), `--color-accent:#1783ff` (:198; dark `#1a88ff` :819)

App tokens `apps/desktop/src/renderer/style.css`:

- `--dock-card-top-clearance: 72px` (:182), `--question-card-body-min-h: 120px` (:187)
- `--safe-left/right: env(safe-area-inset-*)` (:174–176)

Keyframes `apps/desktop/src/renderer/style.css`:

```css
@keyframes kimi-card-in {                       /* :341 */
  from { opacity: 0; transform: translateY(8px) scale(0.995); }
  to   { opacity: 1; transform: translateY(0)  scale(1); }
}
@keyframes kimi-check-in {                      /* :345 */
  from { opacity: 0; transform: scale(0.4); }
  60%  { opacity: 1; transform: scale(1.15); }
  to   { opacity: 1; transform: scale(1); }
}
```

Reduced-motion global reset at `apps/desktop/src/renderer/style.css:356` forces
`animation-duration: 0.001ms !important` (incl. pseudo-elements).

---

## 1. ChatDock — `apps/desktop/src/renderer/components/chat/ChatDock.vue` (960 lines)

### 1.1 Props (`:29-53`)

| Prop | Type | Notes |
|---|---|---|
| `interruptArmed` | `boolean` | forwarded to Composer |
| `sessionPlans` | `Record<string, SessionPlan>` | source of `latestPlan` |
| `dockPanel` | `'bash'\|'subagent'\|'todos'\|'goal'\|'plan'\|null` | which panel is open |
| `bashTasks` / `subagentTasks` | `TaskItem[]` | pill + pane inputs |
| `bashRunning` / `subagentRunning` | `number` | live counts |
| `todoDoneCount` | `number` | |
| `hasDockWork` | `boolean` | gates the whole workbar |
| `todos` | `TodoView[]` | |
| `pendingQuestion` | `UIQuestion` | first of `questions[0]` (see ConversationPane) |
| `questionBusyKind` | `'answer'\|'dismiss'` | |
| `pendingApproval` | `{ approvalId; block: ApprovalBlock; agentName? }` | |
| `approvalBusy` | `boolean` | |
| `mobile` | `boolean` | toggles `align-mobile` vs `align-center` |
| `statusNote`, `beforeSubmit`, `deferSubmitReset`, `onCaptureScreenshot`, `screenshotShortcutKeys`, `screenshotShortcutUnavailable`, `screenshotShortcutFailureReason`, `onConfigureScreenshotShortcut` | pass-through to Composer |

### 1.2 Emits (`:55-60`)

`ComposerEmits & { answer: [questionId, QuestionResponse]; approval: [approvalId, {decision, scope?, feedback?, selectedLabel?}]; 'toggle-dock-panel': [panel]; 'close-dock-panel': [] }`.

`ComposerEmits` is defined at `packages/app-components/src/composer/Composer.vue:39-50`:
`submit`, `steer`, `steerQueued`, `command`, `interrupt`, `continue`, `focusGoal`, `pickModel`,
`login`, `configureModel`.

### 1.3 Setup / computed (`:62-172`)

- `useConfirmDialog()` → `{ confirm, isConfirmOpen }` (`:63`); `useAppearance()` → `fontScale` (`:64`).
- `client = useKimiWebClient()` (`:66`); `goal = client.goal` (`:68`); `planMode = client.planMode` (`:73`); `planArmed = client.planArmed` (`:74`).
- `goalEditing = ref(false)`; cleared when `dockPanel !== 'goal'` (`:70-72`).
- `panelApi = inject(panelApiKey)` (`:76`).
- `focusComposer` = panel expanded AND active tab type !== `'btw'` AND not `activeTabPurePreview()` (`:77-82`).
- `panelExpanded` = `panelApi.isExpanded()` (`:83`); `pfcHost` = `panelApi.pfcHost()` (`:84`).
- `hasPendingCard` = pendingQuestion || pendingApproval (`:85`).
- `goalStatusLabel` maps goal status → i18n `status.goalStatusActive|Paused|Blocked|Complete` (`:87-95`).
- `goalWallClockLabel` = `formatDuration(goal.wallClockMs, {h,m,s})` (`:97-105`).
- `todoAllDone` = todos non-empty && doneCount === length (`:118-120`).
- `hasToolTasks` = any bashTask kind `'tool'` (`:122`); `bashPanelLabelKey` = `tasks.dockTasks` if tool tasks else `tasks.dockBash` (`:123`).
- Pill labels: `goalPillLabel` ("Goal <status>") (`:125`); `bashPillLabel` ("<label> <n> running" when running>0) (`:126-130`); `subagentPillLabel` (`:131-135`); `todosPillLabel` ("Progress <done>/<total>") (`:136-138`).
- `latestPlan` = last of `Object.values(sessionPlans)` (`:139`); `planReviewLabel` = `tools.plan.review.<state>` (`:140-143`).

### 1.4 Methods

- `onGoalCancel` (`:107-116`): `confirm({title: status.goalCancel, message: status.goalCancelConfirm, confirmLabel: status.goalCancelConfirmYes, cancelLabel: status.goalCancelConfirmNo, variant:'danger'})`; on confirm → `client.controlGoal('cancel')`.
- `openLatestPlan` (`:145-149`): `panelApi.openFile({path, content?})`.
- Composer bridge methods `loadForEdit/insertQuote/insertPathMention/insertScreenshotAnnotation/addFiles/hasInsertableComposer/loadAttachmentsForEdit/restoreDraftEntries/focus/clearAfterDispatch/isEmpty` (`:185-235`) — thin delegates to `composerRef`.
- `onPillClick(panel, e)` (`:174-183`): if `pendingQuestion` return (pills inert while a question is pending); computes `panelOriginX` from the clicked pill box relative to the dock, then `emit('toggle-dock-panel', panel)`.
- `onDocumentMouseDown` (`:237-244`): click outside `workPanelRef` (and not on `.ui-pill`) → `emit('close-dock-panel')`.
- `onDocumentKeydown` (`:246-256`): Escape (not repeat, not IME, not defaultPrevented, not inside `.goal-editor`/`.terminal-host`, no open popup/confirm/overlay) → preventDefault+stopImmediatePropagation → close.
- `updateWorkBodyScrollState`/`onWorkBodyScroll` (`:261-268`): track `scrollTop>0` → `bodyScrolledUp` (drives the top mask).
- `measurePillCollapse` (`:337-370`): reads `offsetWidth` per `[data-pill]`, computes available width (clientWidth − padding), then calls `planDockPillCollapse`; applies new collapsed set with `nextTick(measurePillCollapse)` loop.
- `resetPillCollapse` (`:372-377`): clears sizes + `collapsedPills`, remeasures.
- `onDockResize` (`:391-394`): publishes dock height + remeasures pills.

### 1.5 Watchers / lifecycle

- `watch(dockPanel, …)` (`:272-297`, immediate): installs/removes document `mousedown`+`keydown` capture listeners; sets up a `ResizeObserver` on `workBodyRef` to re-evaluate `bodyScrolledUp`.
- `watch(pendingQuestion)` (`:299-304`): a new question force-closes the work panel.
- `watch(hasPendingCard)` (`:306-308`): `composerRef.closeOverlays()` when a pending card appears.
- `onMounted` (`:396-403`): `installImeCompositionLatch()`; `document.fonts.ready.then(resetPillCollapse)`; observes `dockRef` with `ResizeObserver(onDockResize)`; initial `onDockResize()`.
- `onUnmounted` (`:405-414`): removes listeners, disconnects both observers.

### 1.6 Dock metrics + pill collapse

- `publishDockMetrics = createDockMetricsPublisher({ setDockHeight: publishDockHeightPx })` (`:312-314`).
  - `createDockMetricsPublisher` (`packages/app-client/src/lib/dockMetrics.ts:17-28`) dedupes by height, calling sink only on change.
  - `publishDockHeightPx` (`dockMetrics.ts:5-7`) writes the shared `dockHeightPx = shallowRef<number|null>(null)` (`:3`).
- Pill priority (`:316-322`): `goal` = LIVE if goal active; `plan` = LIVE if `planMode`; `bash`/`subagent` = `dockTasksPillPriority(tasks)`; `todos` = LIVE if any `in_progress`.
  - `LIVE_PILL_PRIORITY = Number.MAX_SAFE_INTEGER` (`dockPills.ts:17`).
  - `dockTasksPillPriority` (`dockPills.ts:19-29`): LIVE if any task `state==='run'`, else max `Date.parse(completedAt ?? createdAt)`.
  - `DOCK_PILL_EXPAND_MARGIN_PX = 48` (`dockPills.ts:15`).
- `visiblePillKeys` (`:324-332`): push `goal` if goal; `plan` if planMode||latestPlan; `bash` if bashTasks; `subagent` if subagentTasks; `todos` if todos.
- `planDockPillCollapse` (`dockPills.ts:31-69`): keeps already-collapsed pills "held" while `dockWidth <= collapsedAt+margin`; if the row does not fit, collapses the single lowest-priority (ties → rightmost) pill and records `collapsedAt= dockWidth`. Re-evaluates one pill per measurement tick (the `nextTick` loop in `measurePillCollapse`). `expandedWidth` from measurement, `collapsedWidth` fallback chain (`:355-356`).
- `watch([pill labels, fontScale, key:priority join])` → `resetPillCollapse` (`:379-389`).

### 1.7 `defineExpose` (`:416`)
`loadForEdit, insertQuote, insertScreenshotAnnotation, insertPathMention, addFiles, hasInsertableComposer, loadAttachmentsForEdit, restoreDraftEntries, focus, anyPopupOpen, isEmpty, clearAfterDispatch`.

### 1.8 Template

Root (`:420-428`):
```
<div ref="dockRef" class="chat-dock"
  :class="[ mobile?'align-mobile':'align-center',
    {'has-popup': raisedForPanel, 'has-approval': !!pendingApproval && !pendingQuestion,
     'has-question': !!pendingQuestion } ]" @click.stop>
```
- `raisedForPanel = anyPopupOpen || dockPanel != null` (`:166`).

Work panel (`:429-577`):
```
<Transition name="dock-panel">
  <div v-if="dockPanel" :key="dockPanel" ref="workPanelRef"
     class="dock-work-panel" :class="[`panel-${dockPanel}`, {'body-scrolled-up': bodyScrolledUp}]"
     :style="{ transformOrigin: `${panelOriginX} 100%` }" @click.stop>
```
- `.dock-work-head` (`:439-547`) holds one `<WorkPanelHead>` per panel:
  - `bash` (`:440-445`): icon `terminal`, title `t(bashPanelLabelKey)`, meta "<bashRunning> running".
  - `subagent` (`:446-451`): icon `sparkles`, title `tasks.dockSubagent`, meta "<subagentRunning> running".
  - `todos` (`:452-457`): icon `check-list` when `todoAllDone` else `list`, title `tasks.todoProgressTitle`, meta "<done>/<total>".
  - `goal` (`:458-511`): icon `target`, title `status.goalLabel`, meta `goalWallClockLabel`. `#actions` slot:
    - `pencil` `IconButton` "Edit objective" (`status.goalEdit`) when `goal.status!=='complete' && !goalEditing` → `goalEditing = true` (`:466-474`).
    - `pause` `IconButton` `status.goalPause` when `status==='active'` → `client.controlGoal('pause')` (`:475-483`).
    - `play` `IconButton` `status.goalResume` when `status==='paused'||'blocked'` → `client.controlGoal('resume')` (`:484-492`).
    - `power` `IconButton` `status.goalCancel` → `onGoalCancel` (`:493-500`).
    - `close` `IconButton` `tasks.closePanel` → `emit('close-dock-panel')` (`:501-508`).
  - `plan` (`:512-546`): icon `file-edit`, title `status.planLabel`, meta `planReviewLabel`. `#actions`:
    - `external-link` `IconButton` `tasks.openPanel` when `latestPlan?.path` → `openLatestPlan` (`:519-527`).
    - `power` `IconButton` `status.workModeDismiss` when `planArmed||planMode` → `client.togglePlanMode()` (`:528-535`).
    - `close` `IconButton` `tasks.closePanel` (`:537-544`).
- `.dock-work-body` (`:548-575`) `ref="workBodyRef"` `@scroll="onWorkBodyScroll"`:
  - `bash` → `<TasksPane :tasks="bashTasks" :cancelling-task-ids="client.pendingTaskCancellations" @cancel="client.cancelTask($event)">` (`:549-554`).
  - `subagent` → `<SubagentGrid …>` same props (`:555-560`).
  - `todos` → `<TodoCard :todos="todos ?? []">` (`:561-564`).
  - `goal` → `<GoalPanel v-model:editing="goalEditing" :goal="goal">` (`:565-569`).
  - `plan` → `<PlanPanel :plan="latestPlan" :plan-mode-on="planMode">` (`:570-574`).

Workbar (`:579-652`): only when `hasDockWork || planMode || latestPlan`; `ref="workbarRef"` `.dock-workbar`. Pills:
- goal `WorkPill` (`:580-593`) icon `target`, label `goalPillLabel`, `pill-collapsed` class, `data-pill="goal"`; label slot `status.goalLabel` + `#meta` `<span class="dw-goal-status dw-goal-status--<status>">goalStatusLabel</span>`.
- plan `WorkPill` (`:599-609`) icon `file-edit`, label `status.planLabel`, `data-pill="plan"`. (Comment `:594-598` notes an armed-only directive never lands here; it lives on the composer inline pill.)
- bash `WorkPill` (`:610-623`) icon `terminal`, label `bashPillLabel`, `data-pill="bash"`; `#meta` `<span class="dw-running"><StatusDot status="running"/>{{ bashRunning }}</span>` when running.
- subagent `WorkPill` (`:624-637`) icon `sparkles`, label `subagentPillLabel`, `#meta` running dot.
- todos `WorkPill` (`:638-651`) icon `check-list`/`list`, label `todosPillLabel`, `#meta` `<span class="dw-count">{{done}}/{{total}}</span>`.

Teleports (`:653-703`):
- Cards Teleport `:to="pfcHost" :disabled="!panelExpanded || pfcHost===null"` (`:653`):
  - `<KeepAlive :max="1"><QuestionCard v-if="pendingQuestion" :key="questionId" class="dock-question" :question :busy-kind @answer @dismiss="client.dismissQuestion($event)"/></KeepAlive>` (`:654-664`).
  - `<KeepAlive :max="1"><ApprovalCard v-if="!pendingQuestion && pendingApproval" :key="approvalId" class="dock-approval" :block :agent-name :request-id :busy @decide="emit('approval', approvalId, $event)"/></KeepAlive>` (`:665-676`).
- `<slot name="notice"/>` (`:678`).
- Composer Teleport `:to="pfcHost" :disabled="!focusComposer || pfcHost===null"` (`:679-703`): `<Composer :style="hasPendingCard?{display:'none'}:undefined" … ref="composerRef">` with all screenshot/shortcut props + `interrupt-armed`; listener forwarding for `submit/steer/steerQueued/command/interrupt/continue/focusGoal/pickModel/login/configureModel`.

### 1.9 ChatDock CSS

- `.chat-dock` (`:708-720`): `--dock-inline-left/right:16px`; absolute bottom, `inset: auto 0 0`; `z-index: var(--z-sticky)` (100).
- `.has-popup` → `z-index: var(--z-dropdown)` (200) (`:721`).
- `.align-center` auto margins; `.align-mobile` `max-width:none` (`:722-724`).
- `.chat-dock::before` (`:726-744`): 48px fade `--fade`, 72px `--veil`; 4-stop vertical gradient from transparent to `--color-bg` (21px/45px stops).
- `.chat-dock > *` `position:relative; z-index:1` (`:746-749`).
- `.dock-work-panel` (`:751-766`): absolute above composer (`bottom:100%`), `background: --color-dock-panel-bg`, `backdrop-filter: --p-menu-backdrop`, hairline border, `border-radius: --radius-2xl`, `max-height: min(300px, 50vh)`, column flex, `overflow:hidden`, `user-select:none`.
- Per-panel head/body rules (`:767-811`): heads get `padding: --space-4 --space-4 0` and no bottom border; bodies get `margin-top: --space-2; padding: 0 --space-4 --space-4`; goal body `margin-top:0; padding-top:--space-2`; goal `.gh-time` uses muted color (`:797-799`).
- `.dock-work-tab.tab-progress` inline-flex gap `--space-2` (`:812-816`).
- `.dock-work-head` (`:817-825`): row, gap `--space-2`, `padding: --space-2 --space-3`, bottom hairline, `position:relative; z-index:1`.
- `.dock-work-body` (`:826-832`): `padding: --space-2 --space-3; overflow-y:auto; min-height:0; column flex`.
- `@media(max-width:480px)` head wraps (`:833-835`).
- `.body-scrolled-up .dock-work-body` mask-image top fade to `--menu-scroll-fade` (`:836-838`).
- Deep overrides: `.dock-work-body :deep(.taskspane)` strips border/bg/padding; `.tp-head` hidden (`:839-846`).
- `.dock-workbar` (`:848-854`): row wrap, gap `--space-1`, padding `--space-1` + inline insets.
- `.dock-workbar ~ :deep(.composer)` `padding-top: --space-1` (`:855-857`).
- `.dock-workbar :deep(.ui-pill)` (`:858-872`): `gap --space-1-5`, `border-radius --radius-dock-pill`, `background --color-hover`, backdrop blur, base text size, regular weight.
- `.ui-pill svg` sized `--p-ic-dock` (`:873-877`).
- `.ui-pill::after` hover overlay (`:878-891`): opacity transition `--duration-base` `--ease-out`; shown on `:hover:not(:disabled)` and `.is-active`.
- `.ui-pill.pill-collapsed > span { display:none }` (`:892-894`) — collapses to icon + meta only.
- `.dw-count` muted (`:896`); `.dw-running` inline-flex gap `--space-1-5` (`:897-902`).
- `.dw-goal-status--active/paused/blocked` → success/warning/danger (`:903-905`).
- `.dock-approval { margin-top: 8px }` (`:907-909`).
- `.chat-dock.has-approval / .has-question` (`:911-924`): become column flex with `max-height: calc(var(--app-height,100dvh) - var(--dock-card-top-clearance))`; workbar `flex:none`; card gets `min-height:0`.
- `@media(max-width:640px)` (`:926-942`): inline insets `max(12px, safe-*)`, panel left/right 10px, touch-target sizes for head actions.
- `.chat-dock:not(.align-mobile) :deep(.composer) { padding-bottom:14px }` (`:943-945`).
- Transition `dock-panel` (`:947-959`): enter uses `opacity, transform` at `--duration-base` `--ease-out`; leave at `--duration-fast`; enter-from/leave-to `opacity:0; transform: translateY(var(--motion-panel-shift)) scale(var(--motion-panel-scale))` (i.e. +2px, 0.97). Origin is the clicked pill's x (set inline).

---

## 2. Dock sub-components (`packages/app-components/src/chat/dock/*`)

### 2.1 WorkPill.vue (19 lines)
- Props `{ icon: string; active?: boolean; label: string }`; emit `click: [MouseEvent]`.
- Renders `<Pill :active :aria-pressed="active" :aria-label="label" @click>` with `<Icon :name size="md"/>`, `<span><slot/></span>`, `<slot name="meta"/>`.
- `Pill` (`packages/app-ui/src/components/ui/Pill.vue`): button when `clickable` (default true). Height 28px, `gap:6px`, `radius-md`, transparent bg; hover `--color-hover` + text-strong; `.is-active` bg `--color-accent-soft` color accent; transitions `background, color` at `--duration-base` `--ease-out` (`:30-54`).

### 2.2 WorkPanelHead.vue (86 lines)
- Props `{ icon; title; meta? }`. Template (`:11-20`): `.wp-head-tab` = `<Icon>` + title span + `.wp-head-meta` (when meta); `.wp-head-actions` slot (right).
- `.wp-head-tab` (`:23-37`): inline-flex gap `--space-1-5`, medium weight, `line-height: round(text-base*1.42)`, nowrap; svg `--p-ic-dock`.
- `.wp-head-meta` muted, regular weight (`:42-46`).
- `.wp-head-actions` (`:47-53`) `margin-left:auto`, gap `--space-1-5`.
- Icon buttons sized `--icon-button-xs`, radius-md; inner svg `--p-ic-sm` (`:54-62`).
- Responsive: ≤480px actions take full row (`:63-68`); hover-none + ≤640px force `--touch-target-min` (`:69-85`).

### 2.3 TasksPane.vue (262 lines)
- Props `{ tasks: TaskItem[]; cancellingTaskIds?: Record<string,true> }`; emit `cancel: [taskId]`.
- Helpers: `isCancelling` (`:20-22`); `hasDetail` = output non-empty || meta (`:24-26`); `isClickable` = kind subagent|tool || hasDetail (`:33-35`); `handleClick` → `panelApi.openAgent(task.agentId ?? task.id)` (`:28-31`); `durationLabel` via `formatDuration` (`:37-44`); `stateLabel` (`:46-51`); injected `ModelDisplayKey`/`SubagentEffortKey` (`:53-62`).
- Template (`:65-113`): `.taskspane > .tp-list`. Empty → `.tp-empty` `tasks.emptyTasks`. Per task `<Tooltip :text="task.name">`:
  - `.tp-row` classes `fail` (state fail) / `expandable`.
  - `.tp-main`: overlay `<button class="tp-open" :aria-label="task.name" @click>` when clickable (`:77-83`).
  - `.tp-glyph` role=img aria-label=stateLabel: `StatusDot status="running"` when run; `circle-check` done (`tp-done`); `stop` cancelled (`tp-cancelled`); else `close` (`tp-fail`) (`:84-89`).
  - `.tp-name`; `.tp-meta`; `.tp-model` (model + effort, subagent only); `.tp-time`.
  - `<Tooltip :text="tasks.stop"><IconButton class="tp-stop" :label="tasks.stop" :disabled="isCancelling" @click.stop="emit('cancel', task.id)">` — `Spinner size="sm"` while cancelling else `stop` icon (`:95-106`).
  - `.tp-chevron` `chevron-right` when clickable (`:107`).
- CSS: `.tp-row` padding `--space-1 0`; `.fail .tp-name` danger (`:133-138`). `.tp-main` gap `--space-2` (`:140-145`). `.tp-row.expandable > .tp-main` gets radius-lg, padding, negative margin; hover `--color-hover` (`:146-154`). `.tp-open` absolute inset, focus ring (`:158-170`). `.tp-name` ellipsis flex-1 (`:176-183`). `.tp-meta` ellipsis muted (`:184-191`). Glyphs: done success `scale(0.91)`, cancelled muted, fail danger (`:201-206`). `.tp-time` tabular-nums muted (`:208-214`). `.tp-model` ellipsis (`:216-224`). `.tp-stop` hover danger (`:226-231`). Hover-none touch sizes (`:232-240`). `.tp-empty` centered faint (`:242-250`). ≤640px reflow (meta full row, `order:10`) (`:252-261`).

### 2.4 SubagentGrid.vue (263 lines)
- Same props/emit as TasksPane. `modelEffortLabel` joins model + effort with ` · ` (`:26-31`); `stateLabel` (`:33-38`); `durationLabel` (`:40-47`); `num` = zero-padded `swarmIndex+1` (`:49-51`); `canOpen` = agentId || output (`:53-55`).
- Template (`:58-108`): empty `.sg-empty`; else `.sg-grid` of `<Tooltip>` wrapped `.sg-card` `:class="[`s-${state}`, {openable}]`:
  - overlay `.sg-open` when canOpen → `panelApi.openAgent(agentId ?? id)` (`:66-72`).
  - `.sg-top`: `.sg-num` + `.sg-name` (`:73-76`).
  - `.sg-desc` when meta (`:77`).
  - `.sg-foot`: `.sg-model` (`robot` icon + label) (`:79-81`); `.sg-status` with `.sg-state` glyph (StatusDot/circle-check/stop/close + stateLabel) and `.sg-time` (`clock` + duration) (`:82-91`).
  - `.sg-cancel` `IconButton` (`stop` label) top-right, only when run, `Spinner` while cancelling (`:93-104`).
- CSS: `.sg-grid` grid `repeat(auto-fill, minmax(var(--p-subagent-card-min)=180px, 1fr))`, gap `--space-2` (`:120-124`). `.sg-card` radius-lg bg `--color-selected`, `openable:hover` `--color-selected-hover` (`:125-142`). `.sg-open` absolute overlay + focus ring (`:143-155`). `.sg-name` medium ellipsis (`:161-169`); `.sg-num` tabular muted (`:170-175`); `.sg-card:has(.sg-cancel) .sg-top` reserves right padding (`:176-183`). `.sg-desc` 2-line clamp (`:184-192`). `.sg-status`/`.sg-state`/`.sg-time` (`:211-238`). `.sg-ic-done` success `scale(0.91)` (`:223-226`). `.sg-cancel` absolutely positioned, `opacity:0` → visible on card hover/focus, transition `opacity --duration-base --ease-out`; hover danger (`:239-253`); hover-none always visible + touch size (`:254-262`).

### 2.5 TodoCard.vue (78 lines)
- Prop `{ todos: TodoView[] }`.
- Empty `.tc-empty` with `check-list` icon + `tasks.emptyTodo` (`:15-18`).
- `.tc-row` `:class="`s-${status}`"`: `.tc-glyph` `g-<status>` — `Spinner size="xs"` when `in_progress`, `circle-check` when `done` (`:20-26`).
- CSS: column gap `--space-3` (`:31-36`); row gap `--space-2` (`:38-43`); `s-in_progress` name medium weight, `s-pending` muted (`:45-46`); glyph circle, done success, pending ring stroke (`:48-61`); empty faint centered padding `--space-6 --space-4` with `--p-empty-ico` (`:63-72`); ≤640px larger text + row padding (`:74-77`).

### 2.6 GoalPanel.vue (171 lines)
- Props `{ goal: AppGoal; editing?: boolean }`; emit `update:editing`.
- Injects `panelApi`; `client = useKimiWebClient()`; `assumedFilePathResolver` from cwd (`:26`).
- `GOAL_OBJECTIVE_MAX_LENGTH = 4000` (`packages/app-core/src/api/types.ts:488`).
- IME via `useImeComposition` (`:28`). `draft`, `saving`, `editorRef` (`:29-31`); `trimmedLength`, `tooLong`, `canSave` (`:32-34`); `isEditing` = editing && status!=='complete' (`:35`).
- `watch(isEditing)` (`:37-46`): seed `draft` from objective, focus + caret-to-end.
- `watch(goal.goalId)` (`:48-50`): leave edit mode on goal swap.
- `cancel` (`:52-55`): emit false (no-op while saving). `save` (`:57-66`): `client.editGoalObjective(draft)`; on ok emit false; finally clear saving.
- `onEditorKeydown` (`:68-73`): Escape (non-IME) cancels/stops propagation. `onKeydown` (`:75-81`): Enter (no shift) saves.
- Template: `isEditing` → `.goal-editor` with `<Textarea v-model="draft" size="sm" :rows="2" autosize :readonly="saving" :error="tooLong" :aria-label="status.goalEdit" @keydown @compositionstart @compositionend>` (`:87-99`); footer shows `status.goalEditTooLong {count,max}` when too long; buttons `status.goalEditDiscard` (ghost) and `status.goalEditSave` (`:100-108`).
  - Else `<Markdown :text="goal.objective" :open-file :resolve-file-path>` (`:110`).
  - `.goal-criterion` when `completionCriterion`: label `check-list` + `status.goalDoneWhen`, plus Markdown (`:111-117`).
- CSS: column gap `--space-2`, `overflow-wrap:anywhere`, `--markdown-body-line-height: 20/14` (`:121-131`); editor column (`:132-136`); footer row, error danger (`:137-146`); criterion top hairline border (`:152-154`); label with `--p-ic-dock` icon (`:156-170`).

### 2.7 PlanPanel.vue (115 lines)
- Props `{ plan?: SessionPlan; planModeOn?: boolean }`.
- `pathOnlyPlan` = plan with path but no inline plan (`:24-26`); `openPathOnlyPlan` → `panelApi.openFile({path})` (`:27-29`).
- Template: when plan — `review.selectedOption` row (`tools.plan.selectedOption`) (`:36-39`); `review.feedback` row (`tools.plan.feedback`) (`:40-43`); `<Markdown :text="plan.plan">` when inline (`:44`); path-only block: `tools.plan.pathOnlyHint` + `<Button variant="text" size="xs" class="plan-path" @click="openPathOnlyPlan">` (`:45-48`).
- Else `.plan-empty` with `file-edit` icon + `status.planEmptyArmed` / `status.planEmptyIdle` (`:50-53`).
- CSS: column gap `--space-2` (`:58-62`); `:has(> .md)` top padding (`:63-65`); review rows (`:69-80`); path-only column, hint/path muted text-xs (`:81-104`); empty faint centered `--p-empty-ico` (`:105-114`).

---

## 3. ApprovalCard — `apps/desktop/src/renderer/components/chat/ApprovalCard.vue` (972 lines)

### 3.1 Props/emits (`:20-29`)
Props `{ block: ApprovalBlock; agentName?: string; requestId?: string; busy?: boolean }`.
Emit `decide: [{ decision: ApprovalDecision; scope?: 'session'; feedback?: string; selectedLabel?: string }]`.
`ApprovalBlock` union at `packages/app-core/src/client/types.ts:140-156`.

### 3.2 Minimize/expand pane animation (`:50-110`)
- `minimized` (default false), `paneMounted = ref(!minimized)`, `paneEl`, `paneAnim`, `paneTimer`.
- `settlePane(open)` (`:56-59`): sets `height: ''` (open) or `0px` (closed).
- `runPane(open)` (`:61-81`): if no `.animate` or reduced-motion → `settlePane`; else cancel prior, measure `from`, unset height, measure `to`, set `from`, then `el.animate([{height:from, opacity: open?0:1},{height:to, opacity: open?1:0}], { duration: 220, easing: 'cubic-bezier(0.2, 0, 0, 1)' })`; on finish settle.
- `watch(minimized)` (`:83-105`): expand = remount-or-run then `runPane(true)` (with a `0px` seed when remounting); collapse = `runPane(false)` then unmount after `setTimeout(..., 260)`.
- `onUnmounted` cancels anim + timer (`:107-110`).
- Note: this card's pane uses inline height animation (220ms), unlike QuestionCard which also uses `paneAnimating`.

### 3.3 Scroll seams (`:112-125`)
- `cardRef`, `planWrapEl`, `planBodyEl`, `planScrolled`, `cardScrolled`.
- `updateScrollSeams` (`:118-121`): `planScrolled` from plan wrap/body scrollTop; `cardScrolled` from card scrollTop. Called on `@scroll` of card, `onPlanScroll`, and `onUpdated` (`:355`).

### 3.4 `expandable` / title / peek
- `expanded` (default false) (`:127`); `expandable` = kind `plan_review|diff|file` (`:128-131`).
- `expandFromBar` (`:133-135`): click header un-minimizes.
- `titleKinds` (`:137`) **includes** the literal `'generic'`; `safeKind()` falls back to `'generic'` (`:139-141`).
- `OP_VERBS = ['read','grep','glob','edit','write','delete']` (`:143`).
- `title()` (`:145-151`): fileop with a verb path → `approval.allowOp {verb, name: basename(path)}` with `approval.opVerb.<op>`; else `approval.title.<safeKind()>`.
- `browserApproval` = `browserApprovalPresentation(block.input, t)` for browser kind (`:153-154`), else null. `showBrowserDetails` (`:155`).
- `peek` (`:157-179`): diff/file/fileop→path; shell→command; url→url; search→query; invocation→name; browser→label; generic→summary; else ''.

### 3.5 Feedback textarea (`:181-262`)
- `feedbackOpen`, `feedbackText`, `feedbackRef` (`:181-183`).
- `FEEDBACK_MAX_VIEWPORT_RATIO = 0.4` (`:185`); `fitFeedback` (`:187-195`): auto height up to `0.4 * visualViewport.height` (or innerHeight), overflow auto/scroll.
- Watchers: `feedbackText` (`:197`), `minimized` (`:199-201`), `fontScale` (`:203-204`).
- ResizeObserver on card (only fires on width change) + window/visualViewport resize (`:206-224`).
- `openFeedback` (`:226-231`): busy guard, reset text, focus after 0ms.
- `submitFeedback` (`:233-243`): builds act response; if planReview → `decision:'rejected', selectedLabel:'Revise'`; else rejected with feedback; clears state.
- `cancelFeedback` (`:245-249`).
- `onFeedbackKeydown` (`:253-262`): Enter (no shift) submits; Escape cancels; IME-guarded.

### 3.6 `pendingAction` + telemetry (`:264-301`)
- `pendingAction = ref<string|null>` cleared when `busy` goes false (`:265-270`).
- `act(action, response, via)` (`:272-285`): busy guard; sets `pendingAction`; `track('approval_decision', { decision: approvalDecisionName(action, selectedLabel), via, request_id })`; `emit('decide', response)`.
- Convenience: `approve`/`approveSession`/`reject` (`:287-289`); `approvePlan`/`approveOption(label)` (`:291-294`); `revisePlan` → openFeedback (`:295-298`); `rejectAndExitPlan` (`:299-301`, selectedLabel `'Reject and Exit'`).
- `approvalDecisionName` (`apps/desktop/src/renderer/lib/approvalTelemetry.ts:14-30`): feedback→`revisePlan` (if label `'Revise'`) else `reject`; passes through approve/approveSession/reject/approvePlan/rejectAndExit; anything else → `approveOption`. `ApprovalVia = 'button'|'number-key'|'shortcut-key'` (:3). Event schema `apps/desktop/src/shared/track-events.ts:195-205`.

### 3.7 Keyboard shortcuts (`:304-354`)
`handleKeydown` (document capture, attached on mount/activate, removed on unmount/deactivate):
- Ignore when focus is input/textarea/contentEditable (`:306-307`), or Alt/Shift/repeat/IME (`:308`), or a dialog open / defaultPrevented (`:309`).
- `modEnter` = Enter + (mac: meta&&!ctrl; else ctrl&&!meta) (`:311`); `enter` = plain Enter not in button/link/select/summary/role=button (`:312`); `escape` = plain Escape (`:313`); `digit` = plain key (`:314`).
- If `feedbackOpen`: Escape cancels, then return (`:315-318`).
- If busy or minimized: return (`:319-320`).
- plan_review: Escape → rejectAndExitPlan('shortcut-key') (`:323`); options empty → Enter approvePlan, `1` approvePlan, `2` revisePlan, `3` rejectAndExitPlan (`:324-330`); options present → `1..9` picks `options[n-1].label` via approveOption (`:331-333`).
- Default: `modEnter` approveSession; `enter` approve; `escape` reject; `1` approve; `2` approveSession; `3` reject; `4` openFeedback (`:335-341`). All via `'number-key'`/`'shortcut-key'`.

### 3.8 Template `block.kind` rendering (`:358-522`)

Header `.ah` (`:360-387`):
- `.adot` attention dot (6px) (`:361`).
- `.akind` = `title()` (`:362`).
- `<Badge v-if="agentName && !minimized" variant="neutral" size="sm">approval.subagentBadge {name}</Badge>` (`:363`).
- `<Transition name="apeek"><span v-if="minimized && peek" class="apeek">{{peek}}</span></Transition>` (`:364-366`).
- expand `IconButton` when `expandable && !minimized` — label `approval.collapsePlan`/`expandPlan`, icon `collapse`/`expand` (`:367-376`).
- minimize `IconButton` `.amin` — label `question.expand`/`question.minimize`, icon `chevron-up`/`minus` (`:377-386`).

Pane `.apane` (`:389-520`) — `<div v-if="paneMounted" :inert="minimized">`:
- `plan_review` path button `.plan-path` (`:391-397`) → `panelApi.openFile({path, content: block.plan})`.
- **diff** (`:399-402`): `.body-code` `:class="{expanded}"`; `.code-path` = path; `<HighlightedCode :lines="block.diff" :path>` when diff non-empty.
- **shell** (`:404-411`): `.body-shell`; `.shell-cmd` = `$ <command>`; `.shell-cwd` `approval.field.cwd {value:cwd}`; when `danger`: `.shell-danger` with `alert-triangle` + `approval.danger {detail}` (danger highlight).
- **file** (`:413-416`): `.body-code` `:class="{expanded}"`; path + `<HighlightedCode :code="block.content" :path>`.
- **fileop** (`:418-423`): `.body-fields` — tool field `approval.field.tool`; op field `approval.field.op` (suppressed when op is a verb and path present); base field `approval.field.base {path}`; `block.detail` raw.
- **url** (`:425-428`): `.body-chip` — `.chip-label` method (when present) + `.chip-value` url.
- **search** (`:430-434`): `.body-chip` — label `approval.searchQueryLabel`, value query, detail `approval.searchScope {scope}`.
- **invocation** (`:436-440`): `.body-chip` — label `block.kind2`, value name, detail description.
- **todo** (`:442-447`): `.body-todo` rows; glyph `✓` for done/completed else `○`; `.todo-done` strike-through.
- **plan_review** (`:449-470`): `.body-plan-wrap` (ref planWrapEl, `:class="{scrolled}"`, `@scroll="onPlanScroll"`) → `.body-plan` (ref planBodyEl, `:class="{expanded}"`) with `<Markdown :text="block.plan">`; `.plan-opts` (when options) with per-option `.popt` `<button :disabled="busy" @click="approveOption(opt.label,'button')">` → `.popt-key` = index+1, `.popt-label` + `.popt-desc`, and `Spinner` when `pendingAction === 'option:<label>'`.
- **browser** (`:472-477`): `.body-generic.browser-approval` — `.browser-approval-action` (`browser` icon + `browserApproval.label`); `.chip-detail` = `browserApproval.detail`; `<Button variant="text" size="sm" :aria-expanded="showBrowserDetails" @click="showBrowserDetails=!showBrowserDetails">{{ approval.browserDetails }}</Button>`; when open `<HighlightedCode :code="JSON.stringify(block.input,null,2)" path="browser-action.json" wrap />`.
- **generic / fallback** (`:479-481`): `.body-generic > .gen-text` = `block.summary`.

Feedback `<Transition name="afb">` (`:483-498`): `.feedback-wrap > .feedback-inner` containing `<Textarea ref="feedbackRef" v-model="feedbackText" :placeholder="approval.feedbackPlaceholder" :rows="3" :resize="false" @keydown @compositionstart @compositionend>`.

Footer `.af` (`:501-519`) `<Transition name="abtn" mode="out-in">`:
- feedback key (`:503-506`): secondary `approval.feedbackCancel` (`:keys="['escape']"`), primary `approval.feedbackSubmit` (`:keys="['enter']"`, loading `pendingAction==='feedback'`).
- planReview key (`:507-511`): secondary `approval.revise`; secondary `approval.rejectAndExit` (`:keys="['escape']"`, loading rejectAndExit); when `options.length===0` primary `.amain` `approval.approvePlan` (`:keys="['enter']"`, loading approvePlan).
- default key (`:512-517`): `.asession` `approval.approveSession` (`:keys="['mod','enter']"`); `approval.feedback`; `approval.reject` (`:keys="['escape']"`); `.amain` primary `approval.approve` (`:keys="['enter']"`).

`browserApprovalPresentation` (`packages/app-components/src/chat/tool-calls/browserToolPresentation.ts:369-372`): calls `browserToolPresentation({arg: JSON.stringify(input), status:'running'}, {}, t, 'approval')` and returns `{label, detail}`. `browserToolPresentation` (`:311-366`) derives `action` from operation, then `label = t('tools.browser.actions.<action>.approval')` (`:363-365`); detail varies by action (search→raw query, navigate→raw url, type/fill→text, press→joined keys, click→point, etc.).

### 3.9 ApprovalCard CSS
- `.appr` (`:525-537`): column flex, `max-height: calc(var(--app-height) - var(--dock-card-top-clearance))`, `margin: --space-2 0`, bg `--color-surface-raised`, hairline border, radius-2xl, shadow-input, `overflow: hidden auto`, `animation: kimi-card-in --duration-base --ease-out`, `container-type: inline-size`.
- `.appr::before` sticky scroll seam (`:538-554`): height `--p-scroll-seam-h`, 3-layer gradient, `opacity:0` → `1` via `.scrolled` (`:554`), transition opacity `--duration-slow`.
- `.appr.minimized` bg transition; hover `--color-hover` (`:564-565`).
- `.ah` (`:567-574`): gap 6px, `padding --space-4 --space-4 0`; `transition: padding-bottom 220ms cubic-bezier(0.2,0,0,1)`; minimized `.ah` bottom padding `--space-3` (`:591`), clickable cursor (`:592`).
- `.adot` 14px box with 6px attention dot (`:576-590`).
- `.akind` (`:593-603`): flex-1 ellipsis, `--text-lg`, medium.
- `.apeek` (`:604-612`): mono muted ellipsis.
- `apeek` transition (`:613-620`): opacity `--duration-base` `--ease-out`.
- `.aexpand`/`.amin` margin-left auto (`:621-631`).
- `.ab` (`:633-642`): column, `padding --space-2 --space-4 0`; `.body-plan-wrap` flex-1.
- `.plan-path` (`:644-665`): accent mono text-xs, hover underline, focus ring.
- `.body-code` column gap; `.expanded` flex-1 + `:deep(.hl-code){max-height:none;flex:1}` (`:667-676`).
- `.code-path` mono muted (`:677-684`).
- `.body-shell` overflow-y auto; `.shell-cmd` mono on `--color-bg` well, `max-height:160px` (`:686-700`); `.shell-cwd` faint (`:701-705`); `.shell-danger` danger text on `--color-danger-soft` (`:706-717`).
- `.body-fields` column, faint, `font --text-base/20px` (`:719-727`).
- `.body-chip` wrap; `.chip-label` inline-code chip; `.chip-value` mono; `.chip-detail` muted (`:729-751`).
- `.body-todo` rows; `.todo-glyph` accent 14px; `.todo-done` muted strike (`:753-766`).
- `.browser-approval*` (`:768-771`); `.body-generic` (`:772-777`).
- `.body-plan-wrap` (`:779-800`) with sticky seam + `.scrolled`; `.body-plan` `max-height:50vh` overflow auto; `.expanded` `max-height:none; flex:1` (`:802-803`).
- `.plan-opts` (`:805-812`) top hairline; `.popt` (`:813-834`) row, `transition: background --duration-fast --ease-out`, hover `--color-hover`, focus ring, disabled opacity 0.6; `.popt-key` chip `--p-chip-num`; `.popt-label`/`.popt-desc` (`:835-861`).
- `.feedback-wrap` uses `grid-template-rows: minmax(0,1fr)`; `.afb` transition animates `grid-template-rows` + `opacity` at `--duration-slow` `--ease-out`; enter-from 0fr + opacity 0 (`:863-886`).
- `.af` (`:888-894`): row, gap 10px, `margin-top:10px`, `padding 0 --space-4 --space-4`.
- `.abtns` (`:895-904`): row, flex-end, gap `--space-2`; `.asession` `margin-right:auto`.
- `abtn` transition (`:905-917`): opacity+transform `--duration-fast`; enter-from `translateY(4px)`.
- Reduced-motion kills `afb/abtn/apeek/ah` transitions (`:918-928`).
- ≤640px card inline margins `max(12px, safe-*)` (`:929-933`); `pointer:coarse` hides `.popt-key` and button caps (`:934-939`).
- Container ≤640px (`:940-960`): `.popt` min-height 44px; `.abtns` 2-col grid, buttons full-width min-height 46px, `.asession` margin 0.
- Container ≤480px (`:962-971`): `.af` column; `.amain` order -1 full row; `.asession` full row.

---

## 4. QuestionCard — `packages/app-components/src/chat/QuestionCard.vue` (767 lines)

### 4.1 Props/emits (`:9-19`)
`{ question: UIQuestion; busyKind?: 'answer'|'dismiss' }`; emit `answer:[questionId, QuestionResponse]`, `dismiss:[questionId]`.
`UIQuestion` at `packages/app-core/src/client/types.ts:302-317` (nested `questions[]`, each with `options`, `multiSelect`, `allowOther`, `otherLabel`, `otherDescription`).
`QuestionAnswer`/`QuestionResponse` at `packages/app-core/src/api/types.ts:389-400` (`method?: 'enter'|'space'|'number_key'|'click'`).

### 4.2 Pane minimize animation (`:23-58`)
Same pattern as ApprovalCard but WITHOUT opacity in keyframes: `el.animate([{height:from},{height:to}], {duration:220, easing:'cubic-bezier(0.2,0,0,1)'})` (`:50-53`); `paneAnimating` toggled (`:26`, `:49`, `:34`); unmount after 260ms (`:79-82`).

### 4.3 State (`:21`, `:89-238`)
- `step` (current question index) (`:21`); `current = questions[step]` (`:89`); `total` (`:90`).
- `goBack`/`goNext` (`:92-98`).
- `isQuestionAnswered` (`:100-107`) by answer kind; `isCurrentAnswered` (`:109-111`).
- `answers = ref<Record<string,QuestionAnswer>>({})` (`:113`).
- `isRecommendedOption` regex detects `(recommended)`/`（推荐）` suffix (`:115-117`).
- `seedRecommendedAnswers` (`:119-132`): preselects recommended options (multi→ all recommended; single→ first).
- `watch(questionId)` (`:134-142`): reset step/minimized/answers/otherTexts.
- `watch(question)` deep (`:144-151`): clamp step, seed recommended.
- `pickSingle` toggles off if re-picked (`:153-162`); `toggleMulti` (`:164-179`); `otherTexts` (`:181`); `otherInputEl` (`:183`); `pickOther` (`:185-197`); `selectOther` focuses input (`:199-202`); `isSelected`/`isOtherSelected` (`:204-216`); `canSubmit` = every question answered (`:218-220`).
- `submitting = busyKind==='answer'`; `dismissing`; `busy` (`:222-224`).
- `submit` builds `{answers, method:'click'}` (`:226-233`); `dismiss` (`:235-238`).

### 4.4 Keyboard + highlight (`:240-373`)
- `highlight` (row index) (`:240`); `suppressKeyScrollFollow` (`:241`); watch resets highlight on step/questionId (`:242-245`).
- `scrollIntoScrollport` (`:249-256`); `scrollKeyRowIntoView` scrolls both `.qbody` and card (`:258-266`); watch highlight scrolls unless suppressed (`:268-274`); watch step scrolls body+card top (`:276-282`).
- `handleKeydown` (`:286-368`) document listener (mount/activate; remove deactivate/unmount, `:370-373`):
  - Skip on meta/ctrl/alt, busy, IME, openDialogCount>0 (`:289-292`).
  - **Enter** (`:294-303`): if minimized return; if more steps and current answered → goNext; else if canSubmit → submit.
  - **Escape** (`:305-311`): dismiss (with dialog/field guards).
  - **ArrowDown/Up** (`:315-334`): move highlight within options + allowOther; single-select updates selection; allowOther row → pickOther.
  - **Space** when multiSelect (`:335-347`): toggle highlighted option or other.
  - **1..9** (`:349-367`): selects option (multi→toggle, single→pick), else allowOther row index → selectOther. (Method hint `question.hint`: "↑↓ to choose · Enter to confirm", `packages/app-i18n/src/locales/en/question.ts`.)

### 4.5 Template (`:376-484`)
- Root `.qcard` `:class="{minimized, animating:paneAnimating}"` (`:377`).
- Header `.qh` (`:378-402`): `.qh-ic` `message` icon; `.qh-chip` step+1 when total>1; `.qtitle` = current.question; `.qmin` IconButton (`question.expand`/`minimize`, chevron-up/minus); `.qclose` IconButton (`question.dismiss`, close, disabled busy).
- Pane `.qpane` `v-if="paneMounted" :inert="minimized"` (`:404`):
  - `.qbody`: `<Markdown v-if="current.body">`; `.qopts` `:class="{multi}"` options list (`:409-449`):
    - per option `<label class="qopt" :class="{selected, highlighted: multiSelect && oi===highlight}" @click.prevent="highlight=oi; multi? toggleMulti : pickSingle">` with optional `.qopt-glyph` (`checkbox-checked` icon), `.qopt-label` + `.qopt-desc`, `.qopt-key` number when `oi<9`.
    - `.qopt-other` when `allowOther`: glyph optional, `.qopt-text-other` label (`current.otherLabel || question.otherLabel`), `.qopt-desc` otherDescription, `<input ref="otherInputEl" v-model="otherTexts[current.id]" :placeholder="current.otherLabel || question.otherPlaceholder" @input @focus @compositionstart @compositionend>`, `.qopt-key` when `options.length<9`.
  - `.qfoot > .qbtns` (`:452-479`):
    - `.qback` secondary `question.back` when total>1 (`:454-460`).
    - `.qdismiss` secondary `question.dismiss` (`:keys="['escape']"`, loading dismissing).
    - step<total-1 → `.qmain` primary `question.nextQuestion` (`:keys="['enter']"`, disabled !isCurrentAnswered).
    - else `.qmain` primary `question.submit` (`:keys="['enter']"`, disabled !canSubmit, loading submitting).

### 4.6 QuestionCard CSS
- `.qcard` (`:487-501`): column, same max-height formula, `margin --space-2 0`, bg `--color-bg-translucent`, `backdrop-filter --p-card-backdrop`, hairline border `--color-text-quaternary`, radius-2xl, shadow-input, `animation: kimi-card-in --duration-base`, `container-type: inline-size`.
- `.qcard.animating` (`:519-526`): kills backdrop, bg `--color-bg`, `.qpane{will-change:height}`.
- `.minimized` bg transition + hover (`:528-529`).
- `.qh` (`:531-538`): gap `--space-1`, `padding --space-3 --space-3 0`; minimized padding-bottom `--space-3`; clickable cursor.
- `.qh-chip` (`:539-548`): `--p-chip-num` chip.
- `.qh-ic` 22px (`:549-561`).
- `.qtitle` (`:563-576`): flex-1 medium, wrap; minimized nowrap ellipsis.
- `.qmin`/`.qclose` (`:577-584`): top-margin formula aligning to text-lg line; minimized margin 0.
- `.qbody` (`:586-593`): `min-height: min(var(--question-card-body-min-h), calc(app-height*0.25))`, scroll, `margin-top:10px`, `padding 0 --space-3`.
- `.qopts` column gap 0 (`:600`). `.qopt` (`:602-613`): row gap `--space-2`, `padding 6px --space-2`, radius-md, `transition: background --duration-fast --ease-out`, `user-select:none`.
- `.qopt-key` (`:615-629`): 22px chip on `--color-fill-2`; `:empty` transparent.
- `.qopt-glyph` (`:631-658`): 22px; `::before` inset-16.67% ring `--color-fill-4`; `.qopt-check` fades in (opacity transition `--duration-fast`); selected hides ring, shows check.
- Selected/hover backgrounds (`:660-664`).
- `.qopt-text`/`.qopt-label`/`.qopt-desc` (`:666-681`); `.qopt-text-other` (`:683`).
- `.other-input` (`:685-701`): mono text-xs, hairline border, radius-md, `min-width:12ch`; focus `--color-line-strong`.
- `.qfoot` (`:703-709`): row flex-end gap `--space-2`, `margin-top:10px`, `padding 0 --space-3 --space-3`.
- `.qbtns` (`:711-715`): row gap `--space-2`.
- ≤640px inline margins (`:717-721`); `pointer:coarse` hides `.qopt-key`/caps (`:722-727`).
- Container ≤640px (`:728-766`): options min-height 44px; `.qopt-other` wrap, other-input full-width row (`order:4`); `.qfoot` column; `.qbtns` 2-col grid, buttons full-width min-height 46px; `.qmain` order -1 full row; disabled back hidden; dismiss full row.

---

## 5. Question / notification receipts

### 5.1 QuestionNotificationCard.vue (51 lines)
- Props `{ notification: TaskNotification; detailKey: string }`.
- `open = useHistoryState('notification:question:<detailKey>:open', true)` (`:14`).
- `state` (`:16-21`): `cancelled` if `notificationStatus==='killed'`; else `answered` if `questionAnswer.answers` non-empty; else `dismissed`.
- `rows` (`:22-27`): maps answers to `{question, answer}`.
- `answerText` (`:29-32`): `true`→`tools.ask.answered`; empty→`tools.ask.unanswered`; else value.
- Template: `answered` → `<AskAnswerReceipt :rows :open @toggle="open=!open">` (`:36-41`); else `<ToolDisclosure :status="state==='cancelled'?'cancelled':'ok'" :open="false" :expandable="false">` with `help-circle` leading + `conversation.notification.question.<state>` (`:42-50`).

### 5.2 AskAnswerReceipt.vue (50 lines)
- Props `{ rows: readonly {question;answer}[]; open: boolean }`; emit `toggle`.
- `<ToolDisclosure status="ok" :open :expandable @toggle>` with `help-circle` leading, `tools.ask.collected` name; body `<ToolPanel scroll>` with `.rc-list` rows: `.rc-qtext` question, `.rc-answer` answer (`:16-30`).
- CSS: list column gap 6px (`:34-38`); qtext base `20px`; answer muted pre-wrap (`:39-49`).

### 5.3 NotificationCard.vue (382 lines)
- Props `{ items: TaskNotification[] }`.
- `openKeys = useHistoryState('notification:open', new Set<string>())` (`:26`) — set persisted in history state; `keyOf` = `${id}#${index}` or `ntf-${index}` (`:28-30`); `isOpen`/`toggleOpen` mutate set (`:32-40`).
- Helpers: `isSubagentNotification` (`:42-44`); `isQuestionReceipt` (has `questionAnswer` or killed `question-*`) (`:46-51`); `leadingIcon` robot/terminal (`:53-55`); `senderLabel`/`senderShortLabel` (`:57-67`); `variantOf` (`:69-71`); `isWarningNotice` (`:73-75`); `toolStatusOf` (`:77-82`); `statusLabel` (`:84-88`, userStopped special-case); `wallTimeMsOf` (`:90-94`); `durationText` (`:96-98`); `customTitle`/`subjectText`/`fullDescriptionText` (`:100-125`); `formatBytes` (`:127-131`); `previewCaption`/`hasPreview`/`previewLines` (`:133-149`).
- `detailRows` (`:158-201`) builds rows: description (`tools.waitfor.field.description`), reason (`tools.bgTask.field.reason`), sourceId (`conversation.notification.taskIdLabel`), elapsed (`tools.browser.detail.facts.elapsed`, `${s}s`), createdAt (`conversation.notification.timeLabel`), outputPath (`tools.bgTask.field.output_path` with size).
- `detailPanelTitle`/`detailPanelMeta` (`:203-212`); `canExpand` (`:214-216`).
- Template (`:219-292`): `.ntf-list` of `.ntn` `:class="[variantOf, {question: isQuestionReceipt, open: !isQuestionReceipt && isOpen}]" role="status"`.
  - Question receipts → `<QuestionNotificationCard>`.
  - Else `<ToolDisclosure :status="toolStatusOf" :open :expandable="canExpand" @toggle>` with leading icon, `.tl-name` senderShort, `.tl-dim` subject, `.tl-faint` statusLabel (`ntn-warn-label` when warn); `#trailing` `.tl-chip` duration + warn `alert-triangle`; `#body` `.ntn-panels`: field `<ToolPanel flush compact :title :meta :copy-text>` containing `<dl class="ntn-dl">` rows (createdAt uses `<MessageTime>`), plus output `<ToolPanel>` with `<OutputPanel :lines="previewLines">`.
- CSS (`:294-382`): list column gap `--chat-strip-tight` (`:295-301`); `.ntn.open + .ntn` margin-top `--space-1` (`:308-310`); warn color warning (`:312-321`); `.ntn-dl` grid `max-content 1fr`, gap `3px --space-3`, mono dd variant (`:347-381`); `.ntn-panels` gap `--space-2` (`:335-345`).

---

## 6. Task rendering / background tasks

### 6.1 Store `packages/app-client/src/stores/tasks.ts` (137 lines)
Pinia store `kimi.tasks`:
- State: `tasksBySession: Record<sessionId, Record<agentId, SessionTask[]>>`; `pendingTaskCancellations: Record<taskId,true>`; `pendingTaskDetachments: Record<toolCallId,true>` (`:28-30`).
- `MAIN_AGENT_ID = 'main'`; `TASK_NOT_FOUND_CODE = 40406` (`:9-10`).
- `tasksOf` (`:32-34`); `setTasks` (`:36-40`); `replaceRunningTasks` keeps ended tasks not in the new running set (`:42-48`); `upsertTask` dedupes by shallow compare (`:50-59`).
- `runTaskCommand` (`:61-77`): via `getEventConn()`, code 0/40406 = success, else `pushOperationFailure`.
- `cancelTask` (`:79-91`): guarded by `pendingTaskCancellations`; `connection.stopTask(sid, MAIN, taskId)`.
- `detachTask` (`:93-109`): finds running, non-detached task by `parentToolCallId`; `connection.backgroundTask(sid, MAIN, target.taskId)`.
- `forgetSessionTasks`/`resetTasks` (`:111-119`). `tasksStore()` helper (`:135`).

### 6.2 `packages/app-client/src/client/useTaskOutputStream.ts` (84 lines)
- Streams live task output over a Map keyed `session\0agent\0task` (`:29-31`).
- Entries: `loading|failed|ready(buffer)`; `notifyNextFrame` coalesces UI updates into one animation frame via `triggerRef` (`:33-40`).
- `watch` opens the stream (`connection.watchTaskOutput`) (`:42-48`); `unwatch` closes it (`:50-54`); `receive` applies chunks with `applyTaskOutputChunk(prev, offset, text)` (`:56-63`); `fail` (`:65-70`); `outputOf` returns `{status:'ready',text}` (`:72-76`).
- Wired into the client at `packages/app-client/src/client/useKimiWebClient.ts:1409-1410` (`onTaskOutput`/`onTaskOutputFailed`), `:1680` (instantiation), `:3484-3486` (`watchTaskOutput`/`unwatchTaskOutput`/`taskOutputOf`).

### 6.3 StatusPanel.vue (223 lines)
- Props (`:18-28`): `status: ConversationStatus`, `sessionId?`, `thinking: ThinkingLevel`, `model?`, `planMode`, `swarmMode?`, `towerMode?`, `towerEnabled?`, `costUsd?`. Emits `close`, `setThinking`.
- Thinking controls from `modelThinkingAvailability`/`segmentsFor`/`effortLabel`/`commitLevel`; `open = ref(true)` (`:47`).
- `pct` context usage (`:49-52`); `contextValue` (`:54-62`) `status.statusContextValue {used,max,pct}`; `permLabel`/`permColor` (`:64-76`); `planText`/`swarmText`/`towerText` (`:78-80`); `showCost`/`costText` (`:82-85`).
- Template: `<Dialog v-model:open :title="status.statusPanelTitle" @close>` with `<dl class="rows">` rows: Model, Thinking (SegmentedControl when >1 segment, else label; `status.modeNotSupported` when unsupported — `:97-108`), Permission (colored), Plan mode, Swarm mode, Tower mode (`v-if towerEnabled`), Context (text + `.bar` width `pct%`), Cost, Session id (`:89-141`).
- CSS: row layout with 96px dt uppercase xs (`:145-177`); bar 80px×5px accent fill (`:190-202`); ≤640px rows stack (`:204-223`).
- Usage: mounted from `App.vue:2654-2665` on `/status` (`showStatusPanel`).

### 6.4 GoalNotice.vue (142 lines)
- Props `{ text; turnId?; createdAt? }`.
- `expanded = useHistoryState('goal:prompt:open', false)` (`:17`); `pinScroll = inject(PinScrollKey)` (`:18`); `toggleLabel` (`showPrompt`/`hidePrompt`) (`:20-22`); `toggle` flips + `pinScroll(rowEl)` (`:24-28`).
- Template: `.gn.goal-notice` role=status; `.gn-head` with `target` icon + `conversation.goal.continuation`; `.gn-bubble` with `.gn-row` (eye `IconButton` `eye-off`/`eye` + `conversation.goal.bubble`) and `<blockquote class="gn-quote">` when expanded + text; `.gn-meta` `<MessageTime>` (`:31-64`).
- CSS: right-aligned bubble max-width 78% (`:67-77`); head faint (`:79-92`); bubble `--color-user-bubble-bg` radius-lg (`:94-103`); quote left border (`:121-133`); meta faint (`:135-141`).

### 6.5 CronNotice.vue (134 lines)
- Props `{ text; cron?: CronTurnData; turnId?; createdAt? }`.
- `missed = cron.missedCount !== undefined` (`:19`); `title` `conversation.cron.missed`/`fired` (`:21-23`); `schedule` via `cronScheduleText` (`:25-29`); `statusKind` ok/error (`:31`); `statusDetail` (`:33-46`) — oneShot/coalesced/missedCount/finalDelivery joined ` · `; `headLabel` (`:48-53`); `headTooltip` `conversation.cron.job {id}` (`:55-58`).
- Template: `.cn.cron-notice`; `.cn-head` `:class="statusKind"` `:title` with `clock` icon + headLabel (error → danger icon); `.cn-bubble` `.cn-prompt`; `.cn-meta` `<MessageTime>` (`:63-81`).
- CSS mirrors GoalNotice (right bubble, 78%, radius-lg, error danger icon `:110-112`).

### 6.6 ActivityRun.vue (393 lines)
- Props (`:25-36`): `items: ActivityItem[]`, `mobile`, `live`, `streaming`, `forceOpen`, `resolveFilePath`, `resolveImage`. Emits `openMedia`, `detach`.
- `lastItem`/`currentItem` (`:43-53`): last streaming thinking or last running tool.
- `folded = foldBrowserRetries(items, contextOf)` (`:57`).
- `runStatus` (`:59-68`): running if live/streaming or a running tool; error if a non-recovered browser tool failed; else done.
- Open state persisted in history `activity:<firstItemKey>`; default open when running (`:70-73`); `effectiveOpen = forceOpen || !activityRunFolding || open` (`:74-75`).
- `bodyMounted`/`bodyOpen` with a 200ms unmount timer and double-rAF mount (`:77-104`).
- `startedMs`/`settledDurationMs` (persisted); `nowMs` ticked each second while running (`:109-145`); on settle records duration (`:138-142`).
- `watch(activityRunFolding)` resets open (`:147-149`).
- `toggle` (`:151-157`): no-op when forceOpen; pinScroll when not streaming.
- Summaries: `summarizeLive`/`summarizeActivity`; `elapsedLabel` `formatDuration(now-started)` (`:161-167`); `displayClauses` (`:169-176`); `plainTitle` (`:178-184`); `showHead`/`showLive` (`:186-187`); `fragClass`/`itemKey`/`isThinkingStreaming` (`:189-206`).
- Template (`:209-271`): `.activity-run` `:class="{open:effectiveOpen}"`; `.ar-top` with `.ar-head` (button, or `div` when forceOpen; `.ar-sr-only` status; `.ar-sum` clauses with ` · ` separators; `.ar-car` chevron) inside `<Tooltip :text="plainTitle">`; `<BrowserLiveEntry v-if="showLive">`. Body `.ar-body` `:class="{open:bodyOpen}" :inert="!effectiveOpen"` → `.ar-body-inner` with `<BrowserReceiptStrip>`, `<BlockList>` rendering ThinkingBlock / BrowserRetryRun / ToolCall / RequestDebugRow.
- CSS: `animation: kimi-card-in --duration-base` (`:277`); `.ar-car` rotate transition `--duration-base` → 90deg when open (`:346-355`); `.ar-body` grid-rows 0fr→1fr transition `--duration-base` `--ease-out`; inner opacity fade (`:357-373`); reduced-motion none (`:374-379`); body inner gap `--space-1` (`:380-392`).
- `activityRunFolding` from `useActivityRunFolding` (`packages/app-client/src/composables/useActivityRunFolding.ts`): persisted in localStorage key `kimi-web.activity-run-folding` (`:3`, default on).

### 6.7 Streaming tool output in the transcript
- `BackgroundTaskTool.vue` (`packages/app-components/src/chat/tool-calls/`) handles `tasklist`/`taskstop`/`taskoutput`: parses `task_id`/`active_only`, renders task list (`.bt-list`) or field grid (`.bt-fields`, DETAIL_FIELDS at `:57`) or `<OutputPanel>`; `open` persisted via history `tool:<id>:open` (default when `defaultExpanded`) (`:73-80`).
- `BashTool.vue` shows a detach button `.tl-detach` (`pip` icon, `tasks.toBackground`) when `isRunning` and `resolveDetachableTask(tool.id)` (`:74-91`); emits `detach` → `ConversationPane` → `tasksStore.detachTask`.
- `ToolCall.vue` forwards `detach` (`:22`, `:66`).

### 6.8 BashTaskPanel.vue (264 lines)
- Props `{ member: AgentMember | null }`.
- `command` from `member.prompt` (`:14-17`); `outputLines` dedupes `member.text` and `outputLines` joined, strips the `$ cmd` placeholder, then splits lines (`:19-33`).
- `running` (`:35-37`), `outputLoading`, `outputUnavailable`, `suspendedReason`, `failed`, `cancelled`, `showStatus` (`:38-51`).
- `usePanelScroll({identity})`; `scroller`/`showJump`/`onScroll`; `jumpToBottom` → `follow()` (`:53-61`).
- Copy state `copiedFor` with 1400ms timer (`:63-71`); `copyCommand`/`copyOutput` via `copyTextToClipboard` (`:80-93`).
- Template (`:97-158`): `.bp`; command box `.bp-cmd-wrap > .bp-cmd` (`$ <command>`) + `.bp-actions` copy `IconButton` (`tasks.copyCommand`/`copied`, copy/check icon) (`:98-114`); output `.bp-output-wrap > .bp-output` (scroll) with `.bp-output-inner` lines, loading `Spinner` + `tools.output.waiting`, empty `tools.output.unavailable|waiting|empty` (`:115-133`); output copy button (`:134-146`); `<JumpToBottomPill :show="showJump" @click="jumpToBottom">` (`:147`); status line `.bp-status` running `Spinner` + `tasks.running` / suspended reason / `tools.agent.status.error` / `.cancelled` (`:149-157`).
- CSS: `.bp` column padding `--space-3` (`:162-171`); cmd/output wells mono with `--content-font-size - 2px`, max-height `6*1lh` on cmd, overflow auto (`:173-207`); `.bp-actions` absolute, `opacity:0` → visible on wrap hover/focus-within, transition `--duration-base`; hover-none always visible (`:209-228`); copy button on `--color-well` (`:229-232`); empty italic faint (`:239-247`); status muted/danger (`:249-263`).

### 6.9 AgentPanel.vue (39 lines) / AgentDetailPanel.vue (450 lines)
`AgentPanel` (`packages/app-components/src/chat/AgentPanel.vue`) is a thin switch:
- Props `{ member, turns, running, loading, loadError, hasMore, loadingMore, loadMoreError, cwd? }`; emits `loadOlderMessages`, `openMedia`.
- `member.kind === 'bash'` → `<BashTaskPanel>`; else `<AgentDetailPanel>` forwarding all props/emits (`:24-38`).

`AgentDetailPanel.vue`:
- Re-provides `panelApiKey` with `openTurnDiff` scoped to `agent:<member.id>` and `openCompaction: undefined` (`:38-46`).
- Prompt clamping: `PROMPT_CLAMP_LINES = 6`; `measurePromptClamp` via getComputedStyle line-height; ResizeObserver (`:50-87`); `togglePrompt` holds scroll anchor (`:83-87`).
- `transcriptTurns` strips the first user turn when it equals the prompt (or blanks text if it has legacy attachments) (`:89-101`); `promptAttachments` (`:103-107`).
- `usePanelScroll({identity: member.id})` (`:109-115`).
- `working` (`:117-123`); `fallbackWorkingLabel` (`conversation.working`/`requesting`) (`:125-127`).
- `contentReady` gated behind double-rAF (or 32ms timeout) per identity (`:137-164`).
- `fallbackOutput` dedupes suspendedReason/text/outputLines stripping placeholder (`:169-186`); `fallbackProse = kind==='subagent'` (`:187`); output loading/empty state (`:189-197`); `provide(PinScrollKey)` (`:199`).
- Meta labels: `typeLabel` (capitalized subagentType), `modelLabel` (model · effort), `metaLabel` (`:201-217`).
- Template (`:220-292`): `.agent-panel > .agent-transcript` (scroll) → `.agent-transcript-inner`:
  - `.agent-meta` (divider lines) when metaLabel (`:224-226`).
  - `.agent-prompt` bubble (`:227-253`) with `.agent-prompt-wrap` `.is-clamped`, `.agent-prompt-text` (`ComposerText` for non-bash, raw for bash), and `.agent-prompt-toggle` (`tasks.expand`/`collapse` + `chevron-down` rotate) when clampable.
  - When `contentReady`: `.agent-fallback` (error/output/working) OR `<ChatPane :turns :turn-active :session-loading :has-more-messages :loading-more :loading-more-error :is-following :working :cwd read-only inspector :selection-actions="false" @load-older-messages @open-media>` (`:254-287`).
  - `<JumpToBottomPill :show="showJump" @click="jumpToBottom()">` (`:290`).
- CSS: `.agent-panel` full-height column (`:295-302`); `.agent-meta` divider `::before/::after` (`:304-328`); prompt bubble `--color-user-bubble-bg` radius-lg, clamp mask (`:330-365`); `.agent-prompt-toggle` pill button with shadow transitions (`:367-405`); `.agent-transcript` scroll with `padding-bottom: var(--pfc-host-h,0)` (`:407-411`); `.agent-transcript-inner` max-width `--p-content-max` centered (`:413-420`); nested-body transitions disabled (`:421-427`).
- **Load-older**: `ChatPane` renders a top sentinel `button.top-sentinel-btn` (`conversation.loadOlder`, click emits `loadOlderMessages {manual:true}`) with a loading `Spinner` + `conversation.loadingOlder` alternative while `loadingMore` (`packages/app-components/src/chat/ChatPane.vue:1335-1353`). `AgentDetailPanel` wires `@load-older-messages` → parent `usePanelTabs.loadOlderAgentMessages` → `client.auxiliaryConversations.loadOlder(entry)` (`packages/app-client/src/composables/usePanelTabs.ts:818-821`).

---

## 7. Cross-cutting wiring / shared pieces

### 7.1 Panel API — `packages/app-client/src/panel/panelApi.ts`
`PanelApi` (`:6-27`): `openFile`, `openAgent`, `openContext?`, `openTurnDiff`, `openCompaction?`, `openDiff`, `openBtw`, `openTerm`, `isVisible`, `isExpanded`, `activeTabType`, `activeTabPurePreview`, `pfcHost`, `togglePanel`. Key `panelApiKey` (`:29`).
`PanelTabType` list + registry at `packages/app-client/src/panel/panelRegistry.ts:5-16`, `:93-196` (agent tab: keyed by `subagentId`, icon `robot`, `panel.tabs.agent`).

### 7.2 `pfc-host` teleport target
`PanelTabs.vue:559` renders `<div ref="pfcHostEl" class="pfc-host" />`; `pfcHostH` tracked by ResizeObserver (`:420-435`) and published as `--pfc-host-h` on `.pt-shell` (`:482`). `.pfc-host` CSS (`:646-659`): absolute bottom, `max-width --p-content-max` centered, `padding 0 --space-4 --space-4`, empty state padding 0. Exposed via `defineExpose({ pfcHostEl })` (`:421`) and bridged to the panel API at `App.vue:1194`. This is why the QuestionCard/ApprovalCard/Composer Teleports land inside the side panel when it is expanded.

### 7.3 ConversationPane dock wiring (`apps/desktop/src/renderer/components/chat/ConversationPane.vue`)
- `bashTasks` = background tasks filtered `kind==='bash' || (kind==='tool' && !id.startsWith('question-'))` (`:320-323`); `subagentTasks` = kind subagent (`:324`); running counts (`:325-326`).
- `todoDoneCount` (`:377`); `hasDockWork` (`:378-383`); `dockPanel` ref (`:384`); `toggleDockPanel` (no-op while a question is pending) (`:386-389`); `closeDockPanel` (`:391-393`); `focusGoal` opens `goal` panel (`:395-397`).
- `watch` closes the panel when its backing data disappears (`:399-413`).
- `pendingQuestion = questions[0]` (`:438-440`); `questionBusyKind` (`:442-446`); `pendingApproval = approvals[0]` (`:448-450`); `approvalBusy` (`:452-456`).
- `<ChatDock>` usage at `:1008-1052` (props + `@toggle-dock-panel` / `@close-dock-panel`).

### 7.4 Supporting UI atoms
- `StatusDot.vue` (`packages/app-ui/src/components/ui/StatusDot.vue`): 7px dot; states ok/error/suspended/idle by color; `running` = accent with `::after` pulse `animation: kw-dot-pulse 1.4s var(--ease-out) infinite` (scale 1→2.7, opacity 1→0) (`:55-66`).
- `Spinner.vue` (`packages/app-ui/src/components/ui/Spinner.vue`): SVG arc rotated via WAAPI `{duration:850, iterations:Infinity}` (`:27-31`), size variants; reduced-motion cancels (`:18-25`).
- `WorkingIndicator.vue`: animated "face" with glance/blink keyframes (`wi-glance`/`wi-blink` 2.4s `--ease-in-out`).
- `JumpToBottomPill.vue`: pill button with `jump-pill` transition (opacity + `translateX(-50%) translateY(8px)`, `--duration-base`), text `conversation.backToBottom`, `arrow-down` icon (`:11-59`).
- `OutputPanel.vue`: mono output block, `max-height: 12*1lh`, empty italic faint (`:12-40`).
- `ToolDisclosure.vue`: head row with leading slot, `.tl-lead` slots, `.tl-tail` slots, status glyph, chevron rotate 90deg on open (transition `--duration-base`), body grid-rows 0fr↔1fr (`--duration-base`), dashed left rule via `repeating-linear-gradient` (`:181-208`). Toggle tracks `ui_element_toggled {element:'tool_call', sample_rate:1}`.
- `Badge.vue`: pill/spans; `sm` variant height 18px/pad 7px/11px (`:29-31`).
- `Button` `:keys` prop (`packages/app-ui/src/components/ui/Button.vue:15-32`) renders keyboard-cap chips from `formatShortcutKeys`; hidden on coarse pointers (see ApprovalCard/QuestionCard container rules).

### 7.5 Verification note about i18n keys
All i18n keys above exist in `packages/app-i18n/src/locales/en/`:
- `approval.ts` (titles `approval.title.*`, `allowOp`, `opVerb.*`, `approve/approveSession/approvePlan/reject/revise/rejectAndExit/feedback/feedbackSubmit/feedbackCancel/feedbackPlaceholder/expandPlan/collapsePlan/browserDetails/danger`, `field.*`, `searchQueryLabel/searchScope`, `subagentBadge`).
- `question.ts` (`back/nextQuestion/otherLabel/otherPlaceholder/submit/dismiss/minimize/expand/hint`).
- `tasks.ts` (`dockTasks/dockBash/dockSubagent/todoProgressTitle/stateDone/stateFail/stateCancelled/running/closePanel/openPanel/emptyTasks/emptyTodo/stop/openDetail/toBackground/collapse/expand/transcriptLoadError/copyCommand/copyOutput/copied/timingRunning/timingDone`).
- `status.ts` (`planLabel/planOn/planOff/workModeDismiss/planEmptyArmed/planEmptyIdle/goalLabel/goalPause/goalResume/goalCancel/goalCancelConfirm/goalCancelConfirmYes/No/goalDoneWhen/goalEdit/goalEditSave/goalEditDiscard/goalEditTooLong/goalStatus*/timeUnit*/statusPanelTitle/statusModel/...`).
- `tools.ts` (`plan.review.{pending,approved,rejected,cancelled}`, `plan.selectedOption/feedback/pathOnlyHint`, `ask.collected/answered/unanswered`, `output.waiting/empty/unavailable`, `bgTask.*`, `browser.actions.*`).
- `conversation.ts` (`notification.*`, `cron.*`, `goal.*`, `backToBottom`, `loadOlder`, `loadingOlder`).
- `browser.ts` (`actions.*`, `elementsAtLeast/Count`, `tabsCount`, etc.).

No `question.hint` usage was found in a component; the key exists but the hint line is not rendered by QuestionCard (keyboard support is implemented but undisclosed in the card body).

---

## 8. Quick rebuild checklist (per interactive element)

- Dock pills: `WorkPill` (`Pill` button) → `onPillClick` → `toggle-dock-panel`; collapse via `planDockPillCollapse` + `.pill-collapsed > span{display:none}`; hover overlay `::after`.
- Panel head actions: goal edit/pause/resume/cancel/close; plan open/dismiss-mode/close; each an `IconButton size="sm"` with an i18n label/tooltip.
- Panel bodies: `TasksPane` (per-row stop button, clickable rows → `openAgent`), `SubagentGrid` (cards, hover-reveal stop), `TodoCard` (spinner/check glyphs), `GoalPanel` (edit textarea + save/discard), `PlanPanel` (open path, review rows).
- ApprovalCard: per-kind bodies; 3-button or plan-option footer; number-key/enter/escape/mod-enter shortcuts; feedback textarea; minimize/expand 220ms height animation; telemetry `approval_decision`.
- QuestionCard: multi-step; single/multi/other; arrow/space/number/enter/escape keys; highlight scroll-follow; 220ms height animation.
- Notices: `GoalNotice` (eye toggle), `CronNotice` (status head), `NotificationCard` (ToolDisclosure rows + output), `QuestionNotificationCard`/`AskAnswerReceipt` (answer receipts).
- Task panels: `BashTaskPanel` (copy command/output, jump-to-bottom, status), `AgentDetailPanel` (clamped prompt toggle, transcript, load-older sentinel), `ActivityRun` (folding head, live receipt strip), driven by `tasks.ts` + `useTaskOutputStream.ts`.
