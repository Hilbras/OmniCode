# 03 — Message Composer (source-level study)

Source root: `/mnt/sda3/work/projects.old/cli/kimi-code/`

Scope: the entire composer stack — product composer component, ProseMirror editor
chrome, node-view pills, slash/mention menus, attachment rail/upload, input
history, context composition, pasted-text dialog, keymap. Everything below is
from `.vue`/`.ts`/`.css` source only.

Package map (all under the source root):

- `packages/app-components/src/composer/Composer.vue` (5203 lines) — the product composer.
- `packages/app-components/src/composer/{SlashMenu,MentionMenu,ComposerMediaRail,ComposerScreenshotShortcut,ContextComposition,ContextSummaryBody,BrowserReferenceDetails}.vue`
- `packages/app-components/src/composer/{nativeMenus,browserReferences,browserReferenceDetails,mediaRailDrag}.ts`
- `packages/app-composer/src/runtime/*` — editor creation + chrome overlay + plugins.
- `packages/app-composer/src/features/{mention,attachment,quote,pasted-text,browser-reference}/*` — node views/pills/inventory.
- `packages/app-composer/src/model/*` — schema, wire codec, snapshot.
- `packages/app-client/src/composables/{useSlashMenu,useMentionMenu,useAttachmentUpload,useInputHistory,useEscInterrupt,useRunningSendMode,useComposerDraft,usePasteImageAutoMention}.ts`
- `packages/app-client/src/lib/{composerSubmit,composerAttachments,composerDraftLifecycle}.ts`
- `packages/app-client/src/contracts.ts` — composer keymap resolver seam.
- `packages/app-ui/src/style.css` — shared pill/tooltip CSS (lines ~1068–1300, 1758–1791).
- `packages/app-i18n/src/locales/en/*.ts` — every `t()` key the composer renders.

There is **no voice / microphone control** anywhere in the composer. (Searched
`Composer.vue` and all composer `*.vue` for `voice|mic|microphone|speech`: no hits.)

---

## 1. `app-components/src/composer/Composer.vue` (5203 lines)

SFC block boundaries: `<script lang="ts">` 1–53 (types/emits), `<script setup>`
55–3211, `<template>` 3213–3852, `<style scoped>` 3854–5203.

### 1.1 Public contract — props, emits, exposed API

**Props** (154–170): `variant?: 'full' | 'side-chat'`, `workingOverride?: boolean`,
`interruptArmed?: boolean`, `hideContext?: boolean`, `submitDisabled?: boolean`,
`statusNote?: string`, `beforeSubmit?: () => boolean`, `deferSubmitReset?: boolean`,
`draftScopeKey?: string`, `placeholderText?: string`,
`onCaptureScreenshot?: () => void`, `screenshotShortcutKeys?: string[]`,
`screenshotShortcutUnavailable?: boolean`,
`screenshotShortcutFailureReason?: 'channel-disabled' | 'conflicted' | 'invalid'`,
`onConfigureScreenshotShortcut?: () => void`.

**Emits** (`ComposerEmits`, 39–50): `submit: [ComposerSubmitPayload]`,
`steer: [ComposerSteerPayload]`, `steerQueued: [index: number]`,
`command: [ComposerCommandPayload]`, `interrupt: []`, `continue: []`,
`focusGoal: []`, `pickModel: []`, `login: []`, `configureModel: []`.

Payload shapes: `ComposerSubmitPayload` (6–15): `{ text, restoreText, editText,
attachments: PromptAttachment[], restoreEntries: AttachmentEntry[], snapshot?,
skills?, forceQueue? }`. `ComposerSteerPayload` (17–25) same minus `forceQueue`.
`ComposerCommandPayload` (27–37): `{ cmd, attachments, restoreText?, skillName?,
skillPath?, restoreEntries?, snapshot?, editText?, delivery?: 'steer'|'queue' }`.

**Which emit each control fires:**

| Emit | Trigger |
|---|---|
| `submit` | Send button (3576–3590 → `handleSendOrContinue` 1759); Enter send-binding (2158–2163); running-queue path emits `{...payload, forceQueue:true}` (1960/1842). |
| `steer` | Ctrl/Cmd+S while running (2102–2109 `handleSteer`), Ctrl/Cmd+Enter in queue mode (2114), submit-while-running with `runningSendMode==='steer'` (1957), `handleRunningSend('steer')` (1839). |
| `steerQueued` | Ctrl/Cmd+S when `queued.length>0` → `emit('steerQueued', 0)` (2105). |
| `command` | SlashMenu `emitCommand` for non-mode commands (901); `handleSubmit` for skill/prompt/builtin commands (1896, 1914, 1933, 1938); `handleRunningSend` prompt-command (1835). |
| `interrupt` | Stop button click (3570). |
| `continue` | `handleSendOrContinue` when `showContinueButton` (1762). |
| `focusGoal` | `armGoalMode` when goal already active (839). |
| `pickModel` | model dropdown "More models…" row (3686) and native menu 'more-models' (3196). |
| `login` | signed-out model pill (3555). |
| `configureModel` | configure-model pill (3536). |

**Exposed API** (`defineExpose`, 2302): `loadForEdit`, `insertQuote`,
`insertScreenshotAnnotation`, `insertPathMention`, `addFiles`,
`loadAttachmentsForEdit`, `restoreDraftEntries`, `focus`, `closeOverlays`,
`anyPopupOpen`, `isEmpty`, `clearAfterDispatch`.

### 1.2 Template regions, in document order

Root `<div class="composer">` (3214–3220) carries `:class="{ 'drag-over': isDragOver, expanded }"`
and drag handlers `@dragover/@dragleave/@drop` → `handleDragOver/handleDragLeave/handleDrop`.

1. **`BrowserReferenceDetails`** (3221) — `:state="browserDetails.state.value"`, `@resolve`.
2. **`MediaLightbox`** (3222–3229) — `v-if="previewMedia"`, props `media/origin-img/images/index`, `@close="closeMediaAttachment"`.
3. **Running-steer tip** (3230–3242) — `v-if="runningSendTipVisible && !isSideChat"`, `class="composer-tip" role="status"`. Icon `info`; text `composer.runningSteerTipLead` + inline `<button class="composer-tip-link">` (`composer.runningSteerTipSettings` → `openRunningSendSettings` 210) + `runningSteerTipTail`; close `IconButton` (`composer.runningSteerTipDismiss`, icon `close`) → `dismissRunningSendTip`. Animation `composer-tip-in` (see §1.7).
4. **`.composer-card`** (3243) — `:class="{ 'labels-collapsed': toolbarLabelsCollapsed, 'has-media': activeMediaEntries.length>0 }"`.
   - **Media rail** `ComposerMediaRail` (3244–3251) `v-if="activeMediaEntries.length>0"`; events `@activate/@mention/@remove/@reorder`.
   - **`.cin-wrap`** (3252–3328):
     - **`SlashMenu`** (3253–3262) `v-if="slashOpen && !isMobile"`; ref `slashMenuRef`; props items/ranges/active-index/query; `@select="selectSlashCommand"`, `@hover="slashActive=$event"`.
     - **`MentionMenu`** (3264–3275) `v-if="mentionOpen && !isMobile"`; ref `mentionMenuRef`; props items/active-index/loading/stale/submenu-title; `@select`, `@hover="mentionNavigate"`, `@back="leaveMentionSessionMenu"`.
     - **Add menu (desktop)** wrapped in `<Transition name="composer-menu-pop">` (3277–3305): `v-if="addMenuOpen && !isMobile"`, `ref="addMenuRef" class="add-menu"`, `@click.stop @keydown="onAddMenuKeydown"`. `.am-scroll` (`role="menu"`, `@scroll="onAddMenuScroll"`) with `v-for="item in addItems"` rows `.am-row` (`role="menuitem"`, `@mousedown.prevent`, `@click="selectAddItem(item)"`): `.am-icon` `<Icon :name="item.icon" size="sm">`, `.am-name`, `.am-desc`; trailing `ComposerScreenshotShortcut` for the screenshot row or `<Kbd :keys>` for rows with shortcut keys. Overlay `scroll-thumb` (3303).
     - **`.input-row`** (3307–3327): the ProseMirror host `<div ref="editorHostRef" class="ph" :data-empty="text.length===0" :data-wm="workMode?'true':'false'">` (3308–3313); a screen-reader `<span class="composer-sr-only" role="status">` with `commandArgumentDescription` (3314); the **expand button** `.expand-btn` (3315–3326) wrapped in `Tooltip`, `v-if="expanded || isGrown"`, `:aria-label` = `composer.collapseTitle`/`composer.expandTitle`, icon `collapse`/`expand`, `@click="toggleExpand"`.
   - **Hidden file input** (3330–3337): `<input v-if="hasUpload" ref="fileInputRef" type="file" multiple class="file-input-hidden" @change="handleFileInputChange">`.
   - **`.toolbar`** (3339–3446): `.menu-measure` (measurement probe, 3340–3342). `.toolbar-left` (3344–3446): attach button, perm pill, perm dropdown, swarm chip, tower chip. `.toolbar-right` (3448–3591): ctx ring, model pills, status note, stop, send.
   - **Model dropdown** (3594–3692) inside `<Transition name="composer-menu-pop">`.
   - **Context card** (3694–3723) inside `<Transition name="composer-menu-pop">`.
5. **Footer slot** (3729–3731) `v-if="$slots.footer"`.
6. **Drop overlay** (3736–3741) `.drop-overlay` `:class="{ show: isDragOver }"` with `.drop-card` (icon `file-plus`, `composer.dropToAttach`). CSS-only show/hide (no `<Transition>`, deliberate — comment 3732–3735).
7. **Mobile sheets** (3749–3850): slash sheet (3749–3783), mention sheet (3784–3820), add sheet (3821–3850). Each is `<Teleport to="body">` wrapping `BottomSheet`. The slash/mention sheet search `<Input v-model="slashSheetQuery/mentionSheetQuery" role="combobox" @keydown="handleKeydown" ...>` shares the composer token semantics.

### 1.3 Top bar / placeholder & work-mode pill (editor chrome)

- `placeholder` computed (217–233): priority `props.placeholderText` → `composer.starting` → (running & !side-chat) `composer.placeholderRunningSteer[SteerMobile]` (interpolating `{mod}` for non-mobile) or `composer.placeholderRunning[Mobile]` → goal mode `status.goalPlaceholder` → plan armed/mode `status.planPlaceholder` → `composer.placeholder`.
- `modKeyLabel` (215) = first of `formatShortcutText(['mod'])`, default `'Ctrl'`.
- Work-mode pill is rendered inside the ProseMirror chrome (not a Vue element), see §2.2. `workMode` computed (2647–2649): side-chat → null; goal → `'goal'`; `planArmed` → `'plan'`. `clearWorkMode` (2650–2653) toggles the corresponding mode off.
- The pill is driven by `watchEffect` (643–653) calling `editor.setWorkMode({ mode, label, dismissLabel })` with labels `status.goalLabel`/`status.planLabel` and dismiss `status.workModeDismiss`.

### 1.4 Bottom bar controls — exact specs

**Attach / add button** (3345–3368):
- Side-chat variant (3345–3355): `IconButton class="composer-attach" size="md"`, `:label`/`:tooltip` = `composer.addFilesDesc`, `@mousedown.prevent @click.stop="onAddFiles"`, `<Icon name="attachment">`. Visible `v-if="isSideChat && hasUpload"`.
- Full variant (3356–3368): `v-else-if="!isSideChat"`, `IconButton class="composer-attach" size="md"`, label/tooltip `composer.addMenu`, `aria-haspopup="menu"`, `:aria-expanded="addMenuOpen"`, `@mousedown.prevent @click.stop="toggleAddMenu"`, `<Icon name="plus">`.

**Add-menu items** (`addItems`, 2410–2432) — each `{id, icon, nameKey, descKey?, shortcutKeys?, action}`:
| id | icon | nameKey | descKey | action | shown |
|---|---|---|---|---|---|
| `files` | `attachment` | `composer.addFiles` | `composer.addFilesDesc` | `onAddFiles`→`openFilePicker` | `hasUpload` |
| `screenshot` | `screenshot` | `composer.addScreenshot` | `composer.addScreenshotDesc` | `onAddScreenshot`→`props.onCaptureScreenshot` | `props.onCaptureScreenshot!==undefined`; carries `shortcutKeys` |
| `slash` | `terminal` | `composer.addSlash` | `composer.addSlashDesc` | `onAddSlashMenu`→`primeComposerToken('/')` | mobile only |
| `mention` | `at` | `composer.addMention` | `composer.addMentionDesc` | `onAddMentionMenu`→`primeComposerToken('@')` | mobile only |
| `goal` | `target` | `status.goalLabel` | `composer.addGoalDesc` | `onAddGoalMode`→`armGoalMode` | always |
| `plan` | `file-edit` | `status.planLabel` | `composer.addPlanDesc` | `onAddPlanMode`→`armPlanMode` | always |
| `swarm` | `sparkles` | `status.swarmLabel` | `composer.addSwarmDesc` | `onAddSwarmMode`→`client.toggleSwarmMode()` | always |
| `tower` | `tower` | `status.towerLabel` | `composer.addTowerDesc` | `onAddTowerMode`→`client.toggleTowerMode()` | `towerEnabled` |

Side-chat filters to `files` only (2428–2430). `selectAddItem` (2434–2438) runs the action then `focus()` unless mobile+files. Keyboard nav `onAddMenuKeydown` (2440–2459): Escape closes+focus, Tab closes, ArrowUp/Down cycle `[role=menuitem]`.

**Permission pill** (3370–3385): `<Tooltip :text="toolbarLabelsCollapsed ? permLabel : null">` wrapping `<span ref="permPillRef" class="perm-pill" :class="['perm-'+status.permission,{open:permDropdownOpen}]" role="button" tabindex="0" :aria-label="permLabel" @click.stop="togglePermDropdown" @keydown.enter="togglePermDropdown" @keydown.space.prevent="togglePermDropdown">`. Shows `<Icon class="perm-pill-icon" :name="permIcon" size="md">` + `.perm-pill-label`. `v-if="status && !isSideChat"`.

`PERM_MODES` (2655–2659): `manual` (icon `hand`, `var(--color-text)`, `status.permissionManual[Desc]`), `yolo` (icon `shield-question`, `var(--color-warning)`, `status.permissionYolo[Desc]`), `auto` (icon `full-access`, `var(--color-danger)`, `status.permissionAuto[Desc]`). CSS classes `.perm-manual`/`.perm-yolo`/`.perm-auto` colorize the pill (4583–4591).

**Permission dropdown** (3387–3414): `<Transition name="composer-menu-pop">` + `Menu v-if="permDropdownOpen && status && (!nativePermissionMenu?.available || isMobile)" ref="permDropdownRef" class="perm-dropdown" :class="{'flip-down': permMenuDropDown}" :style="permissionMenuStyle"`. Rows `MenuItem.pd-row` `role="menuitemradio"` `:aria-checked`, `@click="choosePermission(opt.mode)"`; content `.pd-icon` (icon colored by `opt.color`), `.pd-info` (`.pd-name` colored, `.pd-desc`), `.pd-check` (icon `check` when current, `var(--color-accent)`).

**Swarm chip** (3416–3429): `v-if="swarmOn && !isSideChat"`, `.swarm-chip`: `<Icon class="swarm-ic" name="sparkles" size="md">`, `.swarm-label` = `status.swarmLabel`, close `IconButton.swarm-x` (`status.swarmDismiss`, icon `close`, `@mousedown.prevent @click.stop="void client.toggleSwarmMode()"`). `.swarm-x` opacity 0→1 on hover/focus-visible (4556–4561).

**Tower chip** (3431–3444): `v-if="towerOn && towerEnabled && !isSideChat"`, same shape with `tower` icon and `status.towerLabel`/`status.towerDismiss`, `client.toggleTowerMode()`.

**Status note** (3564): `<span v-if="statusNote" class="status-note">{{ statusNote }}</span>`.

**Context ring** (3450–3475): wrapped in `<Tooltip :text="ctxCardOpen ? null : ctxTooltip">`, `v-if="status && !hideContext && !isSideChat"`. `contextInspectorEnabled` → `<button ref="ctxBtnRef" class="ctx-group ctx-trigger" :class="{open:ctxCardOpen}" aria-haspopup="dialog" :aria-expanded :aria-label="ctxTooltip" @click.stop="toggleCtxCard" @keydown="onCtxCardKeydown"><ContextRing :pct="pct"/></button>`; otherwise a static `<span class="ctx-group" role="img" tabindex="0">`. `pct` (2530–2534) = ceil(used/max*100) clamped. `ctxTooltip` (2536–2546) = `inspector.ringTooltipWithMax` (inspector on) else `status.ctxTooltip`.

**Model pill — 5 mutually-exclusive variants** (`.toolbar-right`, 3477–3563), each wrapped in a `Tooltip` and with `'icon-only'`/`'model-gone'` collapse classes:
1. Host setup needed (`hostSetupId`, 3477–3491): `.model-pill.login-pill`, icon `bolt`, label `login.configureHostModelsAction`, `@click.stop="openHostSetup"`.
2. OK / upgrade+model (3492–3510): `.model-pill` `aria-haspopup="menu"`, icon `model` when collapsed else `.mp-name`=`status.model`, optional `.think-suffix`=`thinkingSuffix`, `chevron-down` `.cv`, `@click.stop="toggleDropdown"`.
3. Pick model (3511–3529): `.model-pill`, icon `model`+`login.pickModelAction`, `chevron-down`, `toggleDropdown`.
4. Configure model (3530–3544): `.model-pill.login-pill`, icon `bolt`+`login.configureModelsAction`, `@click.stop="emit('configureModel')"`.
5. Sign in (3549–3563): `.model-pill.login-pill`, icon `log-in`+`login.action`, `@click.stop="emit('login')"`.

Gates: `showSignIn/showPickModel/showConfigureModel` (2923–2925) from `gateVerdict`; `showAllModels` (2938).

**Stop button** (3565–3575): `v-if="stopButtonVisible"` (`isSideChat ? workingOverride : working`, see 182). `<Tooltip :text="t(interruptArmed ? 'composer.interruptConfirm' : 'composer.interruptTitle')">` → `<button class="stop" :class="{'is-armed':interruptArmed}" :aria-label="t(interruptArmed?'composer.interruptConfirm':'composer.interrupt')" @click="emit('interrupt')">`. Armed → `.stop-esc` text `ESC`; else `<Icon name="stop" size="sm">`. `.stop.is-armed` uses `--color-danger-soft`/`--color-danger` (4435–4438); hover flips to danger fill (4439–4442); `:active` `scale(.92)` (4443–4445); transition 4433 `background 0.16s ease, color 0.16s ease, transform 0.12s ease`.

**Send button** (3576–3590): `<Tooltip :text="sendLabel">` → `<button class="send" :class="{'is-starting':starting}" :aria-label="sendLabel" :disabled="starting || (!canSend && !showContinueButton)" @click="handleSendOrContinue()">`. Content: `Spinner` when `starting`; else `<svg class="send-continue" viewBox="0 0 24 24">` (play glyph path, 3585–3587) when `showContinueButton`; else `<Icon name="send" size="sm">`. `sendLabel` (2181) = `composer.continue` when `showContinueButton` else `composer.send` (`'Send ↵'`). Transition 4377; `:active` `scale(.92)` (4386–4388); disabled styles 4390–4395.

### 1.5 Slash-menu / mention-menu / add-menu wiring in Composer

- `useSlashMenu` (872–907). `emitCommand` (884–902) intercepts `/plan`→`armPlanMode`, `/goal`→`armGoalMode`, `/swarm`→`toggleSwarmMode`, `/tower`→`toggleTowerMode`; anything else → `emit('command', {cmd, attachments: []})`.
- `highlightCommands` (252) = `buildSlashItems([], {towerEnabled})` — the command-token decoration set for the editor.
- `slashQuery` (909–911): text matching `/^\/\S*$/` → query without the leading slash.
- Menu ARIA (913–922): `menuAriaControls` → `composer-slash-menu`/`composer-mention-menu`; `menuAriaActiveDescendant` → `composer-slash-option-<i>`/`composer-mention-option-<i>`. Applied to the editor DOM via `watchEffect` (735–749).
- `useMentionMenu` (924–959). `mentionSubmenuTitle` (961) = `mention.sessions` when session submenu open.
- Mobile sheet bridges: `slashSheetQuery` (963–969); mention `mentionSheetStart`/`mentionSheetQuery` (970–994) rewrite the `@token` in `text`; `onSlashSheetClose`/`onMentionSheetClose`/`onAddSheetClose` (1010–1018).
- `trackMenuSurface(slashOpen, slashMenuEl)` / `(mentionOpen, mentionMenuEl)` (1024–1025) and `trackMenuSurface(addMenuOpen, addMenuRef)` (2217) for outside-click/escape dismissal.
- `handleInput` (1039–1046): `resetHistoryBrowse()`; if not side-chat, `updateSlashMenu()`+`updateMentionMenu()`; closes add menu when any menu open.
- `handleEditorBlur` (1033–1037): on non-mobile, closes slash+mention.

### 1.6 Editor mount + state wiring (`onMounted` 597–750)

- `createComposerEditor(host, {...})` (603–633) with `initialText/initialSnapshot`, `onChange` (updates `text`, calls `handleInput` unless restoring history), `onSnapshotChange` (persists draft snapshot), `onBrowserReferenceOpen/onBrowserReferencesChange`, `handleKeyDown`, `onBlur`, `onWorkModeDismiss`, composition hooks, `pastedTextMeta` (`composer.pastedTextLines`), `recognizeSlashCommands: !isSideChat`, `slashCommands: highlightCommands`, and the `attachments` adapter (initial entries, inventory change, get/upsert/patch, referenceName).
- Session scoping: `restoreSessionState` (658–685) — stashes/restores editor state per `composerSessionScope(sid)`, falls back to saved snapshot or `text`; registers live editor (`registerLiveComposerEditor`). Watcher on `scopeId` (691–700) stashes old scope and restores new.
- `watch(text, ...)` (702–713) re-sets editor text when external text changes (using staged seed entries or active entries).
- Attachment adoption tracking watcher (715–726) marks cross-session entries `upload-ininterrupted`.
- `watch(starting)` → `editor.setEditable(!starting)` (728–731). `watch(highlightCommands)` → `editor.setSlashCommands` (733).
- `onUnmounted` (752–775): releases browser target, online listener, remint timers, restores browsing draft, stashes state, saves snapshot, destroys editor.

### 1.7 CSS — every animation / transition in Composer.vue

Tokens used: `--duration-fast|base|slow`, `--ease-out|in-out`, `--radius-*`, `--space-*`, `--color-*`, `--p-*` pragma tokens, `--z-*`. Sizes: `.composer-card` sets `--composer-control-size: var(--space-8)`, `--composer-send-size`, `--composer-control-inset: var(--space-2)`, `--composer-valve-floor: 4em`, `--composer-valve-expand-margin: 3.4em` (3960–3964).

| Selector / block | lines | animation / transition |
|---|---|---|
| `.composer` | 3855–3858 | `transition: background 0.12s` |
| `.composer.drag-over` | 3861–3863 | `background: var(--color-accent-soft)` |
| `.drop-overlay` | 3865–3883 | `opacity/visibility var(--duration-base) ease`; `.show` → opacity 1 + visible |
| `.composer-tip` | 3898–3912 | `animation: composer-tip-in var(--duration-base) var(--ease-out)` |
| `@keyframes composer-tip-in` | 3943–3952 | `from{opacity:0;translateY(4px)} to{opacity:1;translateY(0)}`; `@media (prefers-reduced-motion)` disables (3953–3957) |
| `.composer-card::after` | 3974–3988 | focus ring border, `opacity 0→1` on `:focus-within`, `transition: opacity var(--duration-slow) var(--ease-in-out)` |
| `.expand-btn` | 4009–4032 | `transition: background 0.12s, color 0.12s`; hover bg `--panel2`; focus-visible 2px outline |
| `.ph` | 4034–4051 | min-height 36px, max-height `app-height/4`, scrollbar hidden |
| `.ph :deep(.ProseMirror p:first-child)` | 4073–4076 | `text-indent: var(--wm-pill-inline-reserve,0); padding-top: var(--wm-pill-block-reserve,0)` |
| `.ph :deep(.wm-pill)` | 4123–4147 | pill layout (see §2.2) |
| `.ph :deep(.wm-x)` | 4153–4185 | `transition: background var(--duration-base) var(--ease-out), color var(--duration-base) var(--ease-out)`; hover/focus bg `--color-hover` |
| `.ph[data-wm='true'] :deep(.ProseMirror)` | 4187–4189 | extra left padding |
| `.ph :deep(.composer-placeholder-overlay)` | 4191–4223 | absolutely-positioned overlay; `<kbd>` styling 4209–4223 |
| `.composer.expanded .ph` | 4225–4228 | min/max-height `app-height * 0.7` |
| `.model-pill.model-gone` | 4230 | `display:none` |
| `.composer-attach` | 4232–4237 | circular control size |
| `.add-menu` | 4239–4257 | `transform-origin: bottom left` |
| `.scroll-thumb` | 4269–4281 | `transition: background var(--duration-base) var(--ease-out)` |
| `.am-entry` | 4293–4300 | `transition: background var(--duration-base) var(--ease-out)`; hover bg `--color-hover` (excludes shortcut-button hover) |
| `.am-row` | 4301–4323 | focus-visible `--color-selected` |
| `.am-icon` | 4326–4333 | `transition: color var(--duration-base) var(--ease-out)` |
| `.status-note` | 4353–4361 | ellipsis, max-width 40% |
| `.send` | 4363–4388 | `transition: background var(--duration-slow) var(--ease-out), transform var(--duration-fast) var(--ease-out), box-shadow var(--duration-slow) var(--ease-out)`; `:active scale(.92)`; hover `--color-send-bg-hover`+`--shadow-send-hover` |
| `.send:disabled` | 4390–4395 | disabled colors + `--opacity-send-disabled` |
| `.send.is-starting` | 4401–4411 | spinner colored to send ink |
| `.stop` | 4419–4445 | see §1.4 |
| `.stop-esc` | 4451–4458 | `transform: scale(0.72)` |
| `.toolbar` | 4460–4467 | layout |
| `.perm-pill,.swarm-chip,.tower-chip,.model-pill` | 4491–4514 | `transition: background var(--duration-base) var(--ease-out), color var(--duration-base) var(--ease-out)` |
| `::after` hover veil on pills | 4518–4536 | `opacity 0→1`, `transition: opacity var(--duration-base) var(--ease-out)` |
| `.perm-pill.open,.model-pill.open` | 4537–4540 | `background: var(--color-accent-soft)` |
| `.swarm-x,.tower-x` | 4545–4561 | `opacity:0`, `transition: opacity var(--duration-base) var(--ease-out)`; hover/focus → 1 |
| `.labels-collapsed` pill variants | 4609–4674 | collapse to icon-only squares; hover reveals dismiss; mobile target-sizing |
| `.ctx-group`/`.ctx-trigger` | 4676–4708 | `transition: background var(--duration-base) var(--ease-out)`; `.open` accent-soft |
| `.ctx-card` | 4710–4729 | positioned, `transform-origin: bottom center`; `.flip-down` top origin |
| `.model-pill` | 4743–4789 | `transition: background/color var(--duration-base), transform var(--duration-fast)`; `:active scale(.97)`; `.cv` rotate(180deg) when open (4787–4789) |
| `.model-pill.icon-only` | 4791–4797 | square |
| `.model-dropdown` | 4806–4826 | positioned; `.flip-down` |
| `.composer-menu-pop-*` | 4828–4851 | enter `opacity+transform var(--duration-base) var(--ease-out)`; leave `var(--duration-fast)`; from `scale(0.97) translateY(2px)`; flip-down uses `translateY(-2px)` |
| `.md-list` | 4853–4860 | `max-height: min(320px,40vh)` |
| `.md-row:hover .md-name` | 4877 | color |
| `.md-row.is-current` | 4882 | `--color-selected` |
| `.md-row-more .md-more-arrow` | 4891–4896 | `transition: color var(--duration-base) var(--ease-out)` |
| `.md-name` | 4912–4919 | `transition: color var(--duration-base) var(--ease-out)` |
| `.perm-dropdown` | 4970–4991 | `transform-origin: bottom left`; `.flip-down` top-left |
| `.pd-row` | 4993–5002 | grid `var(--p-ic-md) minmax(0,var(--composer-menu-desc-width,max-content)) var(--p-ic-sm)` |
| `@media (max-width:640px)` | 5065–5152 | composer padding, control size 36px, mobile input 16px, pill/name clamps, wm-pill mobile sizing |
| `@media (hover:none)` | 5154–5172 | wm-pill block lane, taller rows |
| `@media (max-width:640px) and (hover:none)` | 5174–5201 | touch target `::before` insets (-6px, expand-btn -11px) |

Note: `.attach-btn` appears in media queries (5120, 5177, 5184) but is **never used in the template** (template uses `composer-attach`); dead selector.

### 1.8 Submit decision flow (`decideComposerSubmit` / `decideSubmitKind`)

`packages/app-client/src/lib/composerSubmit.ts`.
- `decideSubmitKind` (58–130) yields, in order: `noop` (empty); mode command (`/plan|/goal|/swarm` via `modeCommandFor`, 66–67); **multi-skill-activation** (≥2 valid skill mentions, 76–97); **skill-activation** (exactly 1 skill mention, not stale, no work in flight, queue empty, no mode command, not goal mode, 98–102); matched command → `skill-command` (skill) / `builtin-command` (noArgs validated; `invalid-command` if args where none allowed; `prompt-command` for `/btw`(side)/other with free argument) (104–120); unresolved `/skill:` → `unresolved-skill-command` (122–125); else `submit`.
- `decideComposerSubmit` (132–215) converts the plan into a `SubmitDecision` with `rewritten`/`restoreText`/`editText`/`attachments`/`historyText`. `historyText` (135–136) blanks when the text was pure attachment links.
- `COMMAND_CONTROLS` (54): `/swarm:['on','off']`, `/goal:['pause','resume','cancel']`, `/btw:[]`. `leaves()` (56): `/new`,`/clear`.

`currentSubmitDecision` (1696–1721) in Composer: side-chat path (1700–1706) bypasses `decideComposerSubmit`; otherwise delegates. `canSend` (1723–1742). `showContinueButton` (1744–1757).

**`handleSubmit`** (1853–1967): `noop`→return; `invalid-command`→`client.notify({severity:'warning', title:t('composer.noArgCommand',{cmd})})` (1857); resolves `sessionBound` (1860–1867) then `passSubmitGate()` (1868) which runs `props.beforeSubmit()` and host-setup gate (1810–1817). Then `history.push(decision.historyText, snapshot)` and `historyEntrySnapshot=null`. Switch:
- `mode` (1875–1887): `preserveDispatchPolicy`, `armPlanMode`/`armGoalMode`/toggle swarm/tower, `restorePills()`.
- `skill-activation|skill-command|unresolved-skill-command` (1889–1905): `clearDispatchPolicy`, emit `command` (with skillName/skillPath).
- `prompt-command` (1907–1924): `clearDispatchPolicy`; delivery = runningSendMode when running & target main; `noteDefaultRunningSteerTriggered` when steer; emit `command` with delivery.
- `builtin-command` (1926–1940): if `leave` → persist pills for departure + emit `command`; else preserve pills + emit `command` with editText.
- `submit|multi-skill-activation` (1942–1965): build payload; if `deferSubmitReset!==true` run `clearAfterDispatch()`; if running: steer→emit `steer`; else emit `submit` with `forceQueue:true`; else emit `submit`.

**`handleRunningSend(delivery)`** (1819–1843): only for submit/multi-skill/main-prompt; gate; snapshot; `history.push`; reset unless deferred; emit `command`(prompt)/`steer`/`submit`(forceQueue). `handleSteer`(1845)/`handleQueue`(1849) call it. `handleSendOrContinue` (1759–1766): continue-button → gate then `emit('continue')`; else `handleSubmit`.

**Queue-vs-steer**: controlled by `runningSendMode` (from `useRunningSendMode`, default `'steer'`), `queued.value.length`, `props.deferSubmitReset`. See §8.

**Reset policies**: `clearDispatchPolicy` (1768–1771) = clear attachments + close mention; `preserveDispatchPolicy` (1772–1775). `resetAfterDispatch` (1777–1795) → `resetComposerAfterDispatch(effects, policy)` in `composerDraftLifecycle.ts:34–44` (sets text '', clearDraft, optional clearDraftAttachments, close menus, collapse). `clearAfterDispatch` (1797–1808) honors `deferSubmitReset` by comparing doc/attachmentOrder/browserReferences before clearing.

**Pill preservation**: `preserveAttachmentPills` (1653–1675), `persistPillsForDeparture` (1679–1694).

### 1.9 Keyboard handling (`handleKeydown`, 1996–2170)

Order (after composition guard `isComposingKeyEvent`, 1992–1994):
1. Work-mode Backspace at caret-0 (1999–2006): `clearWorkMode()`.
2. `Escape` (2008–2029): closes addMenu → dropdown → permDropdown → ctxCard (first open wins).
3. Slash menu open (2031–2059): Escape closes; ArrowDown/Up cycle `slashActive`; Enter/Tab select.
4. Mention menu open (2061–2100): Escape closes; Backspace on empty session-submenu token → `leaveMentionSessionMenu`; ArrowDown/Up navigate; Enter select; Tab complete.
5. `Ctrl/Cmd+S` (2102–2109): if running & !side-chat & !repeat → `emit('steerQueued', 0)` when queue non-empty else `handleSteer()`.
6. `Ctrl/Cmd+Enter` while running & !side-chat (2111–2118): `handleQueue()` if steer-mode else `handleSteer()`.
7. History Up/Down (2120–2149) when not expanded, no slash/mention open, no modifiers: ArrowUp & `canRecallOlder()` → snapshot entries offline + `recallOlder()`; ArrowDown while browsing → `recallNewer()` and restore snapshot via `pendingSeedEntries`.
8. Keymap bindings via `resolveComposerBinding('newline'|'send'|'swallow', {expanded})` (2151–2169).

**`insertNewlineAtCaret`** (2172–2179) → `editor.insertNewlineAtCaret()` (ProseMirror `splitBlock`).

**Composition** (1969–1994): `handleCompositionStart` sets flag, `handleCompositionEnd` clears on next tick; `isComposingKeyEvent` guards.

### 1.10 Other Composer logic worth rebuilding

- Toolbar label collapse engine: `measureToolbarCollapse` (2815–2863) + tokens (2784–2790) collapse `.mp-name`, then icon-only, then `model-gone`, based on name crush vs `--composer-valve-floor`; `ResizeObserver` on toolbar (2865–2874); reset watcher (2887–2907).
- Menu clamping to viewport: `clampToolbarPopupToViewport` (2946–3015) + `clamp{Model,Permission,Ctx}MenuToViewport` (3017–3051); `onViewportResize` closes menus on resize (3053–3057).
- Native desktop menus: `nativePermissionMenu`/`nativeModelMenu` (3151–3203) via `useComposerNativeMenuHost`, with `nativeModelItems` including a thinking `choices` submenu, cache note, and "More models…" footer.
- Thinking controls: `currentModel`, `thinkingAvailability`, `thinkingSegments`, `thinkingLevel`, `activeThinkingSegment`, `thinkingOn`, `thinkingReadonly`, `thinkingSuffix` (2612–2639); `setThinkingSegment` calls `client.setThinking(commitLevel(...))`.
- Media preview plumbing: `activeMediaEntries` (291–296), `previewMedia`/`previewImages`/`previewIndex` (323–334), `openMediaAttachment`/`closeMediaAttachment`/`removeMediaAttachment`/`reorderMediaAttachment`/`mentionMediaAttachment` (336–369).
- Attachment inventory bridge: `handleInventoryChange` (409–465), `upsertEditorAttachmentEntry` (467–526), `drivePillUpload` (1079–1114), `mintVideoThumbnail` (1116–1136), `remintMediaPreviews` (1299–1371), `recoverBrowserScreenshot` (1233–1243), `adoptFileAttachment`/`adoptMediaAttachment`/`fetchAndHydrateUnbackedMedia` (1377–1471), `patchPillEntry` (1473–1488).
- `insertFileAttachments` (1138–1214), `insertFileAttachment` (1216–1225), `insertScreenshotAnnotation` (1250–1277), `insertFolderPaths` (1048–1066), `insertPathMention` (1068–1077).
- `useAttachmentUpload` call (1490–1517) with `windowDrop`, `dropSurfaceVisible`, paste target resolution.
- Context card: `refreshCtxSnapshot` (2550–2573), watchers (2575–2593), `handleCompactFromCard` (2595–2598), `handleOpenContextDetail` (2600–2603), `onCtxCardKeydown` (2605–2610).
- Model dropdown helpers: `measureMenuDescriptions` (2721–2730) measuring `.pd-desc` width via `@chenglou/pretext`, `choosePermission` (2766–2769), `selectModel` (3140–3143), `onModelDropdownKeydown` (3127–3138).

---

## 2. `app-composer` editor chrome

### 2.1 `runtime/composerPlaceholder.ts` (73 lines)

- `composerPlaceholderAnchor(paragraph, prefix?, style?)` (20–30): inline lane → `{left: prefix.right + marginRight, top: paragraph.top}`; block lane → `{left: paragraph.left, top: prefix.bottom + marginBottom}`.
- `commandArgumentPlaceholderAnchor(caret, lineHeight)` (32–41): vertically centers the arg-hint text on the caret line.
- `isEmptyComposerDoc` (43–45): single empty paragraph.
- `buildComposerPlaceholderOverlay(text)` (47–54): creates `<span class="composer-placeholder-overlay" aria-hidden="true" hidden>` with `placeholderHtml(text)`.
- `setComposerPlaceholderOverlayText` (56–58) sets innerHTML.
- `composerPlaceholderLayout(anchor, host, scroll, clientWidth)` (60–73): returns `{left, top, maxWidth}` relative to host.

`placeholderHtml` (`app-core/src/lib/placeholderHtml.ts:6–15`) converts `<kbd>…</kbd>` runs to real `<kbd>` elements (others HTML-escaped); `placeholderText` (17–19) strips `<kbd>` tags for `aria-placeholder`.

### 2.2 `runtime/workModePill.ts` (89 lines)

- Types `WorkModeKind='plan'|'goal'`, `WorkModePillLane='inline'|'block'`, metrics structs.
- `workModePillLayout(paragraph, host, scroll, metrics)` (41–67) computes `left/top`, `inlineReserve` (inline lane: `marginLeft+width+marginRight`), `blockReserve` (block lane), and the pill box.
- `buildWorkModePill(spec, onDismiss)` (69–89): `<span class="wm-pill" data-work-mode=mode>` with `.wm-icon` (SVG `target` for goal / `file-edit` for plan), label span, and `<button class="wm-x" aria-label=title=dismissLabel>` (icon `close`). `mousedown` on the pill is `preventDefault`ed; dismiss `click` → `onDismiss`.

### 2.3 `runtime/createEditor.ts` (852 lines) — the chrome overlay + node views

**Chrome overlay** `updateComposerChrome` (230–325): computes command hint/arg visibility; finds `host.querySelector('p')`; derives host/paragraph rects and scroll; computes `workModePillLayout` (when a pill exists) and sets `pill.style.transform = translate3d(left,top,0)` + `--wm-pill-inline-reserve` / `--wm-pill-block-reserve` on `view.dom` (288–295). Placeholder: anchor via `commandArgumentPlaceholderAnchor` (command arg) or `composerPlaceholderAnchor` (297–302); positioning + `maxWidth` (307–324); sets `data-command-argument` / `data-needs-separator`. `scheduleComposerChromeUpdate` (327–330) coalesces through rAF; `flushComposerChromeUpdate` (332–336) for immediate.

**Node views**:
- `BrowserReferenceNodeView` (40–75): `<span>`; `renderBrowserReferencePill` + `setBrowserReferenceTooltip`; click/Enter/Space → `open(refId, dom)`.
- `MentionNodeView` (77–83): `buildMentionPill(attrs)`.
- `AttachmentNodeView` (85–119): `buildAttachmentPill`; `refresh` sets `aria-label` (name+comment) and truncates `.attachment-pill-name`; `update` rejects mismatched attId/kind/comment; `ignoreMutation` ignores non-selection.
- `PastedTextNodeView` (121–127), `QuoteNodeView` (129–135).

**EditorView config** (349–498): schema `composerSchema`, plugins `composerPlugins(...)`, `TextSelection.atEnd`; `attributes` `role=combobox aria-autocomplete=list aria-haspopup=listbox aria-disabled=false spellcheck=false autocomplete=off`; `dispatchTransaction` (365–381) maps bookmarks, updates state, `onChange` on docChanged, `notifyViewStateChange`, chrome updates; `nodeViews` mapping (382–406); `handleKeyDown` → `options.handleKeyDown`; `handleDOMEvents` keydown (Escape → options handler + preventDefault), focus/blur (notify selection watchers), copy (`writeComposerClipboard`), cut (write + delete); `clipboardSerializer`/`clipboardTextParser`/`clipboardTextSerializer`; **`handlePaste`** (433–478): composer MIME payload → `buildAttachmentClipboardPaste`; fresh clipboard text → `takeComposerClipboardFlavor` then attachment paste; long text → `pastedTextNode`; else `degradeForeignAttachmentLinks`+`parseClipboardText`. **`handleDrop`** (479–497): Files → preventDefault; text → drop at coords.

**Paste threshold** (`model/wireCodec.ts:182–200`): `PASTED_TEXT_MIN_CHARS = 2_000`, `PASTED_TEXT_MIN_LINES = 40`; `isLongPastedText` (192–200). `pastedTextPillLabel` (204–214) → first-line grapheme-truncated label (`PASTED_TEXT_LABEL_MAX = 24`).

**API surface** (`ComposerEditorApi`, contracts.ts:40–86): `dom`, `selectionStart/End`, `inlineTextRunStart`, `setSelectionRange`, `focus`, `getText`, `getSnapshot`, bookmark save/restore/discard, browser-reference get/insert/update, `setSnapshot`, `setText`, `insertNewlineAtCaret`, `setWorkMode`, `setSlashCommands`, `setPlaceholder`, `insertMention`, `insertTextAt`, `replaceTextRange`, `getSkillMentions`, `insertAttachment(s)`, `insertAttachmentWithText`, `activateAttachment`, `reorderAttachment`, `deactivateAttachment`, `removeAttachmentReferences`, `insertQuote`, `upsertAttachmentEntry`, `updateAttachmentEntry`, `refreshAttachmentLabels`, `getAttachmentEntries`, `getAttachmentInventory`, `getOrderedAttachmentIds`, `textOffsetAtCoords`, `setEditable`, `stashState`, `restoreState`, `destroy`. Implementations at 525–834.

`observeWorkModePill` (218–223) + `ResizeObserver` (501–505) keep the chrome aligned; `setWorkMode` (636–650) rebuilds the pill and clears reserves when removed.

### 2.4 `runtime/plugins.ts` (189 lines) — plugins & decorations

- `clipboardHasFiles` (15–20).
- `trailingPillCaretAnchor` (22–47): widget decoration `.mention-caret-anchor` (empty `<span>`, `side:1`) after a paragraph whose last child is a mention/attachment/quote/pasted_text — the caret anchor so the caret can sit after a trailing pill.
- `attachmentErrorDecorations` (49–70): node decorations `.attachment-missing` / `.attachment-error` from the registry (`attachmentRegistryKey`).
- `createLeadingSlashCommandDecorations` (72–91): inline deco `.composer-command-token` + `data-command-name` over the leading command range.
- `composerClipboardSerializer` (120–135): custom `quote`/`pasted_text` serializers.
- `writeComposerClipboard` (137–161): builds composer payload + `application/x-kimi-composer` MIME.
- `composerPlugins` (163–189): `history()`, `keymap` with `Mod-z`(undo), `Mod-y`(redo), `Mod-Shift-z`(redo), `Cmd-ArrowLeft`(selectTextblockStart), `Cmd-ArrowRight`(selectTextblockEnd), `Cmd-Shift-ArrowLeft/Right`(extendToTextblock), then `keymap(baseKeymap)`, `trailingPillCaretAnchor`, slash decorations, attachment error decorations, inventory plugin, browser-reference plugin.

The `.mention-caret-anchor` element has **no CSS rule** anywhere (grep across `packages` CSS/Vue returns nothing) — it is a zero-size invisible widget anchor.

### 2.5 Node-view pill builders (feature files)

- **Mention** `features/mention/pill.ts`: `MENTION_NAME_MAX=32`; `truncateMentionNameTo` (9–21) preserves extension; `buildMentionPill` (27–42) → `<span class="mention-pill mention-<kind>" data-mention-kind data-mention-name [data-mention-path]>` with `.mention-pill-icon` (kind SVG) + `.mention-pill-name`. Icons (`features/mention/icons.ts`): folder/file/skill/session glyphs; `fileMentionIconSvg` folder when `isFolder || path.endsWith('/')`.
- **Attachment** `features/attachment/pill.ts` (49 lines): `buildAttachmentPill` → `<span class="attachment-pill attachment-<kind>" data-attachment-id/kind/name>`; `image`/`video` get `tabIndex=0`, `aria-haspopup`, keydown Enter/Space swallowed; icon `attachment|image|video`; `.attachment-pill-name`; comment → `.quote-pill-comment` + `aria-label`.
- **Quote** `features/quote/pill.ts` (31 lines): `<span class="quote-pill" data-quote-text [data-quote-source]>` with `.quote-pill-icon` (quote glyph) + `.quote-pill-name` (= `quotePillLabel(text)`); comment → `.quote-pill-comment`.
- **Pasted text** `features/pasted-text/pill.ts` (32 lines): `<span class="quote-pill pasted-text-pill" data-pasted-text>` with icon (`text`), `.quote-pill-name` (`pastedTextPillLabel`), and `.quote-pill-comment` meta (`pastedTextMeta` → `composer.pastedTextLines`).
- **Browser reference** `features/browser-reference/pill.ts` (26 lines): `<span class="quote-pill browser-reference-pill" data-browser-ref-id role=button tabindex=0>`; icon `browser`, `.quote-pill-name` (truncated 32), optional `.quote-pill-comment`. Tooltip card built in `features/browser-reference/tooltip.ts` (`.mention-tip-browser` with source/target/preview/comment).

**Shared pill CSS** (`app-ui/src/style.css`):
- Base pills 1068–1097: inline-flex, gap `--space-05`, `font-weight: var(--weight-ui-strong)`, `padding-inline: var(--space-05)`, `transition: color var(--duration-fast) var(--ease-out)`.
- Interactive affordance 1099–1110 (file/skill mention + attachment buttons get `cursor:pointer` + hover underline).
- ProseMirror overrides 1123–1148.
- Name truncation 1154–1166 (`--p-pill-excerpt-max`, `--p-quote-pill-excerpt-max`).
- Icons 1168–1190 (`--p-ic-sm`, stroke hairline).
- Selection `.pill-in-selection` 1192–1197.
- `.quote-pill:focus-visible` 1199–1203; `.quote-pill-comment` 1204–1216 (prefix `❘`).
- Mobile quote-pill grid 1220–1242.
- `.mention-tip` tooltip 1248–1373+.
- `.mention-missing` 1762–1769 (55% ink + line-through); `.attachment-missing` 1773–1779; `.attachment-error` 1786–1791 (danger ink).

### 2.6 Clipboard / drop handling

Product-level wiring: editor `handlePaste`/`handleDrop` (§2.3); Composer's `useAttachmentUpload` adds document-level `paste` and window drag listeners (§4.3). Composer MIME `application/x-kimi-composer` (`features/attachment/clipboard.ts:76`); `mergePastedEntries` (32–74) remaps duplicate attIds/keys; `parseComposerClipboardPayload` (88+) validates and caps arrays. `degradeForeignAttachmentLinks` strips attachment links not known to the current doc.

---

## 3. Menus — Slash, Mention, and their composables

### 3.1 `SlashMenu.vue` (421 lines)

Props (9–18): `items: SlashCommand[]`, `activeIndex`, `query?`, `ranges?`, `layout: 'popup'|'sheet'` (default `popup`). Emits `select`, `hover`. `defineExpose({el: menuEl})` (59).

- Highlight segmentation: `pieces(text, ranges)` (25–36) splits into `{text,hit}` runs; `segmented` (42–55) maps items to `namePieces`, `descPieces`, section header (`showSkillsHeader` on first skill) and `dir` (`workspaceLabel` or `mention.<sourceKind>`). `descText` (38–40) = `item.desc` for skills else `t(item.desc)`.
- Scroll: `updateScrollState` (66–86) computes `thumb` + `scrolledUp`/`canScrollDown`; overlay thumb draggable via `onThumbPointerDown` (99–131, pointer capture); `maskImage` (133–141) fade mask via `mask-image` gradient using `--menu-scroll-fade`.
- `clampScrollToViewport` (145–162) caps height `min(--p-slash-menu-h, available)` using `visualViewport`.
- Lifecycle (164–198): sheet mode → just scroll state; popup → clamp + ResizeObserver + window/visualViewport listeners. `scrollActiveIntoView` (200–211) on `activeIndex`/`items` change.
- Template (230–254): `.slash-menu[data-menu-frame]` (popup styling 257–270; sheet reset 272–291); empty state `.slash-empty` `composer.noCommands`; `#composer-slash-menu` `.slash-scroll role=listbox`; section header `.slash-section-label` (`mention.skills`); rows `.slash-item` `role=option` `:id=composer-slash-option-<i>` `:aria-selected` `@pointermove="onRowPointerMove"` `@mousedown.prevent="emit('select', entry.item)"`; `.slash-name`/`.slash-desc`/`.slash-dir`; overlay `.scroll-thumb`.
- Highlight CSS: `.slash-match` (366–368) / `.slash-desc-match` (394–396) `font-weight: var(--weight-semibold)`. Active row `.slash-item.active` `--color-selected` (349–351). Touch sizing 375–381, narrow-viewport column layout 408–419.

### 3.2 `MentionMenu.vue` (708 lines)

Props (16–23): `items: MentionItem[]`, `activeIndex`, `loading`, `stale?`, `layout`, `submenuTitle?`. Emits `select`, `hover`, `back`.

- Sectioning: `rowSection` (41–51) → media/file/skill/browser/session; `startsSection` (53–55); `sectionLabel` (57–63) (`browserReference.group`/`composer.imagesAndVideos`/`mention.skills`/`composer.addFiles`); `rowIcon` (65–71); match-span helpers for skill/file/session/attachment (73–124).
- Scroll indicator identical to SlashMenu (136–211), plus `clampScrollToViewport` accounting for `headEl` height (215–232).
- Template (306–421): submenu head `.mention-submenu-head` (icon `chevron-left`, `@mousedown.prevent="emit('back')"`, `aria-label=mention.backToMentions`) when `submenuTitle`; loading spinner `.mention-spin` (loading & items); `.mention-scroll role=listbox`; section labels `.mention-section-label`; rows `.mention-item` `role=option` `:id=composer-mention-option-<i>` `@pointermove` `@mousedown.prevent="emit('select', row)"`. Row bodies per kind: browser (thumb + `.mention-browser-text` label/title·url), attachment (`AuthMedia`/`VideoRailPreview` thumb + label/name spans), skill (`.mention-name` + `.mention-meta` description + `.mention-dir` workspace), session-group (chevron-right), session (title + dir/meta), file/folder (name + dir).
- CSS: `.mention-item.stale` `opacity: var(--opacity-stale)` `transition: opacity var(--duration-slow) var(--ease-out)` (638–643); `.mention-item.active` `--color-selected` (628–630); `.mention-hit` semibold (670–673). Popup/sheet frames (424–465). Thumb 585–615.

### 3.3 `useSlashMenu.ts` (69 lines)

`update` (29–40): matches `/^\/\S*$/`, `filterCommandMatches(val, buildSlashItems(skills, {towerEnabled}), resolveDesc)` → items/ranges/active=0. `select` (42–66): skill → `insertSkillMention` (`stripSkillPrefix`); `acceptsInput` → text `"<name> "` + caret; else clear draft + `historyPush(name)` + `emitCommand(name)`.

### 3.4 `useMentionMenu.ts` (661 lines)

Ranking helpers: `skillMatchTier` (114–120: exact=4, prefix=3, substring=2, subsequence≥3 chars=1); `rankSkills` (122–136); `attachmentMatchTier` (158–173, adds compact/underscore-insensitive tier 2, exact=5/prefix=4/substring=3) + `rankAttachments` (175–193); `sessionMatchTier` (198–205) + `rankSessions` (215–227, cap `SESSION_MENU_LIMIT=50`); `mergeSessions` (207–213).

Kinds (`MentionItem`, 23–42): `browser`, `attachment`, `file`, `folder`, `skill`, `session-group`, `session`. `MentionEntry` (44–54) is the emitted form.

Behavior: `session-search` debounced `SESSION_SEARCH_DELAY_MS=150` (196) with abort controller; `getMentionToken` (312–325) detects the `@token` before the caret bounded by `inlineTextRunStart`. `items` computed (252–305) orders by query: empty → media+browser+session-group+local; non-empty → media+browser+local+session-group. Skill-grouped ordering when attachments empty and first local is a skill (295–297). `select` (585–608) opens session submenu for `session-group`, inserts via `insertMention(toEntry(item), {start,end})`; `complete` (619–651) completes file/folder paths (skips if stale) or skills; `close` (566–583) resets everything; `navigate`/`setActive`/`restoreActive` (335–362) preserve active row across re-search; `leaveSessionMenu`/`openSessionMenu` (496–512). `toEntry` (545–564). Returned surface (660) includes `getToken`, `items`, `active`, `loading`, `fileStale`, `sessionMenuOpen`.

### 3.5 `buildSlashItems` + commands (`app-core/src/lib/slashCommands.ts`)

- `SLASH_COMMANDS` (18–33): `/new /clear /login /plan /swarm /tower /goal /btw /compact /undo /fork /reload /export /status` with `desc` keys and `noArgs`/`acceptsInput`/`argHint`.
- `buildSlashItems(skills, {towerEnabled})` (170–188): builtins (drop `/tower` unless `towerEnabled`) + skill items. Skill item name `/${name}` for builtin-source skills else `/${SKILL_COMMAND_PREFIX}${name}` (`skill:`), with `isSkill:true`, `skillPath`, `sourceKind`, `workspaceLabel`, `acceptsInput:true`.
- `analyzeLeadingSlashCommand` (66–88): parses leading command + argument ranges, `needsArgumentSeparator`; `noArgs` commands with args → null.
- `filterCommandMatches` (412+) uses Fuse + pinyin, sorting non-skills before skills.

---

## 4. Attachment rail, features/attachment, `useAttachmentUpload`

### 4.1 `ComposerMediaRail.vue` (385 lines)

Props `entries: readonly AttachmentEntry[]`; emits `activate[entry,img]`, `mention[entry]`, `remove[attId]`, `reorder[attId,to]`.

- Drag/reorder: `pendingDrag` state; `onThumbPointerDown` (221–245) arms a drag (touch: 300 ms long-press timer); `onWindowPointerMove` (162–194) resolves intent via `mediaPointerIntent`; `activatePendingDrag` (118–129) sets `draggingId`, pointer capture, blurs `.media-thumb-btn`; `updateDragTranslate` (61–75) clamps via `clampMediaDragTranslate`; `updateDropPosition` (77–95) uses `mediaDropIndicatorCenter`; auto-scroll `runAutoScroll`/`updateAutoScroll` (97–116, 8px/frame within 32px edges); `finishDrag` (149–160) emits `reorder`; `onWindowPointerUp` (196–208) validates drop inside rail; Escape cancels (`onWindowKeydown` 215–219).
- Keyboard reorder: `onThumbKeydown` (253–264) → `mediaKeyboardReorderTarget` (Alt+ArrowLeft/Right).
- `thumbTransform` (266–279) shifts siblings by `calc((var(--p-composer-media-thumb) + var(--space-2)) * ±1)`.
- `watch(entries.length)` auto-scrolls rail to end (288–297); `onUnmounted` finishes drag.
- Template (302–339): `.composer-media-rail role=list` `@dragstart.prevent`; `.composer-media-drop-indicator` (span at `indicatorLeft`); `MediaThumb` per entry with props `:data-media-att-id`, `role=listitem`, `size="composer"`, `:kind`, `:name`, `:url`, `:thumbnail-url`, `:file-id`, `:session-id`, `:uploading`, `:error`, `:ordinal="entry.mediaOrdinal"`, `reorderable`, `:dragging`, `mentionable`, `:mention-label="t('composer.mentionNamed',{name})"`, `removable`, `:remove-label="t('composer.removeNamed',{name})"`; events activate/mention/remove/pointerdown/click.capture/keydown.capture.
- CSS: `.composer-media-rail` (343–353) `padding: var(--p-composer-media-inset) ...`; `.media-thumb` `transition: transform var(--duration-fast) var(--ease-in-out)` (367–369); `.is-dragging` no transition (371–374); reduced-motion disables (376–379).

### 4.2 `mediaRailDrag.ts` (47 lines)

`clampMediaDragTranslate` (1–11), `mediaPointerIntent` (13–21: ≤4px pending; non-touch → drag; touch → drag/scroll/cancel by axis), `mediaKeyboardReorderTarget` (23–34), `mediaDropIndicatorCenter` (36–47).

### 4.3 `MediaThumb.vue` (420 lines) — the rail thumb controls

- Props (8–28): `kind`, `name`, `url`, `thumbnailUrl`, `fileId`, `sessionId`, `uploading`, `error`, `ordinal`, `mentionable`, `mentionLabel`, `removable`, `removeLabel`, `size: 'default'|'composer'|'rail'`, `reorderable`, `dragging`. Emits `activate[img]`, `mention[]`, `remove[]`.
- `label`/`accessibleLabel` (44–56): name or `composer.attachmentImage`/`attachmentVideo`, plus `composer.uploading`/`uploadFailed` status. `isLocalUrl` (58) = blob:/data:.
- Template: `.media-thumb` with state classes; `Tooltip` (`composer.uploadFailed` on error); button `.media-thumb-btn` `:aria-label` `:aria-busy` `:aria-keyshortcuts` (Alt+ArrowLeft/Right when reorderable) `@click="onActivate"` (blurs on real click, emits `<img>`); thumbnail `<img>` / `VideoRailPreview` / `AuthMedia` / placeholder; badges `.media-thumb-badge` (spinner/error/`play`). Dock `.media-thumb-dock` with `.media-thumb-actions`: mention tool (icon `at`, `composer.mentionNamed`) and remove tool (icon `trash`, `composer.removeNamed`/`composer.remove`); `.media-thumb-ordinal` shows the ordinal.
- CSS: `.media-thumb-btn` `transition: border-color var(--duration-fast) ease` (152–161); `.is-dragging` opacity .55 + grabbing cursor (168–177); sizes `--p-composer-media-thumb`; badges centered; dock/actions opacity transitions; reduced-motion disables dock transitions (413–419).

### 4.4 `features/attachment/*`

- `entry.ts` (278 lines): `AttachmentEntry` interface (5–34) — `attId,key,kind,name,mediaOrdinal?,size?,mediaType?,lastModified?,path?,refCount,uploading,uploadProgress?,fileId?,sessionId?,error?,previewUrl?,thumbnailUrl?,purpose?:'browser-screenshot',browserAssetId?,remoteSource?`. `parseAttachmentThumbnailUrl` (40–42, data:image only ≤512 KiB), `parseAttachmentEntry` (51–99) draft/clipboard boundaries, `newAttId` (109–113, 8 base36 chars), `normalizeAttachmentPath` (115–139), `attachmentKeyFor` (141–145, `blob:<attId>` or `file://…`), `serializableAttachmentEntry` (147–151, drops previewUrl/uploadProgress), `isDraftEntryRecoverable` (153–161), media-ordinal helpers (163–232), `attachmentReferenceName` (262–270, `"<Image|Video> <n>"`), `kindSourceFor` (272–278).
- `inventory.ts` (301 lines): `AttachmentInventoryState` (9–14), `attachmentInventoryKey` plugin key (23), `AttachmentInventoryStep` (90–131, invertible, empty map), `applyAttachmentInventoryOperation` (61–88, immer), `createAttachmentInventoryPlugin` (152+), `attachmentRefCounts` (31–40), `attachmentReferencePositions` (243+), `deactivateAttachmentTransaction` (250–258, deletes references), `removeAttachmentReferencesTransaction` (260–266), `insertAttachmentsTransaction` (268–301, dedups duplicate image references).
- `registry.ts` (149 lines): `attachmentRegistryKey` (17), `orderedDocAttachments` (19–32) = `getOrderedAttachmentIds`, `countDocAttachments`, `createAttachmentRegistryPlugin` (119–148) reconciling refCounts and dropping preview URLs, `AttachmentRegistryCommand` upsert/patch.
- `clipboard.ts` (411 lines): `mergePastedEntries` (32–74), `COMPOSER_CLIPBOARD_MIME` (76), `parseComposerClipboardPayload` (88–136), `buildComposerClipboardCopy`, `buildAttachmentClipboardPaste`, `stashComposerFlavor`, `resolveComposerClipboardMime`.
- `adopt.ts` (72 lines): `adoptAttachment(editor, input, at?)` (30–72) inserts a space, builds entry with `ensureAttachmentMediaOrdinal`, inserts pill, upserts entry.
- `target.ts` (61 lines): `attachmentTargetFor` (4–32) maps attId (`1`,`m1`) to a turn attachment; `attachmentTargetAttrs` (45–61) stamps `data-attachment-*`/role/tabindex.
- `tooltipResolver.ts` (35 lines): `setAttachmentTooltipResolver` used by createEditor (createEditor.ts:510–514).

### 4.5 `useAttachmentUpload.ts` (351 lines)

Deps (24–49): `api` (media blob/url), `uploadImage`, `sessionId`, `insertFolderPaths`, `insertFileAttachment(s)`, `pasteTarget`, `adoptFileAttachment`, `adoptMediaAttachment`, `windowDrop`, `dropSurfaceVisible`.

Returns `{fileInputRef,isDragOver,openFilePicker,addFiles,handleFileInputChange,handleDragOver,handleDragLeave,handleDrop,adoptStoredDrafts}` (340–351).

- Storage: `readStoredDraft` (67–84) validates persisted drafts; `hydrateDraft`/`adoptStoredDrafts` (96–110); `watch(sessionId)` (308–310).
- `routeFiles(files, via, source, at?)` (119–161): calls `insertFileAttachments`, tracks `attachment_added` with `via`, `kind`, size bucket, count.
- `openFilePicker` (163–165), `addFiles` (167–169, source `'screenshot'`), `handleFileInputChange` (171–176, source `'picker'`).
- `handleDocumentPaste` (178–206): partitions items, routes file runs (renamed blobs `paste-<ts>.<ext>` via `renamePastedBlobs` 208–215) with source `paste-editor`/`paste-composer`, folder paths via `insertFolderPaths`.
- Window drag (217–306): `handleWindowDragEnter/DragOver/DragLeave` track `windowDragDepth` → `isDragOver`; `handleWindowDrop` partitions and routes (source `'drop'`); `dropSurfaceHidden` respects the surface visibility probe.
- `handleDragOver`/`handleDragLeave`/`handleDrop` (219–270) are the composer-card-level handlers. `onMounted` (319–328) registers `paste` + (when `windowDrop`) window drag listeners; `onUnmounted` removes them.

`AttachmentInputSource` type (`composerAttachments.ts:20`): `'drop'|'picker'|'paste-editor'|'paste-composer'|'screenshot'`. `insertsAttachmentReference(kind, source, enabled)` (22–28): file always; image only when auto-mention on and source `paste-editor`.

### 4.6 Media ordinals

In `entry.ts`: `nextAttachmentMediaOrdinal` (175–183), `ensureAttachmentMediaOrdinal` (185–198), `reassignAttachmentMediaOrdinal` (200–206), `normalizeAttachmentMediaOrdinals` (208–232), `rebaseAttachmentMediaOrdinals` (234–260). `referenceNameForAttachment` (Composer.vue:297–302) uses `attachmentReferenceName`.

### 4.7 Upload progress

`drivePillUpload` (Composer.vue:1079–1114): `beginUpload` generation guard; `onProgress` throttles patches (skip same percent, ≥120 ms gate) → `patchPillEntry({uploadProgress: loaded/total})`; resolves to `{fileId,mediaType,...}` or `upload-failed`. `remintMediaPreviews` (1299–1371) re-mints image previews/video thumbnails after reload (retry backoff `250*2^(n-1)` capped `MAX_REMINT_ATTEMPTS=3`, 1284–1297).

---

## 5. Input history — `useInputHistory.ts` (196 lines)

- Constants `MAX_HISTORY=100`, `MAX_HISTORY_BYTES=1 MiB` (7–8). Entry = `string | {text, snapshot}` (19). `parseEntry` (21–28).
- Persistence under `STORAGE_KEYS.inputHistory`; legacy string-array migration (49–65); `boundedHistory` (30–47) caps per-session count and total bytes.
- `push(entry, snapshot?)` (84–104): skips empty, compacts snapshots (drops previewUrl/thumbnailUrl), dedups identical last entry.
- `recallOlder` (131–147): on first recall captures `draftBeforeHistory` (text + snapshot) and `browsingSessionId`, starts at last entry; also refuses when attachments present (`hasAttachments` 135).
- `recallNewer` (149–158): moves forward or restores draft.
- `restoreDraft` (160–164), `resetBrowsing` (166–169, bumps `recallRevision`), `isBrowsing` (171–173).
- `applyHistoryText` (114–129): sets text, fires `deps.onRecall`, and on next tick restores caret to end (guarded by revision/session).
- `watch(sessionId)` (179–184): leaving a session while browsing restores the draft.

**Composer integration** (Composer.vue): `useInputHistory` at 810–830 (recall replaces editor text or restores snapshot into the attachment store; guarded with `restoringInputHistory` so `handleInput` doesn't fight it). `resetHistoryBrowse` (395–398). `historyEntrySnapshot` offline of attachments during browse (2126–2129, 2140–2146). `restoreBrowsingDraftForDeparture` (400–407) persists the offline snapshot on departure/unmount. Entry keys are pushed on submit (`history.push(decision.historyText, snapshot)`).

**Escape behavior**: the composer's `handleKeydown` does **not** special-case Escape for history browsing. Escape only closes overlays (addMenu/dropdown/permDropdown/ctxCard/slash/mention, 2008–2100). Browsing is exited by editing text (`handleInput`→`resetHistoryBrowse`, 1039–1040), by session switch, or on unmount via `restoreBrowsingDraftForDeparture`. `forgetInputHistory(sid)` (67–72) exists for explicit purge (used elsewhere).

---

## 6. `ContextComposition.vue` (270 lines) + `ContextSummaryBody.vue` (122 lines)

**ContextComposition** props (8–16): `snapshot: SessionContextSummary|null`, `ctxUsed?`, `ctxMax?`, `size: 'compact'|'expanded'` (default compact), `selectedRoles?: readonly string[]`. Emits `toggle[role]`.
- `selectable`/`filtering` (24–25); `usedTokens`/`maxTokens` (26–27); `usage` (29–38) → `inspector.usedLabel` or `inspector.usedPercent` + total.
- `groupCountLabel` (40–45) → `inspector.compositionCount.<role>` with `inspector.compositionCount.unknown` fallback.
- `rows` (47–66): per-group width %, label, selected.
- Template (69–): `.ctx-usage` headline/total + `headline-extra` slot; `.ctx-composition-bar` (`aria-label=inspector.composition`) of `Tooltip`-wrapped `button.ctx-composition-seg` (`data-context-role`, width, `aria-pressed`, `@click="emit('toggle',role)"`) when selectable, else static spans; `.ctx-role-list` with `.ctx-role-row`/`.ctx-role-toggle` (marker/name/tokens/share); `.ctx-composition-free` filler.
- CSS: `--context-color` per role; `.ctx-role-toggle.selected` `--color-selected`; `.muted` opacity .4; focus ring 254–259.

**ContextSummaryBody** props (8–23): `snapshot`, `ctxUsed?`, `ctxMax?`, `loading?`, `error?`, `canCompact?`, `canOpenDetail?`, `showDivider?`. Emits `compact`, `openDetail`.
- `hasContent` (32). Template: `.ctx-summary-body` (`is-refreshing` when loading && snapshot → opacity .5); `ContextComposition`; loading spinner / error (`role=alert`) / `inspector.noContext` empty text; stale `inspector.staleSummary` (`role=status`); optional divider; `.ctx-summary-actions` with two `Button variant=secondary size=xs`: `inspector.compactContext` (`:disabled="!canCompact"`, `@click="emit('compact')"`) and `inspector.viewDetails` (v-if `canOpenDetail`).

**Composer usage**: the context card (3694–3723) renders `ContextSummaryBody` with `:snapshot`, `:ctx-used`, `:ctx-max`, `:loading=ctxLoading`, `:error=ctxError`, `:can-compact="Boolean(sessionId) && !running"`, `:can-open-detail=canOpenContextDetail`, `show-divider`, `@compact="handleCompactFromCard"`, `@open-detail="handleOpenContextDetail"`. Card gets `class="ctx-card" role="dialog" :aria-label="t('inspector.title')"` and clamping via `ctxCardStyle`.

---

## 7. `PastedTextDialog` + `usePastedTextStats`

**`dialog.ts`** (`dialogs/pastedTextDialog.ts`, 25 lines): `pastedTextDialogState` shallowRef `{text, save?}`; `openPastedTextDialog(text, save?)`; `closePastedTextDialog()`; `usePastedTextStats()` (19–25) returns `(lineCount,charCount) => "<t(composer.pastedTextLines)> · <t(composer.pastedTextChars)>"` with locale-formatted numbers.

**`PastedTextDialog.vue`** (119 lines):
- `draft` synced from state (17–19); `editable` = `save!==undefined` (21); `dirty` (22); `description` = stats of `pastedTextLineCount`/`pastedTextCharCount` (23–24).
- `requestClose` (26–44): if dirty → `useConfirmDialog().confirm({title:'composer.pastedTextDiscardTitle', message:'composer.pastedTextDiscardMessage', confirmLabel:'composer.pastedTextDiscard', variant:'danger'})`.
- `onPrimary` (50–54): saves when dirty, closes.
- `onCopy` (56–63): `copyTextToClipboard`, then `copied` for 1500 ms.
- Template: `<Dialog :open :title=composer.pastedTextTitle :description size="lg" panel-class="pasted-text-dialog" initial-focus=".pasted-text-dialog__text" @update:open="onOpenChange">`; `Textarea v-model=draft class="pasted-text-dialog__text" :rows=18 :resize=false :readonly=!editable`; foot: Copy button (icon `check`/`copy`, label `composer.pastedTextCopied`/`common.copy`) + primary (icon `check`/`close`, label `composer.pastedTextSave`/`common.close`).
- CSS: `.pasted-text-dialog__frame` focus ring; `.pasted-text-dialog__text` mono, `white-space: pre`, `clip-path: inset(0 round var(--radius-md))`.

**Exports** (`app-components/src/index.ts:111–112`): `PastedTextDialog`, `openPastedTextDialog`, `usePastedTextStats`.

---

## 8. Composer keymap & running-send

### 8.1 `resolveComposerBinding` (contracts seam)

The prompt mentions `lib/composerKeymap.ts`; that file **does not exist**. The resolver lives in `packages/app-client/src/contracts.ts:103–144`:
- `ComposerKeymapAction = 'send' | 'newline' | 'swallow'` (103); `ComposerKeyBinding.matches(e)` (105–107); `ComposerKeymapContext = {expanded}` (109–111).
- `defaultComposerKeymapResolver` (118–131): `newline` matches `Enter+Shift` (no meta/ctrl/alt); `send` matches `Enter` without shift/alt AND `(metaKey||ctrlKey||!expanded)` — i.e. plain Enter sends while collapsed, while expanded needs Cmd/Ctrl+Enter; `swallow` returns null.
- `setComposerKeymapResolver` (135–137) lets the host (desktop) override; `resolveComposerBinding` (139–144).

Used in Composer `handleKeydown` (2151–2169): `newline` → `insertNewlineAtCaret`; `send` → `handleSubmit`; `swallow` → preventDefault only.

### 8.2 Enter / Shift+Enter / Mod+Enter summary (composer)

- **Enter** (collapsed): send (`resolveComposerBinding('send')` default) → `handleSubmit` (2158–2163).
- **Shift+Enter**: newline (`resolveComposerBinding('newline')`) → `insertNewlineAtCaret` (2152–2157).
- **Ctrl/Cmd+Enter while expanded**: send (default resolver). **Ctrl/Cmd+Enter while running & !side-chat**: queue/steer toggle (2111–2118).
- **Ctrl/Cmd+S while running**: steer/inject (or `steerQueued` if a queue exists) (2102–2109).
- ProseMirror-level (plugins.ts keymap): `Mod-z` undo, `Mod-y`/`Mod-Shift-z` redo, `Cmd-ArrowLeft/Right` textblock start/end, `Cmd-Shift-ArrowLeft/Right` extend.

### 8.3 `useEscInterrupt.ts` (36 lines)

State `armed`; `press()` (19–30) requires `working()`; a second press within 2000 ms (`deadline = Date.now()+2000`, timer auto-resets) fires `interrupt()`. `watch([sessionId, working], reset, {flush:'sync'})` and `onScopeDispose(reset)`.

Wired by hosts: `ConversationPane.vue:677` and `SideChatPanel.vue:72` create it, pass `:interrupt-armed="escInterruptArmed"` to `Composer`, and an Escape keydown handler (`ConversationPane.vue:722–735`) calls `pressEscInterrupt()` only when working, no overlays/popups open, not repeat, not composing. The composer's stop button renders `.stop.is-armed` + `ESC` glyph when `interruptArmed` is true (3568–3573).

### 8.4 `useRunningSendMode.ts` (73 lines)

Module-singleton `runningSendMode` ref (default `'steer'`), `runningSendTipVisible`. localStorage keys `kimi-web.running-send-mode`, `kimi-web.running-send-steer-tip-seen`. `setRunningSendMode` (44–50); `noteDefaultRunningSteerTriggered` (52–57) shows the one-time tip; `dismissRunningSendTip` (59–63). `loadRunningSendTipSeen` (33–38) suppresses the tip once a mode is explicitly chosen. Consumed by Composer at 203–213 and in submit paths (1955, 1911, 2114).

---

## 9. Full composer keyboard-shortcut inventory

| Keys | Where handled | Effect |
|---|---|---|
| `Enter` | default send binding (Composer 2158) | Send (collapsed). |
| `Shift+Enter` | newline binding (2152) | Insert newline (`splitBlock`). |
| `Ctrl/Cmd+Enter` | send binding; running branch (2111) | Send (expanded); while running & !side-chat → queue (steer-mode) or steer (queue-mode). |
| `Ctrl/Cmd+S` | 2102 | Running & !side-chat: `steerQueued`(0) if queue non-empty else steer. |
| `Escape` | 2008–2100 | Close add/dropdown/perm/ctx; close slash; close mention; mention session-submenu Backspace-with-empty. Host-level double-Escape interrupts (useEscInterrupt). |
| `ArrowUp`/`ArrowDown` | 2123–2148 (history) and 2043–2086 (menus) | History recall (no menu/expanded) or menu navigation. |
| `Tab` | 2053/2072/2093 | Select slash/mention item (or `complete` on mention when items exist); closes empty menus. |
| `Backspace` | 1999 (work-mode) / 2067 (mention) | At caret-0 on work-mode pill → clear mode; empty session-submenu token → leave submenu. |
| `Alt+ArrowLeft`/`Alt+ArrowRight` | rail (254–264) / MediaThumb aria-keyshortcuts | Reorder media in the rail. |
| `Mod-z` / `Mod-y` / `Mod-Shift-z` | editor plugins (173–181) | Undo / redo. |
| `Cmd+ArrowLeft/Right`, `Cmd+Shift+ArrowLeft/Right` | editor plugins (177–180) | Textblock start/end / extend selection. |
| `Space` / `Enter` (on pills) | attachment pill keydown (pill.ts:24–29), browser-ref nodeview (createEditor 51–56) | Swallow / open browser reference. |
| `Meta/Ctrl+Enter` | BrowserReferenceDetails dialog (33–34) | Save reference details. |

Add-menu keyboard nav (`onAddMenuKeydown`, 2440–2459): Escape/Tab/ArrowUp/ArrowDown.

---

## 10. i18n keys used by the composer (from `app-i18n/src/locales/en/`)

`composer.ts` (all keys): `inputLabel, placeholder, commandArgumentHint, send ('Send ↵'), continue, queueLabel, placeholderRunning, placeholderRunningMobile, placeholderRunningSteer, placeholderRunningSteerMobile, runningSteerTipLead, runningSteerTipSettings, runningSteerTipTail, runningSteerTipDismiss, starting, queuePending, queueSteer, queueSteerMobile, queueDragTitle, editQueued, queuedAttachments, attachmentImage, attachmentVideo, imagesAndVideos, mentionNamed, attachmentOpenUnsupported, dropToAttach, remove, removeNamed, mediaAttachments, uploading, uploadFailed, addMenu, addFiles, addFilesDesc, addScreenshot, addScreenshotDesc, screenshotFailed, screenshotSessionGone, addGoalDesc, addPlanDesc, addSwarmDesc, addTowerDesc, noCommands, slashSheetTitle, slashSearchPlaceholder, mentionSheetTitle, mentionSearchPlaceholder, addSlash, addSlashDesc, addMention, addMentionDesc, interrupt, interruptConfirm, interruptTitle, expandTitle, collapseTitle, thinkingSuffix, thinkingSuffixEffort, noArgCommand, localFolderOnRemote, pastedTextLines, pastedTextChars, viewPastedText, pastedTextTitle, pastedTextCopied, pastedTextSave, pastedTextDiscardTitle, pastedTextDiscardMessage, pastedTextDiscard`.

`mention.ts`: `searching, noMatch, skills, sessions, backToMentions, global, builtin, openSkill, copyPath, attachmentUploadFailed, attachmentUploadInterrupted, viewFullscreen, mediaPreviewLoading, mediaPreviewUploading, mediaPreviewUnavailable, stateUploading, stateUploaded, stateUploadFailed`.

`status.ts`: `permissionManual[/Desc], permissionAuto[/Desc], permissionYolo[/Desc], planLabel, planPlaceholder, workModeDismiss, goalLabel, goalPlaceholder, swarmLabel, swarmDismiss, towerLabel, towerDismiss, thinkingLabel, thinkingTooltip, cacheNote, starredModels, moreModels, ctxTooltip, modeNotSupported`.

`commands.ts`: per-command `desc` + `btw.argHint`, `compact.argHint`.

`browserReference.ts`: `group ('Web pages'), capturedAt, comment, commentPlaceholder, screenshotUploading, screenshotFailed, screenshotUnavailable, regionScreenshot, includeScreenshot, retryScreenshot, save, missing, stale`.

`inspector.ts`: `title, usedLabel, usedPercent, ringTooltipWithMax, composition, compactContext, viewDetails, noContext, staleSummary, role.*, compositionCount.*`.

`shortcuts.ts`: `edit, unassigned, notGlobal, channelDisabled`.

`common.ts`: `copy, close, cancel, save`.

---

## 11. Notable findings / traps for a rebuild

- **No voice input control exists** anywhere in the composer.
- `.attach-btn` is referenced only in media-query CSS (5120/5177/5184) but never in the template — dead class (template uses `composer-attach`).
- `.mention-caret-anchor` widget (plugins.ts:35) has no CSS rule — it is a zero-size invisible anchor.
- The work-mode pill, `.wm-pill`/`.wm-x`, the placeholder overlay, and the caret anchor are **DOM nodes appended by `createEditor.ts`** into the ProseMirror host, not Vue elements; their styling is in Composer.vue's `.ph :deep(...)` blocks plus tokens set imperatively (`--wm-pill-inline-reserve`, `--wm-pill-block-reserve`).
- Product composer state is driven by a live ProseMirror `EditorState` plus side registries: `attachmentInventoryKey`, `attachmentRegistryKey`, `browserReferenceKey`. `getOrderedAttachmentIds()` (registry) and the inventory plugin's `orderedIds` are distinct orderings.
- Submit is a pure decision function (`decideComposerSubmit`) separated from emission; the queue-vs-steer and reset decisions are policy objects (`clearDispatchPolicy`/`preserveDispatchPolicy`) plus `deferSubmitReset`.
- Both inline menus fall back to `BottomSheet`-hosted "sheet" layouts on mobile; the search inputs edit the same `/token`/`@token` in `text`, so filtering/selection semantics are shared (Composer 3749–3850).
- Menus are dismissed through a document-level capture `click` listener (`onDocClick`, 2514–2524) and `trackMenuSurface`; Escape handling lives in the composer keydown/preventDefault path.
