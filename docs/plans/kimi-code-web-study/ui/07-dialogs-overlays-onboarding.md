# 07 — Dialogs, Overlays & Onboarding (source-level study)

Source root: `/mnt/sda3/work/projects.old/cli/kimi-code/`
Scope: dialogs/sheets/menus/tooltips/toasts, confirm + workspace dialogs, OAuth login, model pickers, onboarding, and the full overlay/context-menu inventory. Every `file:line` points at the checked-in source.

Design tokens referenced throughout live in `packages/app-ui/src/style.css`:
- z-index ladder (`packages/app-ui/src/style.css:462-478`): `--z-base:0`, `--z-raised:1`, `--z-sticky:100`, `--z-dropdown:200`, `--z-overlay:300`, `--z-modal:400`, `--z-modal-dropdown:500`, `--z-toast:600`, `--z-tooltip:650`, `--z-max:9999`.
- durations/easing (`packages/app-ui/src/style.css:502-516`): `--ease-out:cubic-bezier(0.16,1,0.3,1)`, `--ease-in-out:cubic-bezier(0.4,0,0.2,1)`, `--duration-fast:120ms`, `--duration-base:160ms`, `--duration-slow:260ms`, `--duration-tooltip:300ms`, `--duration-flash:1200ms`.
- menu geometry (`packages/app-ui/src/style.css:338-345`, `421-422`): `--dialog-pad-x:22px`, `--menu-pad:3.5px`, `--radius-menu-item:calc(--radius-lg - --menu-pad - --p-hairline)`, `--menu-item-padding-block:5px`, `--menu-item-padding-inline:9px`.
- Toast positions type (`packages/app-core/src/api/types.ts:24`): `AppNoticePosition = 'top-center' | 'top-right' | 'bottom-center' | 'bottom-right'`.

---

## 1. Dialog / Sheet primitives

### 1.1 `packages/app-ui/src/components/ui/Dialog.vue`

Props (`Dialog.vue:8-33`) — defaults shown:
- `open: boolean` (required)
- `title?: string`, `ariaLabel?: string`, `description?: string`
- `closeOnOverlay?: boolean` (default `true`), `closeOnEsc?: boolean` (default `true`), `forwardEsc?: boolean` (default `false` — when set the Esc keydown is *not* consumed so an ancestor can handle it; used by SettingsDialog)
- `size?: 'sm'|'md'|'lg'|'xl'` (default `md`)
- `panelClass?: string`, `panelStyle?: StyleValue`
- `height?: 'auto'|'fixed'` (default `auto`)
- `padded?: boolean` (default `true`) — off adds `ui-dialog--flush` (body padding 0)
- `hideClose?: boolean`
- `level?: 'raised'|'grouped'` (default `raised`) — `grouped` swaps panel bg to `--color-bg`
- `initialFocus?: HTMLElement | string | (() => HTMLElement|null|undefined)`
- `focusOnOpen?: boolean` (default `true`)

Emits (`Dialog.vue:35-38`): `update:open`, `close`.

Stack/focus mechanics:
- `dialogId = Symbol('kimi-dialog')` and `isTop = topDialogId.value === dialogId` (`Dialog.vue:45-46`). Only the top dialog is `aria-modal` and `inert` (`Dialog.vue:152-154`).
- `FOCUSABLE` selector = `a[href], button:not([disabled]), textarea:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])` (`Dialog.vue:48-49`).
- `close()` emits `update:open=false` + `close` (`Dialog.vue:51-54`).
- Manual Tab trap in `onKeydown` (`Dialog.vue:72-98`): if not open/not top → return; Escape → `preventDefault`+`stopPropagation`, and `close()` only when `closeOnEsc`; Tab → wrap first/last (`shift` at first → focus last, plain at last → focus first), and if no focusables focus the panel.
- `onOverlayClick` closes only when the click target is the overlay itself (`Dialog.vue:100-102`), wired `@mousedown="onOverlayClick"` (`Dialog.vue:145`).
- `watch(open)` (`Dialog.vue:104-126`): on open → `pushDialog(dialogId)`, remember `previouslyFocused = document.activeElement`, and after `nextTick` focus `resolveInitialFocus() ?? first focusable ?? panel`; on close → `removeDialog(dialogId)` and restore focus to `previouslyFocused` after `nextTick`.
- `resolveInitialFocus` handles function / selector-string / element (`Dialog.vue:60-70`).
- Global `window.addEventListener('keydown', onKeydown)` at setup and removal + stack cleanup + focus restore on `onBeforeUnmount` (`Dialog.vue:128-140`). Note the keydown is attached once for the component's life and guarded by `props.open && isTop`.

Template (`Dialog.vue:143-174`): `<Teleport to="body">` → `v-if="open"` overlay div (`@mousedown=onOverlayClick`) → panel `div.ui-dialog` with classes `ui-dialog--${size}`, `panelClass`, `ui-dialog--flush`, `ui-dialog--fixed-height`, `ui-dialog--grouped`, `role="dialog"`, `aria-modal=isTop`, `aria-label=ariaLabel ?? title`, `:inert="!isTop"`, `tabindex="-1"`. Slots: default `head` (title/description + close IconButton with `t('common.close')`), default body, named `foot`. Close button suppressed when `hideClose`.

Animations/styles:
- Overlay: `position:fixed; inset:0; z-index:var(--z-modal); align/justify center; padding var(--space-6); background rgba(13,17,23,0.28); animation: kimi-dialog-overlay-in var(--duration-base) var(--ease-out)` — `{from opacity:0}` (`Dialog.vue:177-191`).
- Panel: `border-radius var(--radius-xl); box-shadow var(--shadow-xl); animation: kimi-card-in var(--duration-slow) var(--ease-out)` (`Dialog.vue:192-203`). `kimi-card-in` is defined in `apps/desktop/src/renderer/style.css:341-344`: `from {opacity:0; transform: translateY(8px) scale(0.995)} to {opacity:1; transform:none}`.
- Widths (`Dialog.vue:204-210`): sm `min(360px,100%)`, md `min(440px,100%)`, lg `min(640px,100%)`, xl `min(880px,100%)`; fixed height `min(680px, calc(100vh - var(--space-8)*2))`.
- Head (`Dialog.vue:211-226`): flex, padding `20px var(--dialog-pad-x) 14px`; title `--text-lg 500`; desc muted `--text-base`; close `margin-top:-2px`.
- Body padding `4px var(--dialog-pad-x) 18px; overflow:auto` (`Dialog.vue:227`). Foot right-aligned gap 10 (`Dialog.vue:228-234`).
- Mobile ≤640px (`Dialog.vue:236-264`): overlay aligns to bottom, full-width panel, max-height `calc(var(--app-height,100dvh)*0.86)`, top-only radius `var(--radius-xl) var(--radius-xl) 0 0`, and `animation: ui-dialog-sheet-up var(--duration-slow) var(--ease-out)` (`@keyframes ui-dialog-sheet-up`: `from translateY(101%) to translateY(0)`). Safe-area bottom padding.

### 1.2 `packages/app-ui/src/components/ui/Sheet.vue`

Minimal sheet primitive: props `open`, `title` (`Sheet.vue:6`); emits `update:open`, `close` (`Sheet.vue:8`). `<Teleport to="body">` → `v-if="open"` scrim (`@mousedown.self="close"`) → `div.ui-sheet role="dialog" aria-modal="true"` with a drag handle, optional head (title + close IconButton `t('common.close')`), body slot (`Sheet.vue:18-33`).
Styles: scrim `z-index:var(--z-modal)` align flex-end, `background rgba(13,17,23,0.45)` (`Sheet.vue:36-44`); sheet max-height 86vh, top radius, `--shadow-xl` (`Sheet.vue:45-55`); handle 36×4 (`56-63`); head/body padding (`64-71`). No enter/leave transition (it mounts instantly).

### 1.3 `packages/app-components/src/dialogs/BottomSheet.vue`

Mobile bottom sheet, documented prop `modelValue` (not `open`), `title`, `closeOnEsc` (default true) (`BottomSheet.vue:8-15`); emits `update:modelValue`, `close`. Increments the shared `openSheetCount` on open and decrements on close, and attaches a `document` keydown Escape handler that calls `close()` when `closeOnEsc` (`BottomSheet.vue:31-46`). `<Transition name="sheet">` with `.sheet-root` (fixed inset, `z-index:var(--z-overlay)`, column justify-flex-end), `.sheet-scrim` (`rgba(13,17,23,0.45)`, click closes), `.sheet-panel` (role dialog, top-radius, `--shadow-xl`, max-height `calc(var(--app-height,100dvh)*0.86)`), grab handle button labelled `t('mobile.closeSheet')` (`BottomSheet.vue:49-69`, styles `71-163`).
Transition (`BottomSheet.vue:147-162`): enter/leave `opacity var(--duration-slow) var(--ease-out)`, panel `transform var(--duration-slow) var(--ease-out)` with `translateY(102%)` from/to.

### 1.4 `dialogStack` / `menuStack`

`packages/app-ui/src/composables/dialogStack.ts`:
- `openDialogCount = ref(0)` (`:3`), `openSheetCount = ref(0)` (`:5`), module-level `dialogStack = ref<symbol[]>([])` (`:7`), `topDialogId = computed(last)` (`:9`).
- `pushDialog(id)` appends and `openDialogCount++` (`:11-14`); `removeDialog(id)` splices lastIndexOf and floors count at 0 (`:16-23`).

`packages/app-ui/src/composables/menuStack.ts`:
- `openMenuCount = ref(0)` (`:3`), `anyMenuOpen = computed(count>0)` (`:5`), module-level `Set<MenuSurfaceElement> surfaces` (`:11`).
- `registerMenuSurface(el)` adds + increments, returns idempotent release that decrements (`:13-22`); `registerExternalMenuSurface()` for non-DOM menus (`:24-32`); `isInOpenMenuSurface(el)` true if el is/inside any surface (`:34-40`); `trackMenuSurface(open, el)` watches and (un)registers with `flush:'post'` (`:50-65`).

`packages/app-ui/src/components/ui/Menu.vue`: prop `role?: 'menu'|'dialog'|'listbox'` (default `menu`) (`Menu.vue:5`); on mount `registerMenuSurface(el)` and release on unmount (`Menu.vue:11-14`); styles `min-width:180px; padding var(--menu-pad); background var(--color-menu-bg); backdrop-filter var(--p-menu-backdrop); border hairline; border-radius var(--radius-lg); box-shadow var(--shadow-menu)` (`Menu.vue:23-36`).

`packages/app-ui/src/composables/menuNavigation.ts:1-9` — `menuNavigationIndex(key, shiftKey, index, count)` handles `ArrowDown/ArrowUp/Home/End/Tab`: returns `null` for other keys, `-1` for empty, `0`/`count-1` for Home/End, else wraps with direction (`ArrowUp` or shift+Tab → −1).

### 1.5 `Tooltip.vue` + `TooltipBubble.vue`

`packages/app-ui/src/components/ui/Tooltip.vue` — thin delegating wrapper: props `text?`, `keys?: string[]`, `placement?: 'top'|'bottom'|'left'|'right'` (default `top`), `maxWidth?: number` (default `280`), `maxLines?: number` (default `6`) (`Tooltip.vue:7-21`); renders a `span.ui-tip{display:contents}` wrapper and the `TooltipBubble` with `:delegate="trigger ?? null"` (`Tooltip.vue:26-38`).

`packages/app-ui/src/components/ui/TooltipBubble.vue` — the implementation:
- props `target?`, `delegate?`, `text?`, `keys?`, `placement?`, `maxWidth?`, `maxLines?` (`TooltipBubble.vue:10-28`).
- Constants `GAP=6`, `MARGIN=8`, `SHOW_DELAY=150` ms (`TooltipBubble.vue:30-32`).
- `anchor()` returns `target`, else `delegate.firstElementChild ?? delegate` (`:44-49`).
- `position()` computes above/below/left/right, flips against viewport (top↔bottom, left↔right) and clamps to `MARGIN` (`:51-90`).
- Suppression: `tooltipSuppressed()` = `anyMenuOpen && !isInOpenMenuSurface(anchor)` (`:92-94`) — tooltips are hidden while a menu is open (except inside the menu surface).
- `show()` waits `SHOW_DELAY` before opening, then sets `positioned=true` to fade in (`:96-112`); `hide()` clears timer and resets (`:114-119`).
- Event wiring (`:121-206`): direct mode listens `pointermove` (with `isSyntheticPointerMove` guard), `mouseleave`, `focusout`; delegate mode listens `pointermove`/`mouseout`/`focusout` scoped to the `.ui-tip` owner and auto-hides on childList mutations. `focusin` requires `:focus-visible`.
- Watches (`:203-225`): target/delegate change → hide+re-attach; `anyMenuOpen` → hide when a foreign menu opens; `text` → hide on empty; `open` → subscribe `subscribeViewportChange(hide)` (window resize dismiss, `packages/app-ui/src/composables/viewportDismiss.ts:1-30`).
- Template (`:241-257`): `<Teleport v-if="open" to="body">` bubble `role="tooltip"`, `max-width`/`top`/`left`, `--tip-lines`; when `keys.length>0` renders a label + `<Kbd variant="button">`, else plain text.
- Styles (`:259-295`): `position:fixed; z-index:var(--z-tooltip)`; `-webkit-line-clamp: var(--tip-lines)`; `background var(--color-text); color var(--color-bg); font-size var(--text-xs); pointer-events:none; opacity:0; transition: opacity var(--duration-fast) var(--ease-out)`; `.positioned{opacity:1}`.

### 1.6 `Toast.vue` + `toastTypes.ts` + `useToastTimer.ts`

`packages/app-ui/src/components/ui/toastTypes.ts`: `ToastVariant = 'info'|'success'|'warning'|'danger'` (`:4`); `ToastPosition = AppNoticePosition` (`:5`); `ToastAction { label; onClick({dismiss}) }` (`:7-10`); `ToastOptions` (`:12-26`): `layout?: 'card'|'bar'`, `variant?`, `title?`, `message?`, `details?`, `copyLink?`, `actions?`, `body?: Component`, `duration?`, `position?`, `mode?: 'stack'|'replace'`, `running?`, `dismissLabel?`.

`packages/app-ui/src/components/ui/Toast.vue`:
- Defaults `layout:'card'`, `variant:'info'`, `title:''` (`Toast.vue:11-15`).
- Timer duration (`Toast.vue:25-28`): `props.duration ?? (layout==='bar' ? 8000 : variant==='danger' ? 12000 : 6000)`; expire → emit `close`.
- `toggleDetails()` pauses the timer while details are open, resumes on close (`:39-43`); `resume()` no-ops while details open (`:34-37`).
- `copyText()` sets `copied` for 1400 ms (`:45-54`); `copyDetails()` builds title + message + `warnings.diagnostics` + `label: value` lines (`:56-65`).
- Bar layout (`:73-105`): `role="status"`, pause on `pointerenter`, resume on `pointerleave`; success/running shows Spinner else check Icon; inline `<button.ui-toast__link>` per action; close IconButton labelled `dismissLabel ?? t('common.dismiss')`.
- Card layout (`:106-160`): icon by variant (success=check, danger=close, warning=alert-triangle, info=info) in a soft circle; title/message; action row with copyLink (`copyLink.copiedLabel/label`), Show/Hide details (`warnings.hideDetails`/`showDetails`), Copy details (`warnings.copied`/`copyDetails`), then per-action buttons; `<dl>` of details rows; close IconButton.
- Styles (`:163-300`): card `width:360px; padding 13px 14px; radius var(--radius-lg); box-shadow var(--shadow-sm)`; icon 20px soft-accent circle; danger border `color-mix(danger 35%)`; links accent underlined on hover with focus ring; details block on `--color-surface-sunken`; bar layout `padding 4px 6px 4px 14px`, links inside `:deep(button)`.

`packages/app-ui/src/components/ui/useToastTimer.ts`: `run(ms)` sets timeout + deadline (`:14-20`); `pause()` stores `remaining` (`:22-27`); `resume()` recomputes from remaining (`:29-34`); `dispose()` (`:36-40`). Initial duration adds +5000 on coarse pointers (`matchMedia('(hover: none)')`) (`:42-46`).

---

## 2. Confirm dialogs & BottomSheet

### 2.1 `packages/app-components/src/dialogs/ConfirmDialog.vue`
Props (`ConfirmDialog.vue:6-18`): `open`, `title`, `message?`, `confirmLabel?`, `cancelLabel?`, `variant?: 'primary'|'danger'` (default `danger`), `loading?`, `initialFocus?: 'confirm'|'cancel'` (default `confirm`). Emits `update:open`, `confirm`, `cancel`.
- `onCancel()` blocked while `loading` (`:28-32`).
- Global Enter-to-confirm (`:34-55`): a window keydown that fires `confirm` only if target is not a button/anchor/textarea/select/input; attached at setup, removed on unmount.
- Template: wraps `Dialog` with `height="auto"`, `:initial-focus` = `.confirm-dialog__cancel` or `.confirm-dialog__confirm`, `:close-on-esc="!loading"`, `:close-on-overlay="!loading"`; body is `<p.confirm-dialog__message>` (`white-space:pre-line`); foot = secondary Cancel (`cancelLabel ?? t('common.cancel')`) + `variant` Confirm (`confirmLabel ?? t('common.confirm')`) (`:58-95`).

### 2.2 `packages/app-components/src/dialogs/ConfirmDialogHost.vue` (global single-slot host)
Uses `useConfirmDialog`; renders `ConfirmDialog` only when `current !== null`, keyed by `current.seq`, always `:open="true"`, `:loading="busy"`, `@confirm="runAction"`, `@cancel="settle(false)"` (`ConfirmDialogHost.vue:5-27`).

### 2.3 `packages/app-client/src/composables/useConfirmDialog.ts`
Module-level single slot: `current = ref<ConfirmRequest|null>` (`:21`), `busy = ref(false)` (`:22`), `isConfirmOpen = computed(current!==null)` (`:23`).
- `settle(ok)` resolves and clears but no-ops while busy (`:25-30`).
- `runAction()` (`:32-50`): if no `action`, `settle(true)`; else set busy, await action, resolve true or reject on throw, always `busy=false`.
- `confirm(options)` (`:54-61`): returns `Promise.resolve(false)` if busy; otherwise settles any existing request `false` first, then stores a new request with an incrementing `seq`.
- `ConfirmOptions` (`:5-13`): `title`, `message?`, `confirmLabel?`, `cancelLabel?`, `variant?`, `initialFocus?`, `action?`.

Host selection in `App.vue:2722-2723`: `<BrowserOverlayConfirmHost :active="browserConfirmUsesNativeSurface" />` and `<ConfirmDialogHost v-if="!browserConfirmUsesNativeSurface" />` — the native browser-overlay surface is used when available, else the in-app host.

---

## 3. Workspace dialogs

### 3.1 `packages/app-components/src/dialogs/AddWorkspaceDialog.vue` (browse/search/add-many)
Props (`AddWorkspaceDialog.vue:19-28`): `browseFs(path, signal)`, `searchFs(root, query, signal)`, `getFsHome()`, `mkdirFs?`, `defaultPath?`, `hostId?`, `error?`, `multiple?`. Emits `add(root)`, `addMany(paths)`, `close`.
State: `loading`, `browseFailed`, `browseError`, `currentPath`, `parentPath`, `entries`, `searching`, `searchFailed`, `searchResults`, `createOpen`, `newFolderName`, `createError`, `creatingFolder`, `pathInput`, `pathEditing`, `activePathIndex`, `selected` (`:36-63`, `:97-100`, `:354`). `isRemote = hostId !== undefined` (`:49`), `hostName` from `hostsStore().displayName` (`:50`), `showBrowser = !browseFailed` (`:51`).
Behavior:
- Navigation uses abortable tokens: `navigate(path, keepPathDraft, preserveOnFailure)` (`:153-192`) with `navigationToken`/`AbortController`.
- Search is debounced 220 ms (`:338`); path typing navigates after 160 ms (`:342`).
- Folder-name validation `isValidFolderName` rejects `.`/`..`, slashes, control chars, Windows reserved names `con|prn|aux|nul|com1-9|lpt1-9` (`:194-207`); `joinChildFolderPath` handles windows/posix separators (`:209-215`); `mkdirErrorMessage` maps FS error codes to `workspace.newFolder*` strings (`:217-225`).
- Keyboard nav in path combobox: `onPathKeydown` ArrowUp/Down wraps through `visibleEntries` and `scrollIntoView({block:'nearest'})` (`:415-428`); `onPathEnter` opens the active entry or adds the typed path (`:406-414`).
- Multi-select: `toggleSelect`/`isSelected` (`:365-373`); `submitPrimary` emits `addMany([...selected])` or `addMany([currentPath])` / `add(currentPath)` (`:375-388`); `handlePathAdd` adds the typed path (`:390-403`).
- Create-folder flow: `toggleCreateFolder`/`cancelCreateFolder` focus management, `submitCreateFolder` with error focus+select (`:234-318`); Esc in the create bar cancels (`:313-318`).
- Labels: `primaryLabel` = `workspace.openThisFolder` / `workspace.addFolders {n}` / `workspace.addCurrentFolder` (`:359-363`); `primaryTooltip` = currentPath (`:358`).
IPCMS wiring: `onMounted(loadInitial)` uses `defaultPath` else `getFsHome()` (or remote browse) (`:430-458`); `onUnmounted` aborts controllers/timers (`:460-468`).
Template (`:471-656`): `Dialog size="lg" :padded="false" :initial-focus="() => pathField?.el ?? null"`, `:close-on-esc="!creatingFolder"`, `:close-on-overlay="!creatingFolder"`, `:hide-close="creatingFolder"`. `.pathbar` = Up IconButton (`workspace.up`, arrow-up), Input combobox (`workspace.pathPlaceholder`), Spinner while searching, add IconButton (`workspace.add`, plus), New folder Button (`workspace.newFolder`, folder-plus). `.createbar` row = folder-plus icon + Input (`workspace.newFolderPlaceholder`) + Create (`workspace.newFolderSubmit`) + Cancel (`workspace.cancel`), error `role="alert"`. Folder list = rows with Checkbox (multi) + folder button (folder-closed icon, name), search-failed Banner with retry (`fileTree.retry`), empty states (`workspace.searching`, `workspace.noFilterMatch {q}`, `workspace.noSubfolders`). Browse/copy failure Banners. `.actions` = ghost Cancel (`workspace.cancel`) + primary (tooltip-wrapped) submit.
Styles: `.folder-row` hover/active `--color-hover`, transition background `--duration-fast` (`:758-765`); focus ring on `.folder-open` (`:783`); footer top hairline (`:795-801`); touch min-height 44px + wrap at ≤640px (`:803-807`).

### 3.2 `packages/app-components/src/dialogs/WorkspaceEditDialog.vue` (create/edit + host picker + import)
Constants `LOCAL_SOURCE=''`, `MANAGE_HOSTS='__manage__'` (`WorkspaceEditDialog.vue:9-10`). Props (`:14-33`): `mode:'create'|'edit'`, `initialName?`, `initialDirs?`, `initialHostId?`, `pick()`, `pickRemote?(hostId,path)`, `hosts?`, `manageHosts?`, `importProjectConfig?(primary,hostId)`, `busy?`. Emits `submit {name,dirs,hostId,projectConfigDirs}`, `cancel`.
- `sourceOptions` (`:97-105`): local device (`workspace.dialog.localDevice`) + remote hosts (label+`host.host · workspace.hostState.<state>`, disabled when blocked) + Manage hosts (`workspace.dialog.manageHosts`, `arrow-up-right` icon). `showSourceField` only in create mode with hosts/manage (`:106`).
- `watch(sourceId)` (`:117-129`): selecting MANAGE_HOSTS reverts and calls `manageHosts()`; switching host clears dirs and re-prefills name.
- `addDirectory`/`importDirs` with busy/picking/importing/blocked guards (`:144-188`); `appendDirs` de-dupes (`:138-142`); `removeDir` (`:190-195`); `promoteDir` moves to front, announces `workspace.dialog.primaryChanged {name}` to an sr-only `role="status"`, and refocuses the previous primary (`:197-207`).
- `canSubmit` (`:209-211`); `submit()` de-dupes dirs and filters `projectConfigDirs` to kept dirs (`:213-222`).
Template (`:235-385`): `Dialog size="md"` class `we-panel`, `:initial-focus` name input, `:close-on-overlay/:close-on-esc = !busy`, `:hide-close="busy"`. Source Select; Name Input (`workspace.dialog.nameLabel`/`namePlaceholder`, enter submits, IME-aware); dirs header with Import (`workspace.dialog.importProjectConfig`, download icon, tooltip) and Add (`workspace.dialog.addDirs`, plus); empty drop button (`workspace.dialog.emptyDirs` / `emptyDirsFrom {device}`); dir rows with folder icon, tooltip name, primary Badge (`primaryBadge`) or Set-as-primary Button (`setPrimary`), remove IconButton (`removeDir`, close icon, hidden for the sole row in edit mode). Import hints (`importProjectConfigEmpty`/`Failed`). Foot = ghost Cancel (`workspace.cancel`) + Tooltip-wrapped primary Create/Save (`workspace.dialog.create`/`save`), tooltip shows `submitHint` (`submitMissingDirs`/`submitMissingName`).
Styles: `.ui-dialog.we-panel { width:min(540px,100%) }` (`:563-567`); dir primary button opacity toggles on hover/focus-within, forced visible on `@media (hover:none)` (`:509-534`); grid adapts at ≤560px.

### 3.3 `packages/app-components/src/chat/WorkspaceTrustDialog.vue`
Props `open`, `busy?` (`WorkspaceTrustDialog.vue:6-9`); emits `trust`, `reject`.
- `Cmd/Ctrl+Enter` anywhere triggers `trust` while open & not busy (`:18-24`).
- `onDialogClose` emits `reject` unless busy (`:26-28`).
Template: `Dialog size="md" :padded="false" hide-close :focus-on-open="false"` aria-label `workspace.trust.title`. `.trust-text` title (`workspace.trust.title`) + desc (`workspace.trust.desc`). Two row buttons: **A.** Trust project (`workspace.trust.trustAction`) with `<Kbd :keys="['mod','enter']">`; **B.** `workspace.trust.rejectAction`. Rows are buttons with `.opt-key`/`.opt-label`/`.opt-shortcut`; hover `--color-hover`, primary uses `--color-fill-2`, disabled opacity 0.5 (`:62-137`). Mounted by `ConversationPane.vue:1085-1090` (`:open="showTrustDialog" :busy="trustBusy"`, `@trust="onTrustWorkspace"`, `@reject="onRejectTrust"`).

### 3.4 `packages/app-client/src/composables/useWorkspaceTrust.ts`
Module state `rejectedIds`, `trustGateOpen`, `busyByWorkspaceId` (`:4-6`). Derived: `trustError`, `busy`, `showTrustCard` (active workspace + not-trusted or error), `trustDenied`, `trustRejected` (`:28-43`). Functions: `trustWorkspace()` calls client then opens gate on failure (`:49-65`); `rejectTrust()` records id (`:67-71`); `retryTrustRead()` re-reads trust and sets gate (`:73-88`); `gateSubmitForTrust()` returns false + opens gate when a send is attempted before trust (`:90-99`). Subscribes a shared watch that closes the gate when the active workspace changes (`:12-26`).

### 3.5 `packages/app-client/src/composables/useWorkspaceFolderPicker.ts`
Imperative single-slot promise picker: `pickWorkspaceFolders(options)` stores a `WorkspaceFolderPickerRequest {hostId?, defaultPath?, multiple}` and resolves with paths (`:13-22`); `pickRemoteWorkspaceDirs(hostId, defaultPath)` = multiple=true (`:24-26`); `completeWorkspaceFolderPicker(paths)` and `cancelWorkspaceFolderPicker()` ([]) clear the slot (`:28-37`). `App.vue:2685-2697` mounts a second `AddWorkspaceDialog` bound to `folderPickerRequest` and funnels `@add`/`@add-many` into `completeWorkspaceFolderPicker`.

---

## 4. LoginDialog + OAuth device-code flow

### 4.1 `apps/desktop/src/renderer/components/dialogs/LoginDialog.vue`
Props (`LoginDialog.vue:27-39`): `onStartOAuthLogin`, `onPollOAuthLogin`, `onCancelOAuthLogin`, `onGetOAuthRegion?`, `title?`, `remoteHost?`. Detect desktop via `hasDesktopBridge()` (`:18`). Emits `success`, `close`.
- `phase = ref<'choice'|'flow'>('choice')` (`:55`); `REGION_CARDS` = mainland-cn `login.regionCnHint`/`kimi.com` and global `login.regionOverseasHint`/`kimi.ai` (`:57-60`); `FALLBACK_CARD` `login.oauthTitle`/`oauthHint` (`:62`); `regionSupport` fetched on mount → `supported`/`unsupported` (`:64-81`); `loginCards = resolveOAuthLoginCards(...)` (`packages/app-core/src/lib/oauthLoginCards.ts:21-30` — unsupported → single fallback card; pending → region cards disabled).
- `useOAuthLoginFlow` is configured with desktop VS web drivers: desktop uses `createDesktopOAuthAutoOpen(withDesktopLoginSource)` + `createDesktopAuthWake()`, web uses `createWebOAuthAutoOpen()` + `createWebAuthWake()` (`:41-51`).
- `startLogin(region)` sets phase flow and starts the flow (`:83-86`); `copyLink()` copies `verificationUriComplete` for 2000 ms (`:88-94`); `reopenVerification()` `window.open(..., 'noopener,noreferrer')` guarded by `isHttpUrl` (`:96-99`); `close()` cancels flow + emits close (`:101-104`); `formatSeconds` m:ss (`:106-110`).
Template (`:113-216`): `<Dialog v-model:open="open" :size="phase==='choice' ? 'md' : 'sm'" :title="title ?? t('login.title')" :close-on-overlay="false">`. States:
- choice → `ActionCard` per region card with leading `BrandLogo`, title/domain/hint.
- `starting` → Spinner + `login.starting`.
- `device-code` → `BrandLogo`, `login.blockedTitle`/`blockedHint` OR `login.openedHint {time}` with countdown; when `autoOpenBlocked` a primary `login.authorizeInBrowser` button + external-link icon; a quiet `login.notOpened` + `login.copyLink`/`copied` text button.
- `success` → `AuthStateIcon kind="success"`, `login.success`, `login.successHint`.
- `denied` → `AuthStateIcon kind="expired"`, `login.deniedTitle`, `login.expiredHint`, actions Retry (`login.retry`) + Close (`login.closeBtn`).
- `expired` → `login.expiredTitle`/`expiredHint`, Retry + Close.
- `error` → `AuthStateIcon kind="error"`, `login.pollErrorTitle`/`failedTitle`, hint picks `login.host*/poll*/error*` variants for remoteHost, Retry + Close.
Styles: `.nb-cards` column gap `--space-3` (`:218-227`); `.center-body` centered padding `--space-8` (`:229-248`); copy text turns success-colored when copied (`:291`); actions right-aligned (`:293-298`); mobile wrap + scroll at ≤640 (`:300-309`).
Mount (`App.vue:2803-2814`): drives title `hostLoginTitle` and switches callbacks between local handlers and `hostsStore()` when `hostLoginId !== null`; `@success` → `hostsStore().finishLogin()` or `handleLoginSuccess()`.

### 4.2 `packages/app-client/src/composables/useOAuthLoginFlow.ts`
Steps: `'starting'|'device-code'|'success'|'denied'|'expired'|'error'` (`:11`). `MAX_CONSECUTIVE_POLL_FAILURES = 3` (`:50`).
State: `step`, `pollError`, `errorMessage`, `flow` (`OAuthFlowData`), `secondsLeft`, `autoOpenBlocked` (`:53-58`).
- `reachSuccess(dwellMs)` stops timers, drops wake, sets `success`, tracks `oauth_login_step{stage:'success'}`, fires `onSuccess` after `successDwellMs ?? dwellMs` (`:77-91`).
- `startCountdown()` ticks `secondsLeft` down each second (`:93-103`).
- `runPollOnce(intervalSec)` (`:110-169`): null result increments `consecutivePollFailures`, at 3 fails sets `pollError`+`step='error'` and `autoOpen.settle(false,{keepNavigated:true})`; `authenticated` → `reachSuccess(1200)`; `denied` → `step='denied'`; `expired|cancelled` → `step='expired'`; else schedules next poll.
- `scheduleNextPoll(intervalSec)` uses `setTimeout(intervalSec*1000)` (`:171-177`); `pollNow()` fires an immediate poll when waiting for the device code (`:179-184`).
- `startFlow(region)` (`:186-259`): resets state, `step='starting'`, `autoOpen.onGesture()` (pre-opens the tab in the user-gesture window), calls `onStartOAuthLogin`; if already authenticated → `reachSuccess(800)`; else fills `flow`, sets countdown, schedules poll, and subscribes `authWake.subscribe(pollNow)`; `autoOpen.openUrl(...)` may return `false` or a Promise → sets `autoOpenBlocked`.
- `cancelFlow()` (`:261-277`): no-op on success; stops timers, drops wake, `autoOpen.settle(false)`, and if still in `device-code` marks cancelled + calls `onCancelOAuthLogin`.
- `onScopeDispose` disposes + cancels (`:279-284`).
- Telemetry keys: `oauth_login_step` at each transition with `stage`, `method:'oauth'`, `duration_ms`, optional `error_class` (`start_failed`, `poll_failed`, `denied`, `expired`, `cancelled`).

### 4.3 `packages/app-client/src/lib/oauthAuthWake.ts`
`createDesktopAuthWake()` subscribes the `kimiDesktop.onDeepLinkAuth` bridge (deep-link return) **and** `window` `focus` (`:10-27`). `createWebAuthWake()` subscribes `window` `focus` + `document` `visibilitychange` (visible → run) (`:29-43`).

### 4.4 `packages/app-client/src/lib/oauthAutoOpen.ts`
`OAuthAutoOpenDriver` = `{ onGesture?, openUrl(url,flowId): boolean|Promise<boolean>, settle(ok, {keepNavigated?}) }` (`:2-6`). `isHttpUrl` (`:15-22`). `createWebOAuthAutoOpen` opens a placeholder tab **on gesture** (`defaultOpenTab` sets `opener=null`), navigates once per flowId, focuses on repeat, closes on `settle` unless kept (`:36-75`). `createDesktopOAuthAutoOpen(wrapUrl)` calls `kimiDesktop.openExternal` and dedupes per flowId (`:81-107`).

### 4.5 `OnboardingLoginStep.vue` (see §6) reuses the same flow hook (`OnboardingLoginStep.vue:39-46`).

---

## 5. Model pickers & ModelSwitchConfirmDialog

### 5.1 `packages/app-components/src/settings/ModelPicker.vue` (dialog mechanics)
Props `models`, `current`, `starredIds?`, `loading?`, `unavailable?` (`ModelPicker.vue:13-19`). Uses `useDialogFocus(dialogRef, isCoarsePointer ? undefined : searchRef)` (`:59`).
- Shell switches by mobile: `isMobile ? BottomSheet : Dialog` (`:62`); desktop shellProps `{open:true, closeOnEsc:false, title: t('model.title'), size:'lg', height:'fixed', padded:false, focusOnOpen: !isCoarsePointer}`; mobile sheet `{modelValue:true, title, closeOnEsc:false}` (`:63-75`).
- Provider tabs derived from models, `'all'` first (`:77-86`); `filtered` sorts starred first in the all tab (`:88-105`); `selectedIdx` keyboard cursor with wrap (`:127-145`); Esc → `close()`; ArrowDown/Up move; Enter selects (`:127-145`); global document keydown listener (`:147-152`).
- Template (`:172-274`): search Input + clear button (`model.clearSearch`), provider chip strip (`model.providerTabs`), loading (`model.loading`) / unavailable (`model.unavailable`) states, `role="listbox"` list of rows (star toggle `model.starTitle`/`unstarTitle`), footer keyboard hints (arrowup/down `model.hintNavigate`, enter `model.hintSelect`, escape `model.hintClose`).
Styles: clear button fades with `opacity var(--duration-fast)` (`:305-308`); chips `transition background/color var(--duration-fast)` (`:333`); rows list scroll (`:343-359`).

### 5.2 `packages/app-components/src/settings/SecondaryModelPicker.vue`
Custom popover (not a Dialog): trigger `role="combobox"` `aria-haspopup="dialog"` (`:326-339`); menu is a Teleport `role="dialog"` with `role="listbox"` model list + effort flyout `role="listbox"` (`:340-411`). `trackMenuSurface(open, menuRef)` keeps the global menu stack accurate (`:31`). Keyboard (`onKeydown :209-277`): closed → Enter/Space/ArrowDown opens; ArrowUp/Down move models/efforts per `focusColumn`; ArrowRight opens flyout; ArrowLeft/Escape closes; Home/End jump. Hover opens the effort flyout with a 250 ms close delay (`HOVER_CLOSE_DELAY=250`, `:23`, `:38`). Positioning: `positionMenu`/`positionFlyout` with `FLYOUT_WIDTH=188` and viewport flip (`:111-139`); outside pointerdown + scroll/resize close (`:279-303`).
Styles: trigger focus/open border accent + `--p-focus-ring`, transitions `--duration-base` (`:441-451`); chevron rotates `transform var(--duration-base)` (`:478`); flyout left/right placement via `sm-picker__flyout--left/right` (`:513-514`).

### 5.3 `packages/app-components/src/dialogs/ModelSwitchConfirmDialog.vue`
Props `open`, `hint?` (`:6-9`); emits `select(action: ModelSwitchAction)`. `OPTIONS` = new (`model.switchConfirmNew`/Desc), compact (`switchConfirmCompact`/Desc), continue (`switchConfirmContinue`/Desc) (`:17-21`); then a separator and a cancel row (`switchConfirmCancel`/Desc) (`:46-53`). `Dialog height="auto" :padded="false"` title `model.switchConfirmTitle`, close → `choose('cancel')` (`:29`). Rows are buttons with title+desc+chevron-right; hover `--color-hover`; adjacent-row top hairline (`:75-118`).
Store `packages/app-client/src/stores/modelSwitchConfirm.ts`: config `refresh()` from `getClientConfig(MODEL_SWITCH_CONFIRM_CONFIG_NAME)` (`:32-39`); `requestConfirm()` single-slot promise that cancels any pending (`:45-50`); `settle(action)` resolves+clears (`:52-57`); compaction wait helpers `waitCompactionSettled(sessionId, timeoutMs)` / `noteCompactionSettled` with outcome `'completed'|'cancelled'|'timeout'|'request-failed'` (`:59-92`). Hosted in `App.vue:2613-2618` (`v-if="modelSwitchConfirmPending !== null"`).

---

## 6. Onboarding

### 6.1 `apps/desktop/src/renderer/components/onboarding/OnboardingWizard.vue`
Props: `signedIn`, `onStartOAuthLogin`, `onPollOAuthLogin`, `onCancelOAuthLogin`, `onGetOAuthRegion?` (`:14-25`). Emits `complete`, `loginSuccess`, `addProvider` (`:27`).
Steps `STEPS = ['preferences','login']` (`:29`); `stepIndex` + `step` computed (`:31-32`); `next()`/`back()` (`:34-39`).
Telemetry: `reportStepExit(skipped?)` tracks `onboarding_step` once per index (`:46-56`); `reportOutcome('completed'|'abandoned')` tracks `onboarding_completed`/`onboarding_abandoned` with capped `total_duration_ms` (≤3.6e6) (`:58-67`); `watch(step)` reports the previous step duration (`:69-81`). `skip()` reports abandoned on step 0 else completed (`:83-87`); `finish()`/`onAddProvider()` report completed (`:89-99`). `chooseLocale` calls `setLocale` (`:101-103`); theme options `system/light/dark` from `theme.*` (`:106-110`).
Template (`:119-229`): root `div.wizard role="dialog" aria-modal="true"` aria-label `onboarding.welcome.title`. Step 1 `preferences`: `BrandLogo :size="72"`, title/subtitle, Language cards (`onboarding.welcome.languageLabel`) as radio cards with `.opt-radio`, Appearance cards (`themeLabel`) with mini theme previews (`.tp`, `.tp-light/.tp-dark/.tp-half`). Step 2 `login`: `BrandLogo`, title/subtitle, `.wiz-step-fill` centering `OnboardingLoginStep`. Footer `.wiz-foot`: primary Continue (`onboarding.continue`) on preferences, primary Finish (`onboarding.login.finish`) when signed in on login, and ghost Back (`onboarding.back`) + Skip (`onboarding.skip` / `login.skip`).
Styles: root fixed inset `z-index:var(--z-modal)`, `--color-bg` (`:232-242`); `.wiz-body` max-width 560 centered with generous top padding (`:244-252`); `.opt-card` transition border/background `--duration-fast`, selected accent border + `--color-accent-soft`, focus `--p-focus-ring-strong` (`:297-316`); radio indicator transitions (`:333-358`); theme preview tokens (`:360-413`); footer `margin-top:auto` (`:415-432`).

### 6.2 `apps/desktop/src/renderer/components/onboarding/OnboardingLoginStep.vue`
Props `signedIn`, OAuth callbacks (`:22-33`). When signed in shows `.ls-done-card` (check badge, `onboarding.login.loggedInTitle`/`loggedInHint`) (`:107-113`).
- choice phase (`:115-134`): `ActionCard` per region card (`onboarding.login.kimiCnTitle`/Hint, `kimiOverseasTitle`/Hint) with `BrandLogo` leading; a third-party `ActionCard` (`onboarding.login.customProviderTitle`/Hint, bolt icon) shown only when `!isMobile`, emits `addProvider`.
- flow phase (`:136-221`): same six states as LoginDialog (`login.starting`, device-code hero + countdown `login.openedHint {time}` or `login.blockedTitle`/`blockedHint` + `login.authorizeInBrowser`, `login.success`/`successHint`, `login.deniedTitle`/`expiredHint`, `login.expiredTitle`/`expiredHint`, `login.pollErrorTitle`/`failedTitle`), with `backToChoice()` replacing the Close button (`onboarding.back`) next to Retry (`login.retry`).
- `regionSupport` on mount (`:62-66`); `verificationUriComplete` desktop-wraps via `withDesktopLoginSource` (`:68-74`); copy link 2000 ms (`:86-92`).

### 6.3 `apps/desktop/src/renderer/components/onboarding/BrandLogo.vue`
Generated SVG (§ brand-mark) 120×120, props `size` (64), `variant:'system'|'light'|'dark'|'theme'`, `canary` (`:4-8`). `blinkOnce()` toggles a `blink-now` class via classList + `getBoundingClientRect()` reflow, removed after 300 ms (`:14-22`). Eyes `.ch-eyes`/`.ch-eye` are animated globally in `apps/desktop/src/renderer/style.css:371-396`: `kimi-eye-look 16s ease-in-out infinite` (glance right ~7.5s, left ~13.5s) on `.ch-eyes` and `kimi-eye-blink 11s ease-in-out infinite` on `.ch-eye` (single quick blink per cycle); reduced-motion disables both. Click-blink override `kimi-eye-blink-once 0.24s ease-in-out` keyed by `.blink-now .ch-eye` (`style.css:398-406`, keyframes `scaleY 1→0.1→1`). Variant display logic for the tile swap on dark/light in `BrandLogo.vue:74-92`.

### 6.4 `?kimi_onboarded` wiring
`apps/desktop/src/main/app/protocol.ts:65,76` appends `?kimi_onboarded=1` to the renderer URL when the app has already onboarded. `packages/app-client/src/client/useKimiWebClient.ts:680-701`: `readInjectedOnboarded()` reads the query param; if present and not yet stored it writes `ONBOARDED_STORAGE_KEY` (`STORAGE_KEYS.onboarded`); `onboarded = ref(injected || stored)`; `setOnboarded(done)` persists and pings the desktop bridge `kimiDesktop.setOnboarded()`. `useAppDialogs` seeds `showOnboarding = client.onboarded?.value === false` (`packages/app-client/src/composables/useAppDialogs.ts:132-135`) and `completeOnboarding()` calls `client.setOnboarded(true)` + hides (`:142-145`). Mount gated on `initialized && showOnboarding` in `App.vue:2793-2802`.

### 6.5 KimiMascot / KimiMascotPeek (Rive)
`packages/app-components/src/KimiMascot.vue`: loads `@rive-app/canvas` + inline wasm, plays the first state machine (constants `THEME_INPUT='light/dark'`, `CLICK_TRIGGER='click_avator'`, `HOVER_INPUT='hoverspace'`) (`:7-9`, `:29-58`); skips entirely under `prefers-reduced-motion` (`:30`); theme input applied via `useIsDark` (`:25-27`, `:60`); hover/click set input / fire trigger (`:81-87`). Fallback static SVG shown until ready; canvas fades in `opacity 0.25s ease` (`.mascot-canvas.ready`, `:163-175`).
`packages/app-components/src/KimiMascotPeek.vue`: exposes `playEntrance()` and `blinkOnce()` (300 ms class). `.eyes` transitions `transform var(--duration-fast)`; `.blink-now .eyes { transform: scaleY(0.08) }`; `.peek-enter .eyes` runs `peek-enter-blink 0.24s var(--ease-in-out) 0.45s backwards` (keyframes `scaleY 1→0.08→1`) (`:55-87`), reduced-motion disables.

---

## 7. Overlays

### 7.1 `ForcedUpgradeDialog.vue` + `lib/forcedUpgrade.ts`
`apps/desktop/src/renderer/components/ForcedUpgradeDialog.vue`: builds a controller via `createForcedUpgradeController({currentVersion, supported, status, fetchPolicy, check, download, install})` (`:14-22`); `supported` requires non-dev, real version, not preview, and `update.canCheck` (`:16`). Title switches prompt vs progress (`sidebar.forcedUpgradeTitle`/`forcedUpgradeProgressTitle`) (`:39-41`); changelog picks zh/en by locale (`:43-48`); error text maps `target_below_minimum` → `sidebar.forcedUpgradeTargetUnavailable` (`:49-52`); skip text counts down `forcedUpgradeSkipIn {seconds}` → `updateSkip` (`:53-55`). `Dialog :open="visible" :close-on-overlay="false" :close-on-esc="false" hide-close` with `@update:open="() => {}"` (non-dismissible) (`:63-70`). Body per phase (prompt/checking/downloading/downloaded/installing/error) + Markdown changelog block; foot = secondary Skip (disabled until 10 s elapsed), primary Download/Retry/Restart depending on phase; while busy a disabled button shows `percent%` (`:87-95`).
`apps/desktop/src/renderer/lib/forcedUpgrade.ts`: phases `idle|prompt|checking|downloading|downloaded|installing|error|skipped` (`:6`). `isForcedUpgradeRequired` uses semver `lt` (`:20-25`); `desktopMinimumVersion` reads `desktopMinVersion` (`:27-31`). `start()` fetches policy, sets `minimumVersion`, `shownAt`, `skipAvailableAt = shownAt + 10_000`, `remainingSeconds=10`, phase `prompt`, and a 250 ms `setInterval` countdown (`:121-139`). `skip()` gated on countdown (`:141-145`); `upgrade()`→`check()` (`:147-152`); `install()` (`:154-162`); `retry()` re-runs by `errorStage` (`:164-179`); `restart()` → `install()` (`:181-185`). Watch on `deps.status` maps download states to phases (`:187-199`). Telemery `forced_upgrade_state_changed` / `forced_upgrade_action` / `forced_upgrade_prompt_shown` (`:64-85`, `:131`).

### 7.2 `ServerAuthDialog.vue`
`apps/desktop/src/renderer/components/ServerAuthDialog.vue`: password Input autofocused on mount, `submit()` stores credential via `setCredential`, forwards to `kimiDesktop.updateServerCredential`, reloads (`:13-27`); Enter submits (`:29-34`). `Dialog` non-dismissible (`:close-on-overlay/esc=false`, `hide-close`), title `serverAuth.title`, hint with code `KIMI_CODE_PASSWORD` (`serverAuth.hint`), foot primary Connect/Connecting (`serverAuth.connect`/`connecting`). Mounted `App.vue:2383`.

### 7.3 Screenshot overlays
`apps/desktop/src/renderer/screenshot/ScreenshotOverlay.vue` (1133 lines) — a full-screen capture/annotation surface (not inside App; bootstrapped by `screenshot/main.ts:7-9`).
- Strings `STRINGS.zh/en` cover all tool/labels (`:39-102`); `TOOL_KEYS` maps tools→icons (select=pointer, rect=shape-square, arrow=arrow-up-right, pen=pencil, text=typography, number=list-numbers, mosaic=grid-dots) (`:104-112`); `TOOL_BINDINGS` single-key shortcuts `v r o l a p t n m` (`:114-116`).
- `COLORS` palette of 8 (`:122`); default style `{color:COLORS[0], width:4, fill:false, fontSize:24, pixelSize:16}` (`:135`).
- Phases `select|edit` (`:133`); `setContext()` fully resets state and loads the frame image, awaits `img.decode()`, double-rAF on non-win32 (`:824-869`).
- Pointer selection: `onSelectionPointerDown/Up`, `drawRect` with `alt`=centered, `shift`=aspect (`:306-338`, `:269-293`); `beginResize`/`updateResize`/`endResize` 8 handles (`:440-472`); `beginMove`/`updateMove`/`endMove` (`:474-499`).
- Keyboard (`handleKey :648-747`): Esc cancels; Space enables move mode (`setSpacePressed`); Cmd/Ctrl+Z undo, +Shift redo, Cmd+Y redo, Cmd+C copy, Cmd+S save, Cmd+T pin, Enter add (edit) or pick hovered window, Delete/Backspace delete selection, arrows nudge (10 with Shift), tool letter keys; `handleKeyUp` releases Space/Alt/Shift. Right-click: cancel text edit → reset to select tool → reselect → cancel capture (`onContextMenu :517-524`). Wheel adjusts width/font-size/pixel-size with a 60-px accumulator (`onWheel :526-544`).
- `perform(action)` exports PNG then calls `bridge.perform`; for copy/save/pin it arms one "image only" confirmation (`:616-646`).
- Toolbar (`:994-1078`): tools group (IconButtons with per-tool tooltip+keys), undo/redo/trash group, close/pin/save/copy group; properties panel (SegmentedControl shape/line modes, color swatches, width/font/pixel range, fill checkbox); comment textarea (`maxlength 20000`, field-sizing content, Enter adds, Shift+Enter newline); Add-to-conversation primary button with `<Kbd ['enter']>`. Loupe rendered in select phase (`:961-967`). Size chip / move grip / resize handles.
- Styles (`:1082-1133`): `.shot` relative full; frame/canvas/surface absolute; `.shot__dim` z2; selection/hover z5; selection-surface z4 (crosshair, active grabs); fabric canvas z3 pointer-events auto when editing; toolbar z12 (grid: tools/properties/comment/actions/message); size chip; 8 handle cursors; comment textarea focus styles with transitions; focus ring on buttons/textarea/input.
- `screenshot/screenshot.css:3-20` defines the screenshot theme variables (`--shot-toolbar-*`, `--shot-selection`, `--shot-dim`, etc.) in light theme.

`apps/desktop/src/renderer/screenshot/ScreenshotLoupe.vue`: magnifier panel (LOUPE_SIZE/LOUPE_PANEL_SIZE). Strings zh/en (`:15-18`). Reads pixels via offscreen tile (`createLoupeTile`/`readLoupeTile`), nearest-neighbour draw (`:67-88`). `format` hex↔rgba toggled with Shift (`onKeydown/onKeyup :109-125`), copy color on C, `copied` 1200 ms. Position follows pointer and "pins" when the pointer is near the panel (24 px release, 12 px pin) (`:127-138`). Template = canvas image + cross guides + center marker + details (position/color swatch/copy value/hints). Styles: `position:absolute; z-index:10; width:136px; height:216px; transform-origin:top left; will-change:transform` (`:201-216`).

`apps/desktop/src/renderer/pin/PinnedScreenshot.vue` (124 lines): frameless pinned image window (`pin/main.ts`). Fetches `src` and `locale` from query string (`:7-10`). Drag moves the window (`bridge.move`), edge-drag (win32 only) resizes via `pinResizeEdgeAt` (`:22-46`); wheel resizes ±0.1 (`:56-59`); double-click (if not moved) closes (`:52-54`). Close IconButton appears on hover/focus-within (opacity transition) or always on `hover:none` (`:100-123`).

### 7.4 Browser overlay (`apps/desktop/src/renderer/components/browser-overlay/`)
Standalone renderer bootstrapped by `apps/desktop/src/renderer/browser-overlay.ts:6-22` (provides i18n + icon resolver, syncs appearance via `storage` events).

- `BrowserOverlayMenu.vue` (720 lines) — the in-page menu/dialog surface injected over a browser `<webview>`. Bridge `window.kimiBrowserOverlay` with `onConfig/onShown/onHide/activate/submitForm/dismiss/rendered/ready/hidden` (`:23-37`).
  - `applyConfig(next)` (`:145-167`): keeps dialog input/checkbox when updating same request, resets `presented/closing` when new, sets `resolvedPlacement`, computes `reducedMotion` for agent dialogs, then `reportSize()`; re-shows if an update lands before presentation.
  - `reportSize()` measures via `measureBrowserOverlayCard` + ResizeObserver, sends `rendered{requestId,width,height}` deduped (`:169-192`).
  - `show(payload)` first `requestAnimationFrame` sets `presented=true`, focuses first enabled item (`initialFocus==='first-item'`) for menus or the input/cancel/confirm button for dialogs (`:194-224`).
  - `hide(payload)` sets `closing`, waits for `transitionend` on `opacity` or a 220 ms fallback timer, then `completeHide` (`:226-259`).
  - `activate` routes confirm/cancel/auxiliary through `submitForm` when a dialog has input (`:261-268`); `dismiss('dismiss'|'escape')` (`:276-280`).
  - `onKeydown` (`:282-325`): Esc dismiss; dialog Tab wraps visible focusables, Enter on non-input activates confirm.
  - Template: `main.browser-overlay-stage` (`@mousedown.self="dismiss('dismiss')"`) containing either `<Menu>` (list + optional footer split by `footerStart`) or `section.browser-overlay-dialog role="dialog"` with head (annotation number/tag or title), optional agent badge (robot icon), annotation body (`AnnotationScroll` + `AnnotationDetails` + comment row + Switch + Textarea) or plain body (message, files list, preview img, Checkbox, Input/Textarea), footer with auxiliary/cancel/confirm buttons.
  - Styles (`:452-720`): global reset to transparent; menu `opacity:0; transform: scale(0.97) translateY(var(--browser-overlay-pop-shift,-2px)); transition opacity/transform var(--duration-base) var(--ease-out)` → `.is-presented` resets (`:480-502`); dialog stage overlay `rgba(13,17,23,0.28)`, `.is-popover` transparent left-top; dialog `width min(440px,100%)`, `transform scale(0.98) translateY(2px)` → presented scale(1) (`:545-562`); `.is-agent` dialog gets accent border + `browser-agent-dialog-breathe` infinite alternate halo keyframes (`:571-587`); reduced-motion zeroes transitions (`.is-reduced-motion`, media query `:702-708`).

- `BrowserOverlayMenuEntry.vue`: renders each item kind — separator (`MenuItem separator`), section/note copy, choices (SegmentedControl + optional `BrowserOverlayNotice`), zoom (`BrowserOverlayZoomItem`), item (favicon/icon gutter, label with query highlight `<strong.overlay-menu-match>`, metrics, description, ProgressBar, detail, star, check, Kbd, optional inline action IconButtons) (`:18-43`). Tone CSS vars for warning/danger (`:63-64`).

- `BrowserOverlayZoomItem.vue`: label + stepper (`minus` decrease / value / `plus` increase) + reset `refresh`, each an IconButton with label/tooltip/disabled (`:17-61`).

- `BrowserOverlayNotice.vue`: warning badge (alert-triangle) that on hover/focus teleports a small card `position:fixed; z-index:10` placed below (or above) the trigger, with a 150 ms hide delay (`:13-38`, styles `:63-105`).

- `BrowserOverlayConfirmHost.vue`: when `active` (native surface in use), registers a `registerBrowserOverlayDialog({id:'global-confirm', ...})` and mirrors `useConfirmDialog` current/busy into `dialog.show({title,message,confirmLabel,cancelLabel,closeLabel,variant,loading,initialFocus}, String(seq))`; closes when inactive (`:11-41`). The bridge impl is `apps/desktop/src/renderer/lib/browserOverlayDialog.ts` (open/close via `kimiDesktop.browserOverlayOpenDialog/CloseDialog`, outside-pointer cancel, resize re-send) (`:58-139`).

- `AnnotationDetails.vue`: read-only inspector of a captured element — ID, classes (grouped by responsive/theme/interaction/base, expandable, per-pill copy/insert), geometry (Selector/XPath copy, size/position MetricBadges), semantics, data-* attributes, source (page title/url, captured-at absolute time + relative time via `Intl.RelativeTimeFormat`, viewport metrics) with a 30 s clock tick (`:7-46`). Sections use `AnnotationSection` (collapsible) and `AnnotationScroll`.

- `AnnotationSection.vue`: disclosure with chevron rotate `transform var(--duration-base)`, `grid-template-rows 0fr→1fr` transition `var(--duration-base)`, reduced-motion none (`:13-26`).
- `AnnotationScroll.vue`: ScrollArea with top/bottom fade masks driven by scroll/Resize/Mutation observers (`:9-35`).

- `BrowserControlSurface.vue` (`components/browser/BrowserControlSurface.vue`): remote-control overlay rendered in the browser window (`browser-control.ts`). Renders the glowing edge (`control-bloom`/`control-edge`/`control-spectrum`), scan lines, target highlight, click rings, animated pointer with label, and a floating toolbar with status (`statusTitle`/elapsed), a records popover (browser dialog records with per-outcome coloring + Show/Move download actions), unseen badge, and a Take-over button. Keyframes (`:309-317`): `control-blocked`, `control-hold`, `control-appear`, `control-spectrum` (rotate 360), `control-click` (scale 1→2 fade), `control-target`, `control-scan`, plus reduced-motion variants; ring/scan durations `--browser-control-scan-duration`, `calc(var(--duration-slow)*3)`, etc. Pointer transition `transform var(--duration-base) var(--ease-out)` (`:299`); `pointerStyle` sets `transitionDuration:0ms` for instant moves. Takeover label `surface.labels.takeover` + hint `takeoverHint`.

### 7.5 `MediaLightbox.vue` (`packages/app-components/src/chat/`)
Props `media`, `originImg?`, `images?`, `index?` (`MediaLightbox.vue:13-18`); emits `close`. Images delegate to `openImagePreview` (`app-client/lib`), which provides its own gallery/preview and context-menu hook (`:270-294`). For video/non-image it increments `openDialogCount`, remembers `previouslyFocused`, and attaches a window keydown with Esc close + Tab focus trap (`FOCUSABLE='button:not([disabled]), video[controls], [tabindex]:not([tabindex="-1"])'`, `:224-247`). Right-click menu (`copyImage`/`copyPath`/`saveAs`/`reveal`/`openDefault`) is a fixed `Menu` clamped to viewport, closed on outside pointerdown/Esc/resize/blur (`:70-107`, `:249-268`). Template Teleport `role="dialog"` aria-label caption or `mediaPreview.attachmentImage/Video`; close button top-right labelled `model.close`; card/frame media; caption. Styles: `z-index:var(--z-modal)`, scrim `--color-scrim-strong`; close button `z-index:var(--z-modal-dropdown)` with an enlarged `::before` hit area.

### 7.6 `StatusPanel.vue`
Dialog (`<Dialog v-model:open :title="t('status.statusPanelTitle')" @close>`) listing rows (`StatusPanel.vue:89-142`): Model, Thinking (unsupported text `status.modeNotSupported`, SegmentedControl when >1 segment + `cacheNote`, else `effortLabel`), Permission (colored: auto=danger, yolo=warning — `:71-76`), Plan mode on/off, Swarm mode, Tower mode (only when `towerEnabled`), Context (text `status.statusContextValue` + 80px bar), Cost (`$x.xxxx`), Session ID. Rows use a two-column dt/dd layout; mobile stacks at ≤640 (`:204-222`). Mounted `App.vue:2654-2667`.

### 7.7 `GlobalLoading.vue`
Full-screen connecting splash (`packages/app-components/src/GlobalLoading.vue`): `role="status"`, fixed 100vw/100dvh `z-index:var(--z-toast)`, `background:var(--bg)` (`:93-107`). Wordmark SVG animates `gload-pop 0.55s cubic-bezier(0.22,1,0.36,1) both` (keyframes translateY+scale, `:119`, `:151-154`); reduced-motion none. Stage label from `BootStage` (`app.connectingStage*`) + retry suffix (`app.connectingRetrySuffix {n}`) (`:15-40`); issue title/message from `ConnectIssue` kind (`app.connectingIssue*`) (`:42-69`). Wrapped in `Transition name="gload-fade"` in `App.vue:2711-2718` (`.gload-fade-leave-active { transition: opacity 0.28s ease }`, `App.vue:2836-2837`).

### 7.8 `ErrorBoundary.vue`
`onErrorCaptured` sets `failed` (`:15-17`); renders slot while healthy, else `div.error-boundary role="alert"` with optional close IconButton (`closable`), alert-triangle warning icon, `common.errorBoundaryTitle` ("Something went wrong") and a Retry Button (`common.errorBoundaryRetry`) that clears `failed` (`:24-40`). `fullscreen` prop fixes it inset `z-index:var(--z-modal)` (`:55-60`). Used e.g. around SettingsDialog (`App.vue:2621-2651`).

### 7.9 `HostNotice.vue`
Inline status row for remote hosts (`:35-65`): visible only for `disabled|missing|failed` states (`:18`), with icon (alert-triangle when failed else server), title `workspace.hostNotice.<state> {name}` (or `workspace.hostState.retrying`), reason line (known failure text or first error line), and actions — Reconnect (`hostNotice.reconnect`) + Configure SSH (`hostNotice.settings`) when failed, or just Settings. `reconnect()` calls `hostsStore().connect()`; `openSettings()` calls `openHostSettings`. Styled as an inline underlined-link row.

### 7.10 `AppToasts.vue` (see §8.2) and `FileContextMenuHost` (see §9.6).

### 7.11 `SelectionActionBubble.vue` (see §9.5), `TableSelectionContextMenu.vue` (see §9.5).

### 7.12 `PastedTextDialog.vue`
`packages/app-components/src/dialogs/PastedTextDialog.vue`: driven by module-level `pastedTextDialogState` (`dialogs/pastedTextDialog.ts:9-17`). Editable only when `save` provided (`:21`); `dirty` compares draft; close with unsaved changes routes through `useConfirmDialog().confirm({title: composer.pastedTextDiscardTitle, ...Danger})` (`:26-44`). Primary button saves and closes (`:50-54`); copy button 1500 ms feedback (`:56-63`). Template `Dialog size="lg" panel-class="pasted-text-dialog" initial-focus=".pasted-text-dialog__text"` with a readonly-or-editable Textarea (18 rows) and foot Copy/Save-or-Close buttons (icon swaps check/close/copy). `#foot` icons depend on `copied`/`dirty`.
Stats line (`usePastedTextStats`) shows `composer.pastedTextLines {n}` · `pastedTextChars {n}` (`pastedTextDialog.ts:19-25`). Mounted `App.vue:2724`.

### 7.13 `DebugMenu.vue`
Canary-only pill in sidebar (`apps/desktop/src/renderer/components/DebugMenu.vue:144-169`, gated `canary.enabled.value`). Build info from `__KIMI_CLIENT_VERSION__`, `__KIMI_COMMIT_SHA__`, `__KIMI_BUILD_TIME__` (`:11-22`); `openCommit()` opens the GitHub commit (`:26-30`). Menu items: build block (version/short sha/time, opens commit), Update check (`settings.canaryUpdate`) → `updateTracker.check()` with result dialogs (`settings.updateCheckLatest/Unsupported/Failed`), and — on real canary builds — Import stable settings (`settings.canaryImportStable`, confirmed via `useConfirmDialog`). Menu position clamped to viewport (`toggleMenu :103-126`). Pill entrance `dbg-in var(--duration-base)` (`:177-184`).
`UpdateIndicator.vue` (sidebar pill, `:143-192`): pill text per state (`sidebar.update`, `%`, `updateDone`, `updateFailed`), tooltip, Dialog size lg with meta (`updateReleaseDate`, `updateCurrentVersion`), Markdown changelog (`updateWhatsNew`), and foot actions per state — available: Skip (`updateSkip`)/Download (`updateDownloadNow`); downloading: Background (`updateBackground`)/disabled `updateDownloadingButton {percent}`; downloaded: Later (`updateRestartLater`)/Restart (`updateRestartNow`); error: Retry (`updateRetry`); plus optional auto-download Checkbox (`updateAutoDownload`). Pill entrance `upd-in var(--duration-base)` (`:200-207`). Both mounted in `Sidebar.vue:384,396`.

### 7.14 `ScreenshotGuidanceDialog.vue` + `RuntimeEnvironmentDialog.vue`
`ScreenshotGuidanceDialog.vue` (`components/dialogs/`): OS permission/help flow driven by the `kimiDesktop` bridge (`getScreenshotGuidance`/`onScreenshotGuidance`/`screenshotGuidanceAction`). Title/primary action derived from `guide.phase`/`kind`/`platform` (`:18-32`); states restricted / ready / helpOpen (mac shows settings path, reveal app, restart with a confirmation sub-view) / mac permission request / capture description / windows/linux recovery; action buttons Back/Help/primary, restart confirmation Back/Restart (`:142-157`). Esc cancels (`:81-86`). `Dialog size="sm"` non-dismissible.

`settings/RuntimeEnvironmentDialog.vue`: editable `KIMI_CODE_HOME|OAUTH_HOST|BASE_URL|REMOTE_CONTROL_RELAY_URL` fields via `runtimeEnvironmentBridge()` save/reset, invalid-field + general-error states, home autofocus, Save/Reset (`:81-120+`). `Dialog size="md"` non-dismissible-on-overlay.

---

## 8. Toast / notification system

### 8.1 `packages/app-client/src/client/toast.ts`
Imperative singleton toast bus. `createKimiToast(host)` is a Vue plugin that stores the host component + appContext and `mountHost()`s a `div[data-kimi-toast-host]` appended to `document.body` with `render(vnode, container)` (`:19-38`). `onToast(listener)` registers listeners (`:40-45`); `emit()` mounts host lazily then notifies (`:47-50`). `toast(options, key?)` (`:56-62`): for `mode:'replace'` bumps `replaceRevisions[position]` and `nextReplaceRevision`; then emits `{type:'show'}`. `toastReplaceRevision(position='top-center')` (`:52-54`); `dismissToastByKey(key)` emits `{type:'dismiss'}` (`:64-66`). Plugin installed in `main.ts:104` (`app.use(createKimiToast(AppToasts))`).

### 8.2 `packages/app-components/src/AppToasts.vue` (host)
- Subscribes `onToast` (`:37-57`): dismiss removes matching command item; `mode:'replace'` removes prior replace items at the same position (dismissing their keys) before appending. `transitionName(position)` → `app-toast-right` for bottom-right, `app-toast-top` for top-*, else `app-toast-bottom` (`:12-15`).
- Watches `warningsStore().warnings` and reconciles into `noticeItems` by `warningKey`, **reusing** items whose key matches (so operation warnings don't re-animate) (`:69-85`); `closeNotice` dismisses the store warning.
- `noticeVariant` maps severity error→danger, success→success, info→info, else warning (`:92-97`); `noticeOptions` builds title/message/details/copyLink/dismissLabel `warnings.dismiss`/position (`:99-109`).
- `POSITIONS = ['top-center','top-right','bottom-center','bottom-right']` (`:117`); `groups` computed merges command + notice items per position (`:119-141`); `dockStyle` sets `--dock-h` from `dockHeightPx` (`:143-145`).
- Template (`:148-170`): per position group, `div.app-toasts[data-position] aria-live="polite"` containing a `TransitionGroup` with `transitionName(position)` rendering `Toast` per item (supports `options.body` component).
- Styles (`:172-260`): fixed `z-index:var(--z-toast)` max-height 56vh; positions (top-center `top:calc(48px+--space-2)`, top-right right 16px, bottom-center `bottom:24px`, bottom-right `bottom:84px; right:16px; width min(440px,...)`, centered lists `align-items:center`). Transitions: top/bottom enter/leave `opacity+transform var(--duration-base) var(--ease-out)`, leave `--duration-fast`, from/to `translateY(∓6px)`; right enter/leave `translateX(16px)`; `-move` transforms. Mobile ≤640: max-height 50vh, bottom positions offset by `--dock-h`, right spans full width.

### 8.3 `packages/app-client/src/stores/warnings.ts` (operation-failure notices)
Pinia store `kimi.warnings`. `warningKey(warning)` is the stable dedup key (`:19-21`). `normalizeWarning` turns strings into error/warning notices defaulting position `bottom-right` (`:27-36`). `errorDetails(operation, err, sessionId)` builds structured `AppNoticeDetail[]` for network/api/other errors (method/path/url/requestId/phase/timeout/status/contentType/responsePreview/cause, or code/requestId/message/details, or name/message/stack) (`:43-87`). `operationFailureNotice` picks title/message per error class (`warnings.daemonTimeout*/daemonNetwork*/daemonApi*/operationFailed*`), using `sessionConflictErrorMessage` for conflicts (`:89-121`). Store API: `refreshSessionWarnings`, `markSessionWarningShown`, `forgetSessionWarnings`, `setWarnings`, `pushWarning`, `dismissWarning`, `dismissWsError` (drops title `warnings.wsTitle`), `pushOperationFailure` (logs + `traceKeyEvent('operation:failed')` + pushes), `resetWarnings` (`:123-222`). `warningsStore()` helper binds to `clientPinia` (`:224-226`).

---

## 9. Context menus / menus

### 9.1 `useAnchoredMenu` (`packages/app-components/src/composables/useAnchoredMenu.ts`)
Reusable anchored menu controller: `open`, `menuStyle`, `show`, `showAnchored`, `toggle`, `toggleAnchored`, `openAt`, `close`, `place` (`:10-121`). `GAP=4`, `VIEWPORT_MARGIN=8` (`:7-8`). `place(x,y,{flipAboveGap, alignRightTo})` measures the menu, flips above when it overflows the bottom, clamps left, and sets `transformOrigin` + `--menu-pop-shift` (`:48-81`). Closes on outside mousedown, Esc, resize, blur (`:15-46`).

### 9.2 `PanelContextMenu.vue` + `lib/panelTabContextMenu.ts`
`PanelContextMenu.vue` (`packages/app-components/src/panel/`): props `items[{id,label,icon?,disabled?}]` (`:6`); `show(x,y,trigger,keyboard)` stores `returnFocus` and focuses first enabled on keyboard open (`:12-16`); Esc closes + restores focus (`:20-34`); `select(id)` closes, emits `select`, refocuses trigger after tick (`:35-39`). Template Teleport with `<Transition name="menu-pop">`, `Menu` + `MenuItem`s with an icon space placeholder when any item has an icon (`:42-54`). Styles `position:fixed; z-index:var(--z-dropdown); max-height calc(100vh - --space-4); overflow-y:auto` (`:61-67`).
`lib/panelTabContextMenu.ts`: `panelTabContextItems` = Close tab (`panel.closeTab`), Close others (`panel.closeOthers`, disabled when count≤1), Close to right (`panel.closeToRight`, disabled at last), Close all (`panel.closeAll`), plus a Move item when `options.move` (`terminal.moveToRightPanel`/`moveToBottomPanel`) (`:17-30`); `panelTabCloseAction` maps ids to `PanelCloseAction` (`:32-41`); `usePanelTabContextMenu` registers a browser-overlay menu (native) with `placement:'bottom-start'` and falls back to the in-app `PanelContextMenu` (`:43-82`). Used in `PanelTabBar.vue:209,454`.

### 9.3 `lib/browserTabMenu.ts`
`browserTabMenuItems(t, options)` returns a `NativeMenuItem[]` for the browser tab context menu (`:9-26`): New tab to the right (`browser.tabMenu.newToRight`), separator, Reload (`browser.reload`), Duplicate (`tabMenu.duplicate`), Rename (`tabMenu.rename`), Copy URL (`tabMenu.copyUrl`), Open in browser (`tabMenu.openExternal`), Mute/Unmute (`tabMenu.mute`/`unmute`), separator, Fork to panel (`tabMenu.fork`, git-fork), separator, Close (`tabMenu.close`), Close others (`tabMenu.closeOthers`), Close to right (`tabMenu.closeToRight`). Actions list + type guard (`:3-7`). Registered as a browser-overlay menu in `PanelTabBar.vue:268-273`.

### 9.4 `lib/browserDeviceMenu.ts`
`profileLabelKeys` maps every device-profile id to `browser.device.*` i18n (`:4-24`); `groups` = phones / foldables / tablets / desktops (`:26-31`); `browserDeviceMenuItems(selected, t)` emits Responsive toggle then a section per group with per-device items carrying size + DPR metrics and `selected` marks (`:33-47`). Used by `BrowserDeviceToolbar.vue:158-169` (`id browser.device.profile.<browserId>`, width 460, placement bottom-start). Other device menus: background (`:31-35`, width 180), scale (`:172+`, width 200, includes fit-to-window + reversed scale options).

### 9.5 `FileTreePositionMenu.vue`, selection menus, native menu
`FileTreePositionMenu.vue`: settings IconButton (`fileTree.settings`) toggling an anchored menu with header `fileTree.positionTitle` and Left/Right radio items (`fileTree.positionLeft`/`positionRight`), persisted via `useFileTreePosition` (`kimi-web.file-tree-position` key) (`:1-87`). Uses `toggleAnchored($event,'right')` + `Transition name="menu-pop"` (defined locally `:71-86`).
`SelectionContextMenuKey` (`packages/app-client/src/contracts.ts:101`) is an injection key `(selectionText) => void`; provided in `App.vue:1446` → `selectionContextMenuBridge.showSelectionContextMenu`, consumed in `ChatPane.vue:504`, and used to keep the selection bubble alive on right-click (`keepOnContextClick`).
`Menu` navigation is shared via `menuNavigationIndex` (§1.4); selection bubble keyboard uses the same helper (`SelectionActionBubble.vue:246,255`).
Desktop native context menus live in `apps/desktop/src/main/shell/context-menu.ts`: selection menu (`selectionPreview` + Look Up on mac) via `showSelectionContextMenu` (`:205-228`); editable menu (`undo/redo/cut/copy/paste/pasteAndMatchStyle/selectAll` + Inspect) via `installEditableContextMenu` (`:230-246`); browser menu (Inspect, Annotate element, Open link in new tab/window, Copy Link, Copy Link to Highlight) via `installBrowserContextMenu` (`:248-263`). Locale strings for each (`:26-61`). NativeMenuItem shape: `packages/app-core/src/nativeMenu.ts:1-35`.
`selectMenu.ts` (`packages/app-ui/src/lib/`): `computeSelectMenuLayout({anchor, menuHeight, viewportWidth, viewportHeight, gap, margin, minWidth})` returns `{style, flipUp}` with width clamp + maxHeight when space is short (`:14-46`); `shouldBlockBehindScroll` (`:48-54`).

### 9.6 `FileContextMenuHost.vue` + `lib/fileContextMenu.ts`
`chat/fileContextMenu.ts`: reactive single-slot `state {open,x,y,path,kind,cwd,deleted,symlink}` (`:15`); `openFileContextMenu(event, cwd)` resolves a target from `[data-file-path]` or a `.mention-pill` outside ProseMirror, `preventDefault`+`stopPropagation`, and records position/flags (`:33-67`); `isAbsoluteFilePath`/`resolveFileMenuPath` (`:25-31`).
`chat/FileContextMenuHost.vue`: computes `canReveal`/`canOpenWith` (markdown-only, non-deleted, non-symlink, absolute, local workspace) / `canAddToChat` (`:32-46`); lazily loads the Open-With catalog from `openInService.catalog('file', path)` (`:48-68`). Menu items: Open with… (`conversation.openWith`, submenu), Add to chat (`selection.addToChat`, at icon), Reveal in folder (`conversation.revealInFolder`), Copy path (`conversation.copyPath`); submenu = Open in default app (`conversation.openInDefaultApp`) + catalog apps (`:239-299`). Outside pointerdown / Esc (closes submenu first) / resize / blur close (`:106-197`); positions against viewport with flip (`:169-194`); failures surface as `warningsStore.pushWarning({severity:'error', title: ...})` (`:198-236`). Styles fixed `z-index:var(--z-dropdown)`, submenu `--z-dropdown + 1` (`:303-319`). Mounted `App.vue:2832`.

### 9.7 `TableSelectionContextMenu.vue` (selection context menu)
`packages/app-components/src/chat/TableSelectionContextMenu.vue`: props `allowQuote?` (`:10`); emits `quote(markdown)`. Uses `useAnchoredMenu` for the parent and a manually-positioned submenu (`openFormats`) with right/left flip and clamping (`:38-57`). Items: Copy table selection (`conversation.copyTableSelection`), Copy as… (submenu: TSV/Markdown/CSV/JSON, `conversation.copyTableSelectionAs`) opened on hover/ArrowRight, Select whole table (`conversation.selectWholeTable`), Add to chat (`selection.addToChat`, when allowed) (`:151-188`). Keyboard: ArrowRight opens submenu, ArrowLeft/Esc closes it, `moveFocus` shared (`:63-98`). Copy formats call `tableSelectionText`; failures warn (`mediaPreview.copyFailed`) (`:109-118`). Teleport Menus, fixed `z-index:var(--z-dropdown)` / `+1` (`:192-205`). Hosted `ChatPane.vue:1796`.

### 9.8 `SelectionActionBubble.vue` (selection popover)
`packages/app-components/src/chat/SelectionActionBubble.vue`: props `visible`, `x`, `y`, `bottom`, `px?`, `py?`, `quote`, `focusOnOpen?`, `focusReturnEl?`, `boundaryEl?`, `keepOnContextClick?` (`:10-22`); emits `action`, `close`. Two modes: menu → Comment (`selection.comment`, message icon) / Add to chat (`selection.addToChat`, plus); comment mode → textarea (`selection.commentPlaceholder`) + Cancel (`common.cancel`) + Add (`selection.addToChat` with Kbd). Position clamps against `visualViewport` with above/below flip (`updatePosition :137-203`), using constants from tokens (`--p-selection-comment-max-h`, `--p-mention-tip-vmargin`, `--p-selection-bubble-w`). Keeps selection highlight via the CSS Custom Highlight API (`keepSelectionHighlight`/`clearSelectionHighlight`, `:65-85`). Dismiss on outside mousedown, Esc (capture), viewport resize (`:93-129`). Keyboard moves focus among menu items / comment focusables (`:237-257`). Styles: fixed `z-index:var(--z-dropdown)`, comment input transitions `--duration-base` (`:378-437`). Hosted `ChatPane.vue:1780-1795`.

---

## 10. Animation / keyframe index (dialogs & overlays)

- `kimi-dialog-overlay-in` — `Dialog.vue:188-191` — overlay fade-in `--duration-base --ease-out`.
- `kimi-card-in` — `apps/desktop/src/renderer/style.css:341-344` — dialog panel rise+fade `--duration-slow --ease-out`.
- `ui-dialog-sheet-up` — `Dialog.vue:261-264` — mobile dialog sheet `translateY(101%→0)` `--duration-slow --ease-out`.
- `sheet` transition — `BottomSheet.vue:147-162` — opacity + `translateY(102%)` `--duration-slow --ease-out`.
- `menu-pop` — `packages/app-components/src/lib/anchored-menu.css:20-37` (and mirrored in `FileTreePositionMenu.vue:71-86`) — enter `--duration-base`, leave `--duration-fast`, `scale(0.97) translateY(var(--menu-pop-shift,-2px))`.
- browser overlay menu/dialog — `BrowserOverlayMenu.vue:480-587, 702-708` — `--duration-base`/`--duration-slow`, agent halo `browser-agent-dialog-breathe` infinite alternate.
- toasts — `AppToasts.vue:206-248` — `app-toast-top/bottom/right` enter/leave/move.
- `gload-pop` — `GlobalLoading.vue:151-154` — `0.55s cubic-bezier(0.22,1,0.36,1)`.
- `kimi-eye-look` / `kimi-eye-blink` / `kimi-eye-blink-once` — `apps/desktop/src/renderer/style.css:379-406` — brand-logo eyes.
- `peek-enter-blink` — `KimiMascotPeek.vue:75-78` — `0.24s var(--ease-in-out) 0.45s backwards`.
- `dbg-in` / `upd-in` — `DebugMenu.vue:179-184`, `UpdateIndicator.vue:202-207` — pill scale-in `--duration-base`.
- browser control — `BrowserControlSurface.vue:309-323` — `control-blocked/hold/appear/spectrum/click/target/scan` + reduced variants.
- settings dialog height — `SettingsDialog.vue:1837-1841` — `transition: height var(--duration-slow) var(--ease-in-out)` (off under reduced-motion).

Global reduced-motion kill-switch: `apps/desktop/src/renderer/style.css:356-365` forces `animation-duration:0.001ms`, `transition-duration:0.001ms`, iteration-count 1 on `*`/`*::before`/`*::after`; component-level reduced-motion rules additionally disable specific animations.
