# 01 — Shell, Titlebar, Sidebar & Session List (source-level UI spec)

Source root: `/mnt/sda3/work/projects.old/cli/kimi-code/`
All paths below are relative to that root unless absolute. Study is Vue 3 `<script setup>` + scoped CSS, i18n via `vue-i18n` (`t('…')`), shared UI primitives from `@moonshot-ai/app-ui`, shared sidebar/session components from `@moonshot-ai/app-components`.

## 0. Source map (files covered)

| Area | File |
|---|---|
| App shell | `apps/desktop/src/renderer/App.vue` (3051 lines) |
| Global CSS (reset, keyframes, tokens) | `apps/desktop/src/renderer/style.css` (635 lines) |
| Token layer | `packages/app-ui/src/style.css` (1799 lines) |
| Custom titlebar | `apps/desktop/src/renderer/components/window/CustomTitleBar.vue` (277) |
| Sidebar | `apps/desktop/src/renderer/components/Sidebar.vue` (881) |
| Session list panel | `packages/app-components/src/sidebar/SessionListPanel.vue` (1384) |
| Session row | `packages/app-components/src/SessionRow.vue` (1042) |
| Pinned list | `packages/app-components/src/PinnedSessionList.vue` (923) |
| Workspace group | `packages/app-components/src/WorkspaceGroup.vue` (482) |
| Section header | `packages/app-components/src/sidebar/SidebarSectionHeader.vue` (132) |
| Workspace directory | `packages/app-components/src/sidebar/WorkspaceDirectory.vue` (210) |
| Workspace hover card | `packages/app-components/src/sidebar/WorkspaceHoverCard.vue` (139) |
| Workspace context menu | `packages/app-components/src/sidebar/WorkspaceMenu.vue` (143) |
| RC device switcher | `packages/app-components/src/sidebar/RcDeviceSwitcher.vue` (387) |
| Emoji picker | `packages/app-components/src/SessionEmojiPicker.vue` (223) |
| Workspace icon | `packages/app-components/src/WorkspaceIcon.vue` (62) |
| User menu | `apps/desktop/src/renderer/components/UserMenu.vue` (635) |
| Update pill | `apps/desktop/src/renderer/components/UpdateIndicator.vue` (362) |
| Debug pill | `apps/desktop/src/renderer/components/DebugMenu.vue` (266) |
| Server auth gate | `apps/desktop/src/renderer/components/ServerAuthDialog.vue` (84) |
| Forced upgrade | `apps/desktop/src/renderer/components/ForcedUpgradeDialog.vue` (143) |
| Mobile top bar | `packages/app-components/src/mobile/MobileTopBar.vue` (153) |
| Mobile switcher sheet | `apps/desktop/src/renderer/components/mobile/MobileSwitcherSheet.vue` (612) |
| Mobile settings sheet | `apps/desktop/src/renderer/components/mobile/MobileSettingsSheet.vue` (758) |
| Bottom sheet | `packages/app-components/src/dialogs/BottomSheet.vue` (163) |
| Search dialog | `packages/app-components/src/dialogs/SearchSessionsDialog.vue` (501) |
| Sidebar layout | `packages/app-client/src/composables/useSidebarLayout.ts` |
| Mobile breakpoint | `packages/app-client/src/composables/useIsMobile.ts` |
| Drag composables | `packages/app-components/src/composables/useSessionDrag.ts` |
| Anchored menu hook | `packages/app-components/src/composables/useAnchoredMenu.ts` + `lib/anchored-menu.css` |
| Workspace hooks | `packages/app-components/src/sidebar/useWorkspaceHoverCard.ts`, `useWorkspaceRename.ts`, `groupScopedProps.ts` |
| Scrollbar hook | `packages/app-client/src/composables/useOverlayScrollbar.ts` |

---

## 1. App shell grid (`App.vue` + `style.css`)

### 1.1 DOM skeleton

Template root `App.vue:2382`:
```
.app-shell
  ServerAuthDialog (v-if showServerAuth)          App.vue:2383
  .app  (state classes, :inert="showOnboarding")   App.vue:2384–2398
    CustomTitleBar (v-if hasCustomTitleBar)        App.vue:2399–2404
    <template v-if="!isMobile">
      Sidebar (ref=sidebarRef)                     App.vue:2406–2422
      ResizeHandle.side-handle (v-show !collapsed) App.vue:2423–2432
    MobileTopBar (v-else)                          App.vue:2436–2443
    ConversationPane (v-show mainView==='chat')    App.vue:2445
    SessionAdminView (v-show mainView==='sessionAdmin') App.vue:2486
    PanelTabs (right panel)                        App.vue:2493
    IconButton.right-panel-toggle                  App.vue:2512–2524
    IconButton.sidebar-toggle-btn                  App.vue:2526–2536
    IconButton.new-chat-btn                        App.vue:2541–2551
    SelectionActionBubble                          App.vue:2557
    section.terminal-panel (v-if terminalEverOpened) App.vue:2574–2596
    TerminalDropZone (v-if available && !mobile)   App.vue:2598
    ModelPicker / ModelSwitchConfirmDialog / SettingsDialog / StatusPanel / … App.vue:2601–2724
    MobileSwitcherSheet (v-if isMobile)            App.vue:2728
    MobileSettingsSheet (v-if isMobile)            App.vue:2754
  OnboardingWizard (v-if initialized && showOnboarding, OUTSIDE .app) App.vue:2791
  LoginDialog (outside .app)                       App.vue:2804
  MediaLightbox / FileContextMenuHost / ForcedUpgradeDialog App.vue:2818–2832
```

### 1.2 `.app-shell` (App.vue:2840–2852)
```
position: fixed;
top: var(--app-top, 0px); left:0; right:0;
height: 100vh;  height: 100dvh;  height: var(--app-height, 100dvh);   /* progressive */
display: flex; flex-direction: column; overflow: clip; box-sizing: border-box;
```
Fixed top offset + explicit height is the mobile visual-viewport clamp (soft keyboard).

### 1.3 `.app` grid (App.vue:2853–2885)
```
.app {
  flex: 1; min-height: 0; position: relative;
  display: grid;
  grid-template-columns: auto 0 minmax(0, 1fr) auto;   /* col1 sidebar | col2 resize | col3 content | col4 */
  grid-template-rows: minmax(0, 1fr) auto;             /* row1 content | row2 terminal */
  background: var(--bg); color: var(--color-text);
  overflow: clip; box-sizing: border-box;
}
.app > * { min-height: 0; min-width: 0; }
.app > .side         { grid-column: 1; grid-row: 1 / -1; }   App.vue:2887
.side-handle         { grid-column: 2; grid-row: 1 / -1; }   App.vue:2888
.app:not(.mobile) > .con { grid-column: 3; grid-row: 1; }    App.vue:2889
.terminal-panel      { grid-column: 3; grid-row: 2; }        App.vue:2966–2967
```
Column 2 is a fixed `0` track that only carries the 4-px `ResizeHandle` (which bleeds via negative margins). Column 4 is the right panel (`PanelTabs` occupies col 3–4 while open; `panel-expanded` collapses col 3 to `0`).

### 1.4 State classes on `.app` (App.vue:2386–2396)

| Class | Condition (script) | CSS effect |
|---|---|---|
| `mobile` | `isMobile` (`App.vue:263`, `useIsMobile()`) | `grid-template-columns:1fr; grid-template-rows:auto 1fr` (App.vue:2959–2962); hides sidebar, `.ch-panel`, `.ch-toggles:not(:has(.ch-terminal))`, `.ptb-hide` (App.vue:2907–2911); `.terminal-panel{display:none}` (2988–2990) |
| `sidebar-collapsed` | `sidebarCollapsed && !isMobile` | header paddings (see 1.7) |
| `macos-desktop` | `isMacosDesktop` (`@moonshot-ai/app-core/lib`) | `-webkit-app-region: drag` on panel headers (App.vue:3024–3048); shifts floating toggles (2934–2937, 2949–2951) |
| `windows-desktop` | `isWindowsDesktop` | (class present; base path uses it for polling interval `App.vue:850`, no direct CSS here) |
| `custom-titlebar` | `hasCustomTitleBar` | `padding-top: var(--titlebar-height)` (App.vue:2868–2870); `.right-panel-toggle` shifted below titlebar (2865–2867) |
| `vibrancy` | `isMacosDesktop && vibrancy` (`useVibrancy`) | `.app.macos-desktop.vibrancy{background:transparent}` (2879–2881); `html.macos-desktop.vibrancy` chain transparent in style.css:260–264 |
| `fullscreen` | `isFullscreen` (`useFullscreen()`, App.vue:265) | resets collapsed header clearances (3008, 3020) and toggle lefts (2938, 2952) |
| `panel-expanded` | `panel.panelExpanded.value` | `grid-template-columns:auto 0 0 minmax(0,1fr)` (2872); hides `.con`, `.terminal-drop-zone`, `.terminal-panel` (2874–2878) |
| `right-panel-open` | `panel.panelVisible.value` | removes the right reserve padding on `.chat-header`/`.sa-head` (2918–2921) |

`html`-level classes (not on `.app`) added in `main.ts`: `macos-desktop` (main.ts:107), `windows-desktop` (111), `custom-titlebar` (113). `html[data-menu-open]` is toggled by `useMenuDragRegions.ts:4–13` (watches app-ui `anyMenuOpen`, sets attribute; style.css:630–635 forces `-webkit-app-region:no-drag !important` on everything while a menu is open so menus stay clickable inside drag regions).

### 1.5 `--app-height` / `--app-top` plumbing
- Writer factory `createAppViewportVarsWriter` — `packages/app-client/src/lib/appViewportVars.ts:10–29`: writes `--app-height: <h>px` and `--app-top: <t>px` only when the value changed (dedup).
- App wiring `App.vue:341–353`: `setAppHeight()` reads `window.visualViewport` (`height`, `offsetTop`) falling back to `window.innerHeight`; `syncAppHeight()` rAF-coalesces.
- Listeners mounted at `App.vue:367–370` (`visualViewport.resize`, `visualViewport.scroll`, `window.resize`); removed + properties dropped at `App.vue:464–473`.
- Consumers: `.app-shell` top/height (App.vue:2842/2847); `BottomSheet` max-height `${var(--app-height,100dvh)*0.86}` (BottomSheet.vue:94); dock-card budgets (`style.css:178–182`).

### 1.6 z-index layering (tokens `packages/app-ui/src/style.css:462–478`)
```
--z-base:0  --z-raised:1  --z-sticky:100  --z-dropdown:200  --z-overlay:300
--z-modal:400  --z-modal-dropdown:500  --z-toast:600  --z-tooltip:650  --z-max:9999
```
Used here: `.right-panel-toggle`, `.sidebar-toggle-btn`, `.new-chat-btn` → `var(--z-sticky)` (App.vue:2904,2930,2945); `CustomTitleBar` → `--z-sticky` (CustomTitleBar.vue:200); sidebar seam/thumbs → `--z-raised`; sidebar/backend/workspace/rc/user/pinned menus → `--z-dropdown`; `Dialog` → modal; `BottomSheet` scrim/panel → `--z-overlay` (BottomSheet.vue:75); `DebugMenu` menu → `--z-modal-dropdown` (DebugMenu.vue:231) so it can sit above a modal.

### 1.7 Inert regions & collapsed-clearance tokens
- `.app` gets `:inert="showOnboarding"` (App.vue:2397) — onboarding wizard sits outside `.app` and must stay focusable.
- `.sessions` list gets `:inert="sessionsCollapsed || undefined"` (SessionListPanel.vue:856); `.group-sessions` gets `:inert` while collapsed (WorkspaceGroup.vue:233); `.pinned-fold` gets `:inert="collapsed||undefined"` (PinnedSessionList.vue:584); terminal panel `:inert="!terminalOpen"` (App.vue:2582).
- Clearance tokens (`style.css:196–197`): `--header-collapsed-clearance:78px`, `--header-collapsed-clearance-macos:146px`; consumed by `.chat-header`, `.session-admin .sa-head` (App.vue:2999–3009), `.panel-tab-bar` (3011–3021). `--space-6` / `--space-2` substitutes under `.custom-titlebar`/`.panel-expanded`.

### 1.8 Floating Toggle buttons (App.vue:2512–2551, styles 2891–2957)
- `.right-panel-toggle` — shown `v-if="!isMobile"`; absolute top `var(--panel-head-inset)` right same, `z-index:var(--z-sticky)`, `-webkit-app-region:no-drag`; icon swaps `panel-collapse-right`/`panel-expand-right`; `.right-panel-live` dot (StatusDot running) top-right when `browserOutOfView` (2891–2899). Under `.custom-titlebar` its `top` = `calc(var(--titlebar-height) + (var(--panel-head-h,48px) - var(--icon-button-sm))/2)` (2865–2867).
- `.sidebar-toggle-btn` — `v-if="!isMobile && (isMacosDesktop || (sidebarCollapsed && !hasCustomTitleBar))"`; absolute top 11 px left 16 px; `animation: sidebar-toggle-btn-in 0.18s var(--ease-out) 0.12s backwards` (opacity-only keyframe 2955–2957). macOS left 84 px (2934–2937), fullscreen 16 px.
- `.new-chat-btn` — `v-if="!isMobile && sidebarCollapsed && !hasCustomTitleBar"`; left 42 px (macOS 110 px, fullscreen 42 px); same entrance animation; icon `chat-new`.

### 1.9 Global keyframes & reset in `style.css`
- `kimi-card-in` (341–344): `from opacity0 translateY(8px) scale(.995)`.
- `kimi-check-in` (345–349): scale 0.4 → 1.15 (60%) → 1.
- Reduced-motion block (356–365): all animations → `0.001ms`, iteration-count 1, transitions 0.001ms.
- Sidebar-toggle / new-chat / folder-plus SVG hover animations: see §3.
- Kimi logo eyes: `.ch-eyes` (`kimi-eye-look 16s ease-in-out infinite`), `.ch-eye` (`kimi-eye-blink 11s ease-in-out infinite`), click `kimi-eye-blink-once 0.24s ease-in-out` (style.css:366–406).
- Scrollbars (style.css:297–319): Firefox `scrollbar-width:thin`, `scrollbar-color: color-mix(in srgb,var(--color-text) 12%,transparent) transparent`; WebKit 6px bars, thumb `color-mix(…12%…)`, hover 25%, radius 999px.
- `#app` pinned `position:fixed; inset:0` (style.css:237–240); html/body `overflow:hidden` (246–249).
- `--anim-rive-spin:416.7ms; --anim-leftbar:533.3ms; --anim-leftbar-shrink:200ms` (style.css:480–484).

---

## 2. Design tokens (canonical: `packages/app-ui/src/style.css`)

Spacing `style.css:247–255`: `--space-05:2px --space-1:4px --space-1-5:6px --space-2:8px --space-3:12px --space-4:16px --space-5:20px --space-6:24px --space-8:32px`.

Radii `318–387`: `--radius-xs:4px --radius-sm:6px --radius-md:8px --radius-lg:12px --radius-xl:16px --radius-2xl:20px --radius-full:999px --radius-window:14px --radius-window-chip:calc(--radius-window − --space-2)=6px`. Menu concentric: `--radius-menu-row:var(--radius-sm)` (334), `--menu-pad:3.5px` (344), `--radius-menu-item:calc(--radius-lg − --menu-pad − --p-hairline)` (345).

Text scale `577–581`: `--text-2xs:calc(--ui-c1 − 1px) --text-xs:var(--ui-c1) --text-sm:calc(--ui-b2 − 1px) --text-base:var(--ui-b2) --text-lg:var(--ui-t2)`. Legacy: `--ui-font-size:var(--ui-b2)` (43), `--ui-font-size-sm/xs/lg/xl` (44–47).

Weights `593–599`: `regular 400, caption 450, option-label 475, medium 500, ui-strong 525, section-label 600, semibold 700`.
Leads `584–592`: `solid 1, tight 1.25, caption 1.4, normal 1.5, prose 1.6, relaxed 1.7`.

Motion `511–535`: `--ease-out:cubic-bezier(.16,1,.3,1)`, `--ease-in-out:cubic-bezier(.4,0,.2,1)`, `--duration-fast:120ms`, `--duration-base:160ms`, `--duration-slow:260ms`, `--side-width-anim: width .28s cubic-bezier(.4,0,.2,1)`, `--duration-flash:1200ms`.

Icons `641–654`: `--p-ic-sm:14px --p-ic-md:16px --p-ic-lg:20px --p-ic-dock:18px --p-ic-dock…`, `--p-hairline:0.5px` (656). Focus ring `624–626`: `--p-focus-ring-w:3px`, `--p-focus-ring:0 0 0 var(--p-focus-ring-w) var(--color-accent-soft)`.
Button boxes `682–684`: `--icon-button-sm:26px --icon-button-xs:20px`; `--touch-target-min:44px` (688).
Layout `699`: `--p-sidebar-w:264px`; `--p-sidebar-seam-h:13px` (679); `--p-scroll-seam-h:18px`.
Sidebar footer chip geometry `381–387` (`--radius-window-chip`).
Workbar pill `458–459`: `--wm-x-size:calc(--p-ic-sm + --space-1)`.

Colors (semantic, light) `120–233`: `--color-bg:#fff --color-surface:#f5f5f5 --color-surface-raised:#fff --color-surface-sunken:#f5f5f5 --color-sidebar-bg:#f9fbfc --color-sidebar-tint:rgba(255,255,255,.35)` (999); text `--color-text:rgba(0,0,0,.9) --color-text-strong:#000 --color-text-muted:rgba(0,0,0,.6) --color-text-faint:rgba(0,0,0,.45) --color-text-quaternary:rgba(0,0,0,.3)`; `--color-line:rgba(0,0,0,.2) --color-subtle:rgba(0,0,0,.05) --color-line-strong:rgba(0,0,0,.24)`; fills `--color-hover:rgba(0,0,0,.03) --color-selected:rgba(0,0,0,.05) --color-selected-hover:rgba(0,0,0,.08)`; accent `--color-accent:#1783ff --color-accent-hover:#167ff7 --color-accent-soft:#e8f3ff --color-accent-bd:rgba(23,131,255,.25)`; status `--color-success:#0e7a38 --color-warning:#a9610a --color-danger:#c0392b --color-done:#8250df --color-attention:#ff9f0a` (+ `-soft`/`-bd` variants); `--color-topbar-bg-frost: color-mix(in srgb, var(--color-surface) 78%, transparent)` (365), `--p-topbar-backdrop: saturate(150%) blur(12px)` (366); menu glass `--color-menu-bg:rgba(255,255,255,.95)` (+ dark), `--p-menu-backdrop: blur(24px) saturate(1.8)`; shadows `--shadow-xs/sm/menu/md/lg/xl`, `--shadow-menu` (486).
Dark overrides: `html[data-color-scheme="dark"]` block `68–91` and `@media (prefers-color-scheme:dark) html[data-color-scheme="system"]` `93–114`; `--color-sidebar-tint:rgba(0,0,0,.22)` (1000/1011).
Brand: `--blue:#1783ff --blue2:#167ff7 --soft:#e8f3ff --logo:#1783ff` (16–21), dark `#1a88ff/#258eff/rgba(26,136,255,.1)` (69–76).

---

## 3. CustomTitleBar (`components/window/CustomTitleBar.vue`)

### 3.1 Layout (template 157–194)
```
header.custom-titlebar[.is-fullscreen]  (aria-label "Kimi Code", drag region)
  .custom-titlebar-safe   (padding-left --space-3, width/height env(titlebar-area-*))
    .custom-titlebar-brand
      BrandLogo (size=24, variant=theme, canary)   :161
      <span>Kimi Code</span>                        :162
    IconButton.custom-sidebar-toggle                :164–173
      icon panel-expand / panel-collapse (per sidebarCollapsed)
    nav.custom-menubar [aria-label t('app.applicationMenu')] @focusout=onMenuFocusout  :174
      button × {file,edit,view,help}                :175–189
    UpdateIndicator.custom-update                   :191
```
Menu labels `app.menuFile/Edit/View/Help` (i18n `en/app.ts`).

### 3.2 Behaviour
- `bridge()` (37–45) returns `window.kimiDesktop`; `popup(id)` (47–61) reads button rect, sets `openMenu=id`, calls `kimiDesktop.popupWindowsMenu({id, x:rect.left, y:rect.bottom})` (native Win/Linux menubar popup), clears `openMenu` in `finally` guarded by a request counter.
- Triggers: `@mousedown.prevent`, `@click=popup(id)`, `@mouseenter` (opens the hovered menu while another is open), `@focus=onTriggerFocus`, `@keydown=onKeydown`.
- Keyboard nav `onKeydown` (93–112): `Escape`→`preventDefault`+restore focus origin; `ArrowLeft/Right`→cycle focus among the 4 triggers (wrap); `ArrowDown`/`Enter`/`Space`→`popup(id)`.
- **Alt-tracker** `StandaloneAltTracker` (`lib/menuAccess.ts`): `onWindowKeydown` (114–133) feeds `keydown`, and on a standalone `Alt` keydown `preventDefault`; `Alt+F/E/V/H` opens the corresponding menu (127–132). `onWindowKeyup` (135–145) — a standalone Alt *keyup* enters menu access: focus `file` trigger (or restore origin). Mounted on `window` keydown/keyup (147–154).
- Focus management: `menuAccessOrigin` remembered on trigger focus (83–85), cleared on focusout when focus leaves all triggers (`focusLeavesMenu`, 87–91), restored on Escape (121–124).

### 3.3 Styles (196–276)
- `.custom-titlebar` — `position:absolute; inset:0 0 auto; z-index:var(--z-sticky); height:var(--titlebar-height); background:var(--color-sidebar-bg); border-bottom:0.5px solid var(--color-line); -webkit-app-region:drag; user-select:none`.
- `.custom-titlebar-safe` — `width:env(titlebar-area-width,100%); height:env(titlebar-area-height,var(--titlebar-height)); margin-left:env(titlebar-area-x,0px); padding-left:var(--space-3)`. Fullscreen (217–221): width/height 100%, `margin-left:0`.
- `.custom-titlebar-brand` — flex, gap `--space-2`, `font-size:var(--text-sm)`, weight `--weight-medium`, `-webkit-app-region:no-drag`; logo cursor default.
- `.custom-sidebar-toggle` — `margin-left:--space-2`, no-drag.
- `.custom-menubar` — flex, `margin-left:--space-2`, no-drag.
- `.custom-menubar button` — `height:calc(var(--titlebar-height) − 2*var(--space-1)); padding:0 var(--space-3); border:0; border-radius:var(--radius-sm); color:var(--color-text-muted); font-size:var(--text-sm)`. Hover / `[aria-expanded=true]` → `background:var(--color-hover); color:var(--color-text)`. `:focus-visible` → `box-shadow:var(--p-focus-ring)`. `forced-colors` fallback (271–276) adds `outline: medium solid Highlight`.
- `.custom-update` — `margin-left:--space-2`, no-drag.
- `--titlebar-height` defined by `html.custom-titlebar { --titlebar-height: env(titlebar-area-height, 40px); --media-preview-top-inset: var(--titlebar-height); }` (style.css:18–21).

---

## 4. Sidebar (`components/Sidebar.vue`)

### 4.1 Props / emits / expose
Props (65–76): `colWidth=220`, `collapsed=false`, `dragging=false`.
Emits (78–90): `select:{sessionId,source}`, `create`, `createInWorkspace:[workspaceId]`, `addWorkspace`, `editWorkspace:[ws]`, `addWorkspacePaths:[paths]`, `generateTitle:[id,done]`, `deleteWorkspace:[id]`, `openSettings`, `login`, `collapse`.
`defineExpose` (235): `openSearch, toggleSearch, isSearchOpen(), setStatusTab, selectSibling, revealPinnedSection`.

### 4.2 Root markup (322–340)
```
aside.side [macos-desktop, custom-titlebar, vibrancy, collapsed, no-anim]
  :style width collapsed ? '0px' : colWidth+'px'
  div.col  (:style width colWidth+'px')
    drag handlers: @dragenter/@dragover/@dragleave/@drop (folder drop)
```
`.side` styles (511–546):
```
--sb-inset:var(--space-2); --sb-pad-x:var(--space-4); --sb-gutter:16px; --sb-gap:var(--space-2);
--sb-action-inset:calc((max(--ui-font-size-sm*--leading-tight, --p-ic-md) + 2*--space-2 − --icon-button-sm)/2);
--sb-hover:var(--color-hover); --sb-selected:color-mix(in srgb,var(--color-selected) 75%,transparent);
background:var(--color-sidebar-bg); flex row; justify-content:flex-end; overflow:hidden; min-width:0; height:100%;
transition: var(--side-width-anim), visibility .28s; user-select:none;
```
`.side.macos-desktop.vibrancy{background:var(--color-sidebar-tint,transparent)}` and `.ch/.sidebar-actions/.side-footer` transparent (534–539). `.side.collapsed{visibility:hidden}` (544–546). `.side.no-anim` (and `.col`) `transition:none` (540–543). `.col` (548–561): column flex, `border-right:0.5px solid var(--line)`, `container-type:inline-size; container-name:sidebar-col`, `transition:var(--side-width-anim)`.
`textarea/input/[contenteditable]` re-enable `user-select:text` (531–533).

### 4.3 Brand header `.ch` (template 341–398; styles 563–646) — only when `!hasCustomTitleBar`
- `.ch` — flex row space-between, gap 8px, `padding:var(--space-3)`, `min-height:calc(26px + 2*var(--space-3))`, `container-type:inline-size; container-name:sidebar-header`. macOS: `padding-left:80px; -webkit-app-region:drag`, `.ch-brand{display:none}` (575–581).
- Brand logo `<svg.ch-logo ref=logoRef viewBox="0 0 32 28.2791" role=img aria-label="Kimi Code" @click=onLogoClick>` (346–364), generated by `scripts/icon-tools/build-brand-icons.mjs`. Eyes `.ch-eyes` / `.ch-eye` paths (356–359); face radial gradient `#chLogoFace` `#117DFB → #449BFF → #77B6FF` (348–352). `.ch-logo` styles (582–594): height 22px, `cursor:pointer`, `transition:transform .18s ease`, hover `transform:scale(1.08)`.
  - **Blink animation**: `blinkOnce()` (306–314) — removes class, forces reflow (`getBoundingClientRect`), adds `.blink-now`, clears after 300 ms. CSS (style.css 366–406): `.ch-eyes{animation:kimi-eye-look 16s ease-in-out infinite}`, `.ch-eye{animation:kimi-eye-blink 11s ease-in-out infinite}`, `.blink-now .ch-eye{animation:kimi-eye-blink-once 0.24s ease-in-out}`. Keyframes `kimi-eye-look` (glance ±2px), `kimi-eye-blink` (scaleY .12), `kimi-eye-blink-once` (scaleY .1 at 50%). Reduced-motion disables (393–396).
- `.ch-name` — text "Kimi Code", `font-size:var(--ui-font-size)`, weight 500, `line-height:22px`.
- Dev backend Pill `.ch-backend` (367–377): rendered only `v-if=isDev`; `Pill[clickable]` `@click=toggleBackendMenu`; shows `backend` kind span (`.ch-backend-kind.is-v2` accent, 631–633) + `· endpoint` (`.ch-backend-ep`) + chevron-down. Dev state from `api/devBackend.ts` (`fetchDevBackendState`, `switchDevBackend`, `shortOrigin`) — `isDev = import.meta.env.DEV && desktopBridge` (42–49).
- `.ch-tail` (380–397): `DebugMenu` (384, canary/dev only), collapse `IconButton.ch-collapse` `v-if="!isMacosDesktop"` tooltip `collapseTooltip` (label `sidebar.collapseSidebar`, key `toggleSidebar`) `@click.stop=emit('collapse')`, `UpdateIndicator` (396).
- Container queries: `@container sidebar-col (max-width:320px){.ch-backend-ep{display:none}}`; `(max-width:250px){.ch-name{display:none}}` (641–646).

### 4.4 `RcDeviceSwitcher` (400) — see §5.9.

### 4.5 Action buttons `.sidebar-actions` (template 404–415; styles 648–741)
Grid `minmax(0,1fr) auto`, `padding:0 var(--sb-inset) var(--space-1)`, z-index 1, `background:var(--color-sidebar-bg)`. Under `.custom-titlebar` `padding-top:var(--space-2)` (658–660).
- `button.btn-new-chat` (405–409) — `@click.stop=emit('create')`; content: `Icon chat-new`, `t('sidebar.newChat')` ("New Session"), `Kbd :keys=newChatKeys`. Grid `1 / -1`. Hover `background:var(--sb-hover)`. Kbd fades in on hover/focus (691–701): `opacity:0 → 1` `var(--duration-base) var(--ease-out)`.
- `button.search` (410–414) — `@click=onSearchButtonClick` (tracks `action_invoked{searchSessions,button}` then `openSearch()`); content `Icon.search-icon`, `span.search-input` = `t('sidebar.search')` ("Search"), `Kbd :keys=sessionSearchKeys`. Same Kbd fade. `:focus-visible{background:var(--sb-hover); outline:2px solid var(--color-accent-bd); outline-offset:-2px}` (720–725). `.search-icon{transform:translateY(-0.5px)}`.
- `openSearch()` (115–118): `client.loadAllSessions()` then `showSearch=true`. `toggleSearch()` (120–126). Shortcut `searchSessions`, default `mod+k` (`lib/keymap.ts:28`).

### 4.6 Status tabs `.status-tabs` (template 422–430; styles 743–762) — only when `sidebarTabs`
`useSidebarTabs()` (storage `kimi-web.sidebar-multi-tab`, `packages/app-core/src/composables/useSidebarTabs.ts`). `statusTab` ref `'open'|'done'|'workspaces'` (144); reset to `'open'` when tabs turned off (147–149).
`SegmentedControl.status-seg` size sm, `:options=statusTabOptions`, full width, each `.ui-seg__item{flex:1; justify-content:center}`. Options (179–191): `open`=`sidebar.tabOpen` ("Open"), `done`=`sidebar.tabDone` ("Done"), `workspaces`=`sidebar.tabWorkspaces` ("Projects"). `swatch:var(--color-accent)` shown on `open`/`done` when `openAttention`/`doneAttention !== null` (attention indicator). `setStatusTab` (193–197) also `client.ensureDoneSessions()` when switching to done. Vibrancy variants (757–762).
Attention computed from `openTabAttention(...)` over pinned+flat sessions (151–175) → `'approval'|'question'|'aborted'|'unread'|null` (`sessionDisplayStatus.ts:32–46`).

### 4.7 `SessionListPanel` (432–446) — see §5.

### 4.8 Footer `.side-footer` (448–464; styles 764–798)
Flex row, `padding:var(--space-2) calc(var(--sb-inset)+var(--sb-action-inset)) var(--space-2) var(--sb-inset)`, `border-top:0.5px solid var(--line)`, `background:var(--color-sidebar-bg)`, z-index 1.
- `.side-footer-account` → `UserMenu @login @open-settings` (452).
- `IconButton.side-footer-settings` (454–463) — label `settings.title`, tooltip `settingsTooltip` (`openSettings`), `@click.stop=emit('openSettings')`.
- `.side-footer::before` seam (782–798): absolute bottom-100% `height:var(--p-sidebar-seam-h)`, three stacked `linear-gradient(to top, color-mix(in srgb,var(--color-text) 1.5%/1%/0.75%,transparent))` washes, `opacity:0`, `transition:opacity var(--duration-slow) var(--ease-out)`; `.side-footer--shadowed::before{opacity:1}` when `panelRef.sessionsCanScrollDown` (450).

### 4.9 Folder-drop overlay (466–476; styles 800–843)
Shown while a folder drag hovers (`.show` class). State: `folderDropDepth`/`folderDropActive` (237–238); handlers `onFolderDragEnter/Over/Leave/Drop` (245–274) use `canDropWorkspaceFolders()`, `looksLikeFolderDrag()`, `extractDroppedFolderPaths()` (`@moonshot-ai/app-core/lib`); on drop emits `addWorkspacePaths`. Overlay `.folder-drop-overlay` (800–820): absolute inset 0, `background:color-mix(in srgb,var(--color-sidebar-bg) 72%,transparent)`, `pointer-events:none`, opacity/visibility transition `var(--duration-base) ease`. Card `.folder-drop-card` (821–835): flex, gap `--space-3`, `padding:var(--space-4)`, `border-radius:var(--radius-lg)`, `border:0.5px dashed var(--color-accent)`, `background:var(--color-bg)`, color accent, `font-size:var(--ui-font-size-lg)`, `box-shadow:var(--shadow-md)`; content `Icon folder lg` + `t('sidebar.dropToAddWorkspace')` ("Drop to add project").

### 4.10 Backend menu (479–496; styles 845–879)
`Transition name="menu-pop"` wraps `Menu.backend-menu` (fixed, `z-index:var(--z-dropdown)`), anchored by `useAnchoredMenu` (`toggleBackendMenu` → `toggleAnchored(e,'left')`, 284–287). Rows: `check` icon when current (`.section-menu-check`), `.backend-menu-name` (mono), `.backend-menu-url` (mono, muted). `chooseBackend` (289–301) calls `switchDevBackend`, then `window.location.reload()`. `menu-pop` transition (865–879): enter `opacity/transform var(--duration-base) var(--ease-out)`, leave `var(--duration-fast)`, `scale(0.97) translateY(var(--menu-pop-shift,-2px))`.

### 4.11 Search dialog mount (497–506)
`SearchSessionsDialog v-if=showSearch :sessions=:workspaces=:active-id=` with `@select=onSearchSelectSession`, `@select-workspace=onSearchSelectWorkspace`, `@close`. `onSearchSelectSession` (135–138) emits `select{source:'search'}` and calls `panelRef.locateSession(id)`. See §8.

### 4.12 Keyboard shortcuts & sibling nav
- `selectSibling(delta)` (199–218): walks `panelRef.getSiblingOrder()`; for workspaces tab emits `createInWorkspace`, else expands group and emits `select{source:'sidebar'}`.
- Shortcut defaults (`lib/keymap.ts`): `newSession=mod+n`, `searchSessions=mod+k`, `toggleSidebar=mod+b`, `openSettings=mod+,`.
- Sidebar itself has no keydown listener; shortcut resolution is centralized in `useShortcuts.ts` / `keymap.ts`.

---

## 5. Session list + rows (`packages/app-components/src/**`)

### 5.1 `SidebarSectionHeader.vue` (132)
Props (4–14): `title, collapsed, toggleLabel, labelClass?, headingClass?, titleClass?, toggleClass?, collapsedToggleClass?, actionsClass?`. Emit: `toggle`.
Markup: `.sb-sec-label[.labelClass]` > `.sb-sec-heading[.headingClass] @click.stop=emit('toggle')` (`.sb-sec-title[.titleClass]` + `button.sb-sec-fold[.toggleClass, collapsed && .sb-sec-fold--on/.collapsedToggleClass]` with chevron-down, `:aria-expanded`) + `.sb-sec-actions[.actionsClass]` (slot `actions`).
Styles (42–131): label uppercase `var(--weight-section-label) var(--text-xs)`, color `--faint`; padding-inline `var(--space-2) var(--sb-action-inset)`; fold button 16×16, `opacity:0` until label hover / heading focus-within / `--on`; chevron 12×12 `transition:transform var(--duration-base) var(--ease-out)`; `.sb-sec-fold--on svg{transform:rotate(-90deg)}`; reduced-motion disables transition.

### 5.2 `SessionListPanel.vue` (1384)
**Props** (49–57): `statusTab:'open'|'done'|'workspaces'`, `canEditWorkspace=false`, `workspaceHoverEnabled=false`, `canOpenWorkspaceDirectory=false`.
**Emits** (59–68): `select:[sessionId]`, `createInWorkspace`, `addWorkspace`, `editWorkspace`, `generateTitle`, `deleteWorkspace`, `openWorkspaceDirectory:[path]`, `update:statusTab`.
**Expose** (724–732): `revealPinnedSection, locateSession, locateWorkspace, getSiblingOrder, groupOfSession, expandGroupIfCollapsed, sessionsCanScrollDown`.
**Derived state**: `allGroups/pinnedWorkspaceGroups/pinnedSessions/pinnedEntries` (75–95); `flatSessions` (101–105) excludes pinned-workspace sessions; `listMode:SidebarViewMode` persisted (`loadSidebarViewMode`, 306).
**Structure** (template 735–1132):
- `.session-list-panel{display:contents}` (1136–1138).
- `.sessions-head[.sessions-head--scrolled]` (737–845): `PinnedSessionList` (741–788, only `pinnedEntries.length>0 && statusTab==='open'`) + `SidebarSectionHeader` (789–844) with slot `actions`: New-project `folder-plus` (when workspaces), collapse-all/expand-all (grouped; `expand`/`collapse` icon), new-project again (grouped), view-switcher `view-switch` (toggleViewMenu). `.sessions-head`: `padding:var(--space-3) var(--sb-inset) 0`, transparent border-bottom; `::after` seam (13px) same 3-layer gradient; `--scrolled` shows border+seam (1140–1167).
- `.sessions` scroller (847–863): classes `scrolling`, `sessions--collapsed`, `pinned-drag-active`, `flat-pinned-drop-hover`; `:inert`; handlers scroll/dragover/drop/dragleave/mouseenter/mouseleave. Styles (1183–1216): `padding:0 var(--sb-inset) var(--space-3)`, `scrollbar-width:none`, custom overlay thumb; collapsed → `opacity:0; visibility:hidden; transform:translateY(-6px)`, visibility transition delayed `var(--duration-base)`. `.pinned-drag-active{box-shadow:inset 0 0 0 1px var(--color-accent)}`, `.flat-pinned-drop-hover{… 2px …}`.
- Three content branches: **open** (flat rows / grouped groups, 864–949), **done** (952–1037, flat rows or `.done-group` with `.done-gh` header + collapsed sessions + show-more), **workspaces** → `WorkspaceDirectory` (1039–1049).
- Overlay thumb `.sessions-thumb[.visible]` (1052–1061; styles 1218–1246): right 0, `width:var(--space-1)`, `background:color-mix(in srgb,var(--color-text) 12%,transparent)`, hover 25%, opacity transition.
- `WorkspaceMenu` (1063–1073), `WorkspaceHoverCard` (1074–1082), view `Menu.view-menu` (1083–1131).
**Group drag-reorder**: `.ws-drop-target` with `.drop-before{box-shadow:inset 0 2px 0 var(--color-accent)}` / `.drop-after{… -2px …}` (1248–1249); `.ws-locate-flash` accent-soft flash (1251–1269, keyframes `ws-locate-fade` `var(--duration-flash) var(--ease-out)`).
**Locate/flash**: `flashSessionRow`/`locateSession`/`locateWorkspace` (563–655) read `--duration-flash` via `readDurationMs` and scroll `[data-session-id]`/`[data-ws-id]` into view with `behavior:smooth` unless reduced-motion (574–576). `.se-locate-flash` / `.pin-workspace.ws-locate-flash` share `se-locate-fade`.
**View menu rows** (1084–1131): labels `sidebar.viewGroup`, items `viewFlat` (`list`), `viewGrouped` (`folder-tree`), then `sortGroup` with `sortManual` (grip) / `sortRecent` (clock), separator + `sessionAdmin` (`session-admin`) when sidebarTabs. `chooseListMode`/`chooseSortMode`/`openSessionAdmin` (482–495). `useAnchoredMenu` align `right` (478–480).
**Sidebar-specific style classes** (1139–1380): `.side-section-toggle{color:var(--faint)}` hover `--dim`, svg 13px; `.done-gh` row (1275–1340) with hover wash, folder icon, masked name, count (tabular), `.done-gh-act` hover-in actions, `.done-gh-count` fades out on hover; `.show-more`/`.show-more-row` (1342–1372); `.empty` (1374–1380).
**Inline rename** driven by `useWorkspaceRename` (657–671) → `renamingId/renameValue/renameInputRef/startRenameWorkspace/confirmRenameWorkspace/cancelRenameWorkspace/updateRenameValue`. `openGroupListeners` (700–722) is the v-bind payload passed to `WorkspaceGroup` (kind of “scoped emit bag”).
**Group-scoped records**: `createGroupScopedRecords` (`groupScopedProps.ts:32–57`) + `EMPTY_GROUP_RECORD` + `scopedActiveSessionId` (`#active-session-in-other-group` sentinel) computed at 412–427.

### 5.3 `SessionRow.vue` (1042) — the row primitive
**Props** (20–39): `session:Session, active:boolean, approvalCount=0, questionCount=0, unread=false, stateTag?:'open'|'done', compactPinned=false, showPinnedWorkspace=false`.
**Emits** (41–54): `select[id], rename[id,title], generateTitle[id,done], renameStateChange[editing], dragstart[id,event], archive[id], restore[id], delete[id], fork[id], reload[id], export[id], pin[id]`.
**Derived** (56–99): `isFlat` (has `cwdLabel`), `subLabel`, `showSubRow`, `showCompactPr`, `displayStatus` (`sessionDisplayStatus`), and booleans `showQuestionBadge/showApprovalBadge/showAbortedBadge/showBusySpinner/showUnreadDot/hasStatus/hasBadge`.
**Markup** (447–699):
- Root `.se` classes `on, flat, compact-pinned, has-sub, has-compact-pr, has-badge`; `@click=emit('select')`, `@contextmenu=onRowContextMenu`, `@dragstart=emit('dragstart')`, `@mouseenter=onTitleEnter`.
- `.row` > `.row-main` (Tooltip=compactWorkspaceTooltip) → `.lead` (message icon if compact) + `.left`: rename-wrap OR title. Title `.t` `.t-inner` with optional emoji `button.emoji` (click `openPickerFromRow`, dblclick stop) then `displayText`; `@dblclick.stop=startRename`.
- Inline rename `.rename-wrap[.generating]` → `input.rename-input` (`:readonly=generatingTitle`, keydown enter/esc, composition events, blur commit) + `.gen-dots` (`<i/>×3`) + `IconButton.gen-title-btn` (shown when `config.autoSessionTitle !== false`).
- Compact PR pill `.pr.compact-pr.pr--{state}` (`git-merge`/`git-pull-request`, `#N`).
- `.act` (status cluster): question Badge (`info`, `workspace.awaitingAnswer` "Answer"), approval Badge (`warning`, `workspace.awaitingPermission` "Approve"), aborted Badge (`danger`, `workspace.aborted` "Failed"); `.ts` time; `.st` → `Spinner` (running) or `.unread-dot`; `.ha` hover actions: `.reopen-btn` (`undo`) when done, else `.pin-btn` (`pin`/`unpin`) + `.complete-btn`/`.archive-btn` (`state-done`/`archive`).
- `.sub[.sub--pinned]` second line: `WorkspaceIcon` (if showSubIcon), `.sub-text` (Sub-tooltip when pinned), `.pr` pill (open/merged/closed colors).
- Right-click `Menu.menu.anchored-menu` teleported to body (623–680) with items (627–677): Set Emoji (`emoji`), Mark read/unread (`mail`), Fork (`git-fork`), Reload (`refresh`, non-done), Pin/Unpin, Reopen (done) / Mark done-or-Archive, Rename (`pencil`), separator, Copy session ID (`copy`, `@danger=copyFailed`), Export (`download`), separator, Delete (`trash`, `danger`).
- Emoji picker teleported (684–697) `SessionEmojiPicker.picker.anchored-menu`.
**Interactions**:
- Menu: `openMenu/closeMenu` (111–122) with document mousedown + resize listeners; `onRowContextMenu` (351–358) positions at cursor via `positionMenuAtCursor` (360–383, flips X/Y, sets `--menu-pop-shift`). `copySessionId` (387–396) 1.5 s feedback. Row actions `forkRow/reloadRow/exportRow/togglePinRow/toggleUnreadRow/startArchive/startRestore/startDelete` (398–437) all close menu first.
- Rename: `startRename` (270–282) focus+select; `finishRename` (283–290) emits `rename` only if changed and not the last gen-filled title; `commitRename` skips while generating; `onRenameEnter/Escape` IME-guarded (295–303); `onGenTitle` (325–345) calls backend with callback restoring/filling the input; global `pointerdown` finish handler while renaming (309–322); `renameStateChange` emitted on `renaming` watch (347–349).
- Emoji: `positionPicker`/`openPicker`/`closePicker` (160–212) anchor Math with flip; `onPickerKeydown` Escape; `applyEmoji` (249–260) tracks `session_emoji_changed`.
**Styles** (701–1040):
- `.se` — `--se-pad-x:var(--space-2)`, `padding:8px var(--se-pad-x)`, `border-radius:var(--radius-sm)`, cursor pointer. Hover `background:var(--sb-hover)`; `.on` → `var(--sb-selected)`. In `.sessions` context `--se-pad-x:calc(var(--sb-pad-x,20px) − var(--sb-inset,12px))` (1030–1035); flat siblings margin-top `--space-05` (1036–1038).
- Title marquee: `.t` masked fade (`--sb-fade`); on hover `.t.scrollable .t-inner{transform:translateX(var(--sb-scroll-d)); transition-duration:var(--sb-scroll-dur); transition-delay:300ms}` base `transition:transform 160ms linear`; hover widens fade (`--sb-fade:34px; --sb-fade-len:26px`), suppressed when `.has-badge:hover`. Reduced-motion disables marquee (799–804).
- `.unread-dot` 7×7 accent (757–762). `.act .ha` absolute right, opacity/visibility transition `var(--duration-fast)`; hidden while `.ts`/`.st`/`.ui-badge` visible (swap on hover) (896–959).
- Inline PR pill `.pr` (841–875): hairline border, `radius-sm`, `--text-2xs`; `--open` success, `--merged` done(purple).
- Rename: `.rename-wrap` accent border, `--radius-xs`; `.gen-dots i` animation `gen-title-dot 0.9s var(--ease-out) infinite` (delays .15/.3, 1008–1019).

### 5.4 `PinnedSessionList.vue` (923)
**Props** (39–50): `sessions, entries?, pinnedWorkspaceIds?, workspaceRowCount?, activeId, pendingBySession, unreadBySession, stateTag?, flashSessionId?, flashWorkspaceId?`.
**Emits** (52–65): `selectSession, renameSession, generateSessionTitle, archiveSession, deleteSession, forkSession, exportSession, pinSession, reloadSession, dropPin, dropPinWorkspace, reorderPinned`.
**Slots**: `workspaces` (fallback when no entries), `workspace` (renders a `pin-workspace` wrapper — SessionListPanel passes `WorkspaceGroup`).
**State**: `collapsed` (`loadPinnedCollapsed`), `displayMode` (`loadPinnedSessionDisplayMode`, `compact`|`workspace` → `showPinnedWorkspace`), resize height via `useResizable` + `measureSessionList` + `pinnedRows*` helpers.
**Header** (553–580): `SidebarSectionHeader :title=t('sidebar.pinned')` + `IconButton.pinned-options` (`view-switch`, `@click.stop=toggleOptionsMenu`).
**Body** (581–668): `.pinned-fold[.collapsed]` (grid-rows fold animation) > `.pinned-fold-inner` > `.pinned-rows-wrap[.scrolled,.more-below]` with `.pinned-seam--top/--bottom` + overlay thumb `.pinned-thumb[.visible]`; `.pinned-rows` renders entries: `pin-workspace[data-ws-id][data-pin-key]` (droppable) or `pin-row[data-pin-key][draggable]` wrapping `SessionRow compact-pinned`.
**Resize handle** (669–685): `.pinned-resize[dragging]` role separator, `aria-valuenow/min/max`, pointerdown + ArrowUp/Down keydown (step 16 / 48 shift, 363–379).
**Menu** (686–721): `.pinned-menu` teleported, label `pinnedSessionsGroup` ("Pinned sessions"), radio items `pinnedDisplayCompact` ("Compact", `list`) / `pinnedDisplayWorkspace` ("Show project", `folder-closed`), each with check.
**Styles** (725–921): `.pinned-fold` grid fold (`grid-template-rows:minmax(0,1fr)` ↔ `minmax(0,0fr)`) `transition grid-template-rows/opacity var(--duration-base) var(--ease-out)` + delayed `visibility`; `.pinned-rows{max-height:40vh; overflow-y:auto; padding:0 var(--sb-inset)}`; `.pinned-seam` `--p-sidebar-seam-h`, `transition opacity var(--duration-slow)`; `.pinned-resize` height `--space-1`, bar `--space-05`, hover `--color-selected`, dragging `--color-line-strong`; `.pin-row.dragging{opacity:.45}`; drop indicators inset accent 2px; `.pinned.drop-active{box-shadow:inset 0 0 0 1px var(--color-accent)}`; `.se-locate-flash` accent-soft flash.

### 5.5 `WorkspaceGroup.vue` (482)
**Props** (13–30): `group, activeWorkspaceId, activeId, renamingId, renameValue, renameInputRef, pendingBySession, unreadBySession, wsMenuOpenId, sortable?, isCollapsed, visibleLimit, flashSessionId?, stateTag?, workspaceHoverEnabled?, inPinnedSection?`.
**Emits** (32–54): see file — includes `groupClick, groupContextmenu, toggleWsMenu, createInWorkspace, selectSession, renameSession, generateSessionTitle, archiveSession, deleteSession, forkSession, reloadSession, exportSession, pinSession, dropPinnedSession, expand, collapse, confirmRename, cancelRename, updateRenameValue, workspaceHoverStart, workspaceHoverEnd`.
**Markup** (146–288):
- `.group` classes `dragging`, `pinned-drag-active`, `pinned-drop-hover`, `pinned-drop-blocked`; dragover/drop/dragleave for pinned-return.
- `.gh` header classes `on, collapsed, menu-open, host-unavailable`; `:draggable`; click `groupClick`, mouseenter/leave hover, contextmenu, dragstart/dragend. Contains `.gh-top`: folder icon (`WorkspaceIcon`/`folder-closed`/`folder`), `.gh-name` (Tooltip when hover disabled) or inline `.gh-rename` input, `.gh-actions` (`.gh-more` dots → `toggleWsMenu`; `.gh-add` chat-new → `createInWorkspace`).
- `.group-sessions[.collapsed]` (`:inert`): `SessionRow` per `visibleSessions` (with `data-session-id` and `.se-locate-flash`), show-more/less row, `.group-empty`.
**Styles** (290–482): `.group.dragging{opacity:.45}`; pinned-drag/hover insets accent 1/2px; `.group-sessions` height fold `transition:height var(--duration-base)`; `.gh` `padding:8px calc(var(--sb-pad-x)−var(--sb-inset))`, `cursor:grab`/`:active grabbing`, hover wash, `.on` selected; `.gh-name` masked fade widening to `--sb-fade:64px` on hover/focus/menu-open; `.gh-actions` absolute right, `opacity:0` → 1 on hover/focus/`.open`; `.gh-more.open{color:var(--color-text); background:var(--color-line)}`; `.show-more` rows; `.gh-rename` accent border.

### 5.6 `WorkspaceDirectory.vue` (210)
Props (12–15): `wsMenuOpenId, workspaceHoverEnabled?`. Emits (17–23): `createInWorkspace, openMenu, toggleMenu, workspaceHoverStart, workspaceHoverEnd`.
Markup (61–108): `div.ws-dir[.on,.host-unavailable]` per group; click → `createInWorkspace`; hover → start/end; contextmenu → `openMenu`. `.ws-dir-row` has `WorkspaceIcon`, name or `.ws-dir-rename` input, `.ws-dir-act` with `.gh-more` dots. `.ws-dir-sub` shows `workspace.root`. Empty state `workspace.noWorkspace`.
Styles (111–209): rows `padding:8px calc(--sb-pad-x − --sb-inset)`, hover/selected washes, `.ws-dir-act` hover-in, masked names, rename input accent-bordered. Uses shared `useWorkspaceRename`.

### 5.7 `WorkspaceHoverCard.vue` (139)
Prop `workspace`, `canOpen=false`. Emit `openDirectory:[path]`.
Markup (32–67): `.workspace-hover-card[data-workspace-hover-card][role=dialog]`; `.whc-head` title; `.whc-directories`. Remote → host block (`.whc-host` with `WorkspaceIcon`, host name/state/failure) + static directory rows; local → `button.whc-directory` per directory (click `openDirectory`, disabled when `!canOpen`).
Styles (70–138): fixed `width:max-content`, `z-index:var(--z-dropdown)`, `--radius-lg`, `background:var(--color-menu-bg)`, `box-shadow:var(--shadow-menu)`, `backdrop-filter:var(--p-menu-backdrop)`; rows `min-height:26px`, hover accent.
**Positioning/open** `useWorkspaceHoverCard.ts`: `OPEN_DELAY_MS=500`, `CLOSE_DELAY_MS=140`, `CARD_WIDTH=460`; card placed at `right+12` clamped, height `104 + extraDirs*36 + 36`. `workspaceHoverEnabled` gates it; `onWorkspaceHoverStart` passed from panel (130–138).

### 5.8 `WorkspaceMenu.vue` (143)
Props `canEdit=false`. Emits: `pin, copyPath, rename, edit, remove, update:openId`.
Items (92–115): Pin/Unpin (`pin`/`unpin`), Copy path (`copy`), Rename (`pencil`, if `canRenameTarget`), Edit (`sliders`, if `canEditTarget`), Configure SSH (`server`, if remote), Remove project (`close`, `danger`).
Positioned via `useAnchoredMenu` (`toggle`/`openContext`); `report()` emits `update:openId`. `.workspace-menu{position:fixed; z-index:var(--z-dropdown)}` + `menu-pop` transition.

### 5.9 `RcDeviceSwitcher.vue` (387)
Only rendered when `isRcLocation(window.location)` (`rcMode`). Props: none. Emits: none (navigates via `window.location.assign`).
Markup (147–224): `.rc-dev[.rc-dev--mobile]` > `button.rc-dev-trigger` (device-desktop icon, `.rc-dev-name` current label, chevron) + teleported `Menu.rc-dev-menu` (`:disabled=isMobile` teleport). Menu content: loading Spinner / failed text / online group (caption `rcConnectable`, `MenuItem` per device with `StatusDot ok` + `rcOnline` + check) / offline group (caption `rcUnavailable`, `.rc-dev-offline` rows with `StatusDot` + `rcOffline`).
Behaviour: `loadDevices` (35–54) with generation guard; `toggleMenu` (78–95) attaches doc mousedown/keydown + resize, observes trigger for reposition; `positionMenu` (97–128) flips above when needed. Styles (226–386): trigger hairline-bordered `--radius-md`, mobile 44px min; menu max-height `calc(100vh−16px)`; `.rc-dev-caption` uses `--menu-item-padding-inline`.

### 5.10 `SessionEmojiPicker.vue` (223)
Props `current?=null`, `removable=true`. Emit `pick:[emoji|null, method?]`. `RANDOM_POOL` of 32 emoji (26–31); `EMOJI_GROUPS`/`EMOJI_ENTRIES`/`searchEmojis`/`pushRecentEmoji` from app-core. Recent emoji persisted to `localStorage['kimi-web.recent-emojis']` (47–66).
Markup (93–166): `Menu.emoji-picker[role=dialog]` > `.ep-search` (search input, focus on mount) → `.ep-scroll` (search results grid / recents + grouped grids) → separator + `removeEmoji` (`close`, disabled unless removable) + `randomEmoji` (`sparkles`).
Styles (168–223): `--ep-cell:26px`, grids `repeat(8,var(--ep-cell))`, `.ep-e` hover wash, `.ep-e.sel{background:var(--color-accent-soft)}`, `.ep-scroll{max-height:calc(var(--ep-cell)*10 + var(--space-1))}`.

### 5.11 `WorkspaceIcon.vue` (62)
Props `hostId?, size?, status='all'`. `state = hostsStore().displayState(hostId)`. Renders `Icon folder-closed` when local, else `.ws-icon--{state}` with `server` icon + `StatusDot` (error/ok/running/idle). Styles: disabled/missing `opacity:.55`; dot absolute bottom-right 6×6 halo.

### 5.12 Drag composables (`composables/useSessionDrag.ts`)
Module-level refs shared across components: `pinnedDragSession, pinnedEntryDragKey, pinnedEntryDragOver, workspaceDragId, workspaceDragOver` (17–21). MIME constants `SESSION_ROW_DRAG_MIME`, `WORKSPACE_DRAG_MIME`. `startSessionRowDrag` (38–43), `startPinnedRowDrag` (45–51), `startWorkspaceDrag` (59–65), `endPinnedRowDrag/endWorkspaceDrag` (53–71). `dropPositionOf` (144–147) uses vertical midpoint. `usePinnedReturnTarget` (109–142), `usePinnedListDrag` (149–298; supports reorder within pinned, dropping an unpinned workspace/session into pinned, container drop targeting first/last entry), `useWorkspaceReorder` (300–334; only when sort mode `manual` and target unpinned).

---

## 6. UserMenu, UpdateIndicator, DebugMenu, ServerAuthDialog, ForcedUpgradeDialog

### 6.1 `UserMenu.vue` (635)
**Emits**: `login`, `openSettings`.
**Trigger** (297–317): `button.user-menu-trigger` — signed-in: `.user-menu-avatar` (img or user icon), `.user-menu-name` (nickname or `sidebar.defaultUserName` "Kimi User"), `Badge neutral` accountLevel; signed-out: user icon + `sidebar.notSignedIn` ("Not signed in"). Styles (458–518): full-width `radius-sm`, hover/`[aria-expanded=true]` wash; macOS `border-bottom-left-radius:var(--radius-window-chip)`.
**Menu** (320–399), teleported, `Menu.user-menu` (`--z-dropdown`), positioned above/below trigger (115–141), watched by ResizeObserver `syncMenuBox` (143–153). Items:
- signed-in: Usage row (`histogram`, chevron-right; opens `usage` submenu) shown when `membership!=='free'`; Upgrade (`music`, external-link) shown when `showUpgrade` (`membership==='free' || shouldShowUpgrade(userLevel)`); separator.
- Appearance row (theme icon, `.user-menu-row-value` = `theme.{light|dark|system}` labels "Moon bright"/"Moon dark"/"System").
- Language row (`translate`, current locale label).
- Settings row (`settings` + Kbd `openSettings`) → `openSettings`.
- signed-in & !rcMode: separator + Sign out (`log-out`, confirm `sidebar.logoutConfirmTitle/Message`, danger).
- signed-out: separator + Sign in (`log-in`, `.user-menu-login-label` accent).
**Submenus** (403–454), sibling teleport `Menu.user-submenu`; hover/focus with 250 ms close delay (`scheduleSubmenuClose`/`cancelSubmenuClose`, 196–209), `positionSubmenu` uses `resolveSubmenuPlacement` (211–233). `usage` submenu: Spinner / error + Retry / empty / rows (label `formatQuotaLabel`, value `settings.planUsage.usedPct`, hint `formatResetAt`). `theme` submenu: 3 `MenuItem` with check. `language` submenu: `availableLocales` with check.
**State**: `signedIn` from `client.managedProviderStatus`, `userInfo`, `membership`, avatar error fallback (40–47), `colorScheme`/`themeLabel`/`themeIcon`, `currentLanguageLabel`. Tracks `settings_changed{theme|language, source_panel:'user_menu'}` (60–74).
Styles (520–613): `.user-menu` fixed max-height `calc(100vh−16px)`; `menu-pop` pop transition; usage layout grid `auto 1fr`, tabular values.

### 6.2 `UpdateIndicator.vue` (362)
`useUpdateStatus()` + `useCanaryChannel()`. `visible` gates pill. `pillText` by state: available→`sidebar.update` ("Upgrade"), downloading→`{percent}%`, downloaded→`sidebar.updateDone` ("Restart"), error→`sidebar.updateFailed` ("Download failed"). `shortPillText` "Restart" for downloaded. `dialogTitle`, `metaText` (release date + current version), `changelogText` (zh/en by locale), `icon` (`download`/`alert-triangle`).
Markup (142–193): `.upd[.upd--canary][data-state]` → `Tooltip`+`button.upd-pill` (`upd-pill-icon` + full/short text spans) → `Dialog :open` size lg with `.upd-meta`, `.upd-notes` (Markdown changelog), `.upd-message`; `#foot` actions per state: available (Skip/Download & Update), downloading (Background/disabled % button), downloaded (Later/Restart Now), error (Retry danger); `Checkbox.upd-auto` (`update.canToggleAutoDownload`, `update.setAutoDownload(...,'update_prompt')`).
Tracking: `update_prompt_shown` once per version (115–122), `update_prompt_action` {skip|download|restart|retry} (111–113).
Styles (195–361): entrance `animation: upd-in var(--duration-base) var(--ease-out)` (keyframes 202–207 opacity+scale .85); `.upd-pill` warning bg, pill radius, hover `filter:brightness(1.1)`; container queries on `sidebar-header` collapse full→short→icon-only at 250/230/210/190px.

### 6.3 `DebugMenu.vue` (266)
Rendered only `v-if=canary.enabled.value`. `buildInfo` from `__KIMI_CLIENT_VERSION__`, `__KIMI_COMMIT_SHA__`, `__KIMI_BUILD_TIME__`; `commitUrl` GitHub. `branchLabel` from `__KIMI_BRANCH__`.
Markup (143–170): `.dbg` > `button.dbg-pill` (Spinner when checking else `flask` icon + `.dbg-pill-text` branch label) → teleported `Menu.dbg-menu` (`--z-modal-dropdown`): `.dbg-build` button (version lines, click opens commit), separator, `onCheck` (`download`, `settings.canaryUpdate`), `onImportStable` (`download`, when `canary.isRealCanaryBuild`).
`onCheck` (40–62) shows result dialogs for latest/unsupported/error; `onImportStable` (64–91) confirms then `canary.importStableSettings()`.
Styles (172–266): entrance `animation: dbg-in var(--duration-base) var(--ease-out)` (keyframes 179–184); `.dbg-pill` accent bg; container query on `sidebar-header` (max-width 300px) hides text; `.dbg-menu{position:fixed; z-index:var(--z-modal-dropdown)}`; `.dbg-build` rows with `--menu-item-padding-*` tokens.

### 6.4 `ServerAuthDialog.vue` (84)
Modal gate when `showServerAuth`. `Dialog :open=true :hide-close :close-on-overlay=false :close-on-esc=false`, title `serverAuth.title`. Body: `i18n-t serverAuth.hint` with `<code>KIMI_CODE_PASSWORD</code>`; `Input type=password autocomplete=current-password` (focus on mount); Enter submits. Foot: `Button variant=primary` disabled unless credential+!submitting, loading state; `submit()` (17–27) calls `setCredential`, `kimiDesktop.updateServerCredential`, then `window.location.reload()`. Styles: hint paragraph + code chip.

### 6.5 `ForcedUpgradeDialog.vue` (143)
Driven by `createForcedUpgradeController` (`lib/forcedUpgrade.ts`) with `useUpdateStatus`. Phases: `prompt|checking|downloading|downloaded|installing|error`. `Dialog :open=visible :close-on-overlay=false :close-on-esc=false hide-close :size=phase==='prompt'?'md':'lg'`. Body text per phase (i18n `sidebar.forcedUpgrade*`), `.forced-upgrade__notes` Markdown changelog. Foot: prompt/error → Skip (countdown `forcedUpgradeSkipIn`) + Download/Retry; downloaded → Restart Now; else disabled status button (`forcedUpgradeChecking`/`{percent}%`/`forcedUpgradeInstalling`). Emits `update:visible`.

---

## 7. Mobile (`MobileTopBar.vue`, `MobileSwitcherSheet.vue`, `MobileSettingsSheet.vue`, `BottomSheet.vue`)

Breakpoint: `MOBILE_MAX_WIDTH=640` (`useIsMobile.ts:4`), query `(max-width:640px)`. Matching `@media (max-width:640px)` in style.css sets `--content-font-size`.

### 7.1 `MobileTopBar.vue` (153)
Props `workspace:WorkspaceView|null, sessionTitle?='', status?='idle'`. Emits `openSwitcher`, `openSettings`.
Markup (27–59): `.topbar` > `button.tb-main` (`@click=openSwitcher`) with `.st` status cluster (approval Badge warning / question Badge info / Spinner running / aborted Badge danger / `.unread-dot`) + `.tb-line` (`wsName` `.dir[.solo]`, `/`, `.tt` session title, chevron-down) + `IconButton lg` (sliders, `openSettings`).
Styles (62–153): `.topbar` height `calc(50px + var(--safe-top))`, safe-area padding, `border-bottom:0.5px solid var(--color-line)`, `background:var(--color-topbar-bg-frost)`, `backdrop-filter:var(--p-topbar-backdrop)`. `.tb-main:active{opacity:.55}`. `.tb-line` size `max(16px,var(--ui-font-size-xl))`. `.unread-dot` 7×7 accent.

### 7.2 `BottomSheet.vue` (163)
Props `modelValue, title='', closeOnEsc=true`. Emits `update:modelValue`, `close`. Increments app-ui `openSheetCount` while open (watch 31–41). Escape closes (27–29, gated by parent for mobile settings).
Markup (49–68): `Transition name="sheet"` > `.sheet-root` (fixed inset 0, `--z-overlay`, flex end) > `.sheet-scrim` (rgba(13,17,23,.45)) + `.sheet-panel[role=dialog]` with `.sheet-grab` (drag handle bar via `::after` 38×5), `.sheet-head`/`.sheet-title`, `.sheet-body` (scroll).
Styles (71–162): panel `--radius-xl` top corners, `--shadow-xl`, `max-height:calc(var(--app-height,100dvh)*.86)`; `sheet` transition `opacity var(--duration-slow) var(--ease-out)` + panel `transform ... translateY(102%)` slide.

### 7.3 `MobileSwitcherSheet.vue` (612)
Props `modelValue, groups, flatSessions, pinnedSessions, flatHasMore, flatLoadingMore, activeWorkspaceId, activeId, attentionBySession, attentionByWorkspace`. Emits `update:modelValue, select, create, createInWorkspace, addWorkspace, rename, archive, delete, deleteWorkspace, loadMore, ensureFlatSessions, loadMoreFlatSessions`.
State: `viewMode` (`flat`|`grouped`, `loadMobileSwitcherViewMode`), `flatRows` (merged+dorted by updatedAt DESC), `sortedGroups` (by latest session), `collapsedIds`, `visibleLimits`, `menuFor`, `wsMenuFor`.
Markup (215–386): `BottomSheet` > `RcDeviceSwitcher` (220) → `.actions` (New Session `newrow` accent, New Project `newrow secondary`) → `.view-tabs` (`SegmentedControl viewFlat/viewGrouped`) → grouped (`mgroup` with `mgh` header: folder icon, name, path, attention, more/add; sessions `.srow[.cur]` with `.t[.run,.aborted]`, `.att`, `.time`, `.kb` dots; inline `Menu.kmenu` per row Rename/Archive/Delete, `Menu wsmenu` Copy path/Delete) → flat (`.srow.srow-flat` with `.srow-main` title + `.srow-sub` workspace). Rename uses `window.prompt` (186). Show-more/less rows.
Styles (388–612): `.newrow` min-height 44 px accent; `.mgh`/`.srow` min-height 44 px, hover `--color-hover`, active `--color-surface-sunken`, `.cur` accent-soft + inset accent-bd ring; `.t.run::before` pulsing dot (`mRunPulse 1.4s ease-in-out infinite`), `.t.aborted::before` danger dot; `.att` warning pill mono; `.kmenu` absolute right 12px top 44px; safe-area aware paddings.

### 7.4 `MobileSettingsSheet.vue` (758)
Props (42–75): `modelValue, initialTab?, highlightKey?, status, thinking?, planMode?, goalMode?, goalActive?, swarmMode?, towerMode?, towerEnabled?, colorScheme='system', fontScale='medium', managedProviderStatus?, managedUserInfo?, serverVersion?, models?`. Emits (143–157): `update:modelValue, pickModel, setThinking, togglePlan, toggleGoal, focusGoal, toggleSwarm, toggleTower, setPermission, setColorScheme, setFontScale, login, logout`.
Views: `main` | `providers` | font subpage (`useSettingsSubpage`). `highlightKey` scroll-into-view + 2200 ms flash (`srow-highlighted`, 99–141).
Markup (264–520): `BottomSheet` (title `mobile.settingsTitle`); providers view: back row + `ProvidersPanel`; main: **groupSession** card — Model row (chev) → `pickModel`; Thinking SegmentedControl (effort segments) or `.srow-val`; Plan/Goal/Swarm/Tower toggle rows (`role=switch`, `.toggle`); Permission cycle row; Context read-only with `.ctx-meter`; `cache-note`; **groupApp** card — Appearance SegmentedControl (light/dark/system), Language `LanguageSwitcher`, `BrowserTabTitleSetting` (web), UI font size SegmentedControl, `FontSettingsRow` × {ui,transcript,code,terminal}, Running-send-mode SegmentedControl (`steer`/`queue`, `settings.runningSendMode`), toggle rows (paste-image-auto-mention, turn folding, activity-run folding, auto session title), server version row; **groupAccount** card — profile row (avatar, name, level Badge), Sign out / Sign in; `PlanUsageCard` when signed-in & open.
Handlers: `onToggleGoal`/`onTogglePlan` mutual-exclusion (181–192), `cyclePermission` (237–241, `PERM_MODES=['manual','yolo','auto']`), `setThinkingSegment` (233–235), `toggleAutoSessionTitle` (258–261).
Styles (522–757): `.group-title`; `.card` surface `--radius-xl` with each `.srow` first/last rounded, hairline separators; `.srow` min-height 52px, hover/active washes; `.srow-highlighted` accent-soft + inset ring + `animation: mobile-settings-row-highlight var(--duration-flash) var(--ease-out)` (keyframes 564–573); `.toggle` 44×26 pill with knob `transition:left .18s`/`background .18s` (661–685); `.ctx-meter` 96×5 accent bar; `.acct-avatar` 40px circle; `.chev`/`.srow-chevron`.

---

## 8. `SearchSessionsDialog.vue` (501)

Props `sessions, workspaces, activeId`. Emits `select:[id]`, `selectWorkspace:[id]`, `close`.
Caps: `RESULT_CAP=200`, `EMPTY_QUERY_WORKSPACE_CAP=3`, `WORKSPACE_RESULT_CAP=50` (50–52).
`items` computed (54–96): with empty query → first 3 workspaces (no highlight); else matching workspaces (name/shortPath) then sessions (title/lastPrompt/workspaceName), capped; inserts `section` heads (`sidebar.workspaces` "Projects" / `sidebar.sessionsHeader` "sessions") on the first item of each non-empty group.
Markup (171–282): `Dialog` size lg `height="fixed" :padded=false :initial-focus=focusInput`, title `sidebar.searchPlaceholder`; `.sd-body` > `.sd-search` (`Input` + `.search-clear[.is-on]` close button) + `.sd-list[role=listbox]` (rows: workspace `.sd-row-ws` with folder icon + `v-html=highlightHtml(name[,inName?query])`/`shortPath`; session `.sd-row[.on,.active]` with `.sd-line1` title(`v-html highlightHtml`)+`.sd-time`, `.sd-line2` workspace + `·` + snippet) + `.sd-empty` `EmptyState`; footer `.sd-foot` with Kbd hints (`arrowup/down`, `enter`, `escape` → `searchHintSelect/Open/Close`).
Keyboard `onKeydown` (149–164): IME-guarded (composition → only stop Escape propagation); ArrowDown/Up → `move(±1)`; Enter → `openSelected()`. `move` clamps + `scrollSelectedIntoView` (110–119). `@mousemove` sets `selectedIndex`.
Highlight CSS (460–475): `mark` inside `.sd-title`/`.sd-ws-name` → `background:var(--color-accent-soft); font-weight:var(--weight-semibold)`, `.sd-line2`/`.sd-ws-path` marks → weight `--weight-medium`. `.search-clear` transitions opacity/visibility/background/color `var(--duration-fast)`; reduced-motion disables (318–320). `.sd-row.on{background:var(--color-selected)}`, `.sd-row.active .sd-title{color:var(--color-accent-hover)}`.

---

## 9. Loose ends / gotchas for a faithful rebuild

- Sidebar width state (`useSidebarLayout.ts`): `SIDEBAR_DEFAULT=270`, `SIDEBAR_MIN=220`, `SIDEBAR_MAX=480`, `CONVERSATION_MIN=320`; persisted `sidebarWidth` + `sidebarCollapsed`; `sidebarMax` reserves conversation (+ preview when open). Resize via `ResizeHandle` (4px hit target, `margin:0 -2px`, `--z-dropdown`, arrow keys step `--resize-handle-step:16px` / `--resize-handle-step-lg:48px`; bar hover `--color-selected`, dragging `--color-line-strong`).
- `SESSIONS_EXPAND_BATCH=5` (`stores/sessionList.ts:31`); `FLAT_SESSIONS_PAGE_SIZE=50`.
- Row density: `.se` padding `8px`, `.sub` margin-top `--space-1`; sidebar list padding `0 --sb-inset --space-3`.
- Every "menu" uses the same `menu-pop` transition and `Menu` (min-width 180px, `--menu-pad:3.5px`, `--radius-lg`, `--color-menu-bg` glass), `MenuItem` md padding `5px 9px`, lg `min-height:44px; padding:12px 14px`; checkmarks are `Icon check` inside `.anchored-menu-check{margin-left:auto}`.
- Focus ring everywhere: `box-shadow:var(--p-focus-ring)`.
- All hover washes are `--color-hover` (fills.f1 ; 3% black); selection is `--color-selected` (fills.f2 ; 5%) — deliberately non-accent.
- Badge variants used: `info` (question), `warning` (approval), `danger` (aborted/delete), `neutral` (account level). Badge sm = height 18px, padding `0 7px`, font 11px.
- `Kbd` geometry: `--kbd-min-width:18px`, `--kbd-height:18px`, `--kbd-padding-x:5px`, `--kbd-font-size:12px`; in `btn-new-chat`/`search` kbd is `margin-left:auto` and hidden until hover/focus.
- Seam (`--p-sidebar-seam-h:13px`) is a 3-layer gradient, identical formula in `.side-footer::before`, `.sessions-head::after`, `.pinned-seam`.
- Entrance animations are subtle and short: `sidebar-toggle-btn-in 0.18s ease-out 0.12s backwards`, `upd-in`/`dbg-in` `var(--duration-base)`, sidebars slide via width `.28s cubic-bezier(.4,0,.2,1)`.
- Icons come from `@moonshot-ai/app-ui` `Icon`/`iconSvg` (`lib/icons.ts` Remix registry, `.kw-icon` primitive, style.css:200–210).
- App shell layering matches the token ladder exactly; custom titlebar (`--z-sticky`) sits above sidebar but below menus/overlays; `DebugMenu` is intentionally `--z-modal-dropdown` (500) to float above dialogs.

---

## 10. Exact i18n labels referenced (en)

`sidebar.ts`: `newChat`="New Session", `newWorkspace`="New Project", `search`="Search", `searchPlaceholder`="Search sessions and projects", `tabOpen`="Open", `tabDone`="Done", `tabWorkspaces`="Projects", `workspaces`="Projects", `sessionsHeader`="sessions", `pinned`="Pinned", `collapseSidebar`/`expandSidebar`, `collapseAll`/`expandAll`, `viewSwitcher`="List options", `viewFlat`="Flat list", `viewGrouped`="Group by project", `sortManual`/`sortRecent`, `sessionAdmin`="Manage Sessions", `dropToAddWorkspace`="Drop to add project", `setEmoji`="Set Emoji...", `pin`/`unpin`, `rename`, `genTitle`="Gen Title", `fork`="Fork session", `reload`, `export`, `archive`, `reopen`, `markDone`="Mark as done", `markRead`/`markUnread`, `copySessionId`, `delete`, `removeWorkspace`, `signIn`/`signOut`, `notSignedIn`="Not signed in", `defaultUserName`="Kimi User", `upgradeMembership`="Upgrade membership", `language`, `update`="Upgrade", `updateDone`="Restart", `updateFailed`="Download failed", `updateDownloadNow`="Download & Update", `updateSkip`="Skip This Version", `updateRestartNow`="Restart Now", `serverAuth.*`, `rcSelectDevice`/`rcConnectable`/`rcUnavailable`/`rcOnline`/`rcOffline`, `searchHintSelect/Open/Close`.
`app.ts`: `menuFile`="File", `menuEdit`="Edit", `menuView`="View", `menuHelp`="Help", `applicationMenu`="Application menu".
`theme.ts`: `colorSchemeLabel`="Appearance", `light`="Moon bright", `dark`="Moon dark", `system`="System".
`mobile.ts`: `openSwitcher`="Switch session / project", `openSettings`="Session settings", `settingsTitle`="Settings", `groupSession`="Current session", `groupApp`="App preferences", `groupAccount`="Account", `viewFlat`="Flat", `viewGrouped`="By project", `sheetLabel`="Sheet", `closeSheet`="Close".
`workspace.ts`: `awaitingAnswer`="Answer", `awaitingPermission`="Approve", `aborted`="Failed", `newInGroup`="New session in this project", `noWorkspace`="No project", `hostState.*`.
`settings.ts`: `title`, `planUsage.title/usedPct/retry/empty`, `runningSendMode*`, `turnFolding*`, `activityRunFolding*`, `autoSessionTitle*`, `uiFontSize*`, `serverVersion`, `signedIn`, `canaryUpdate`/`canaryImportStable*`.
