# 08 — Design tokens, animations, icons, typography, i18n, theming assets

Source-level reconstruction reference for the Kimi Code web/desktop renderer.
All paths are relative to the repo root `/mnt/sda3/work/projects.old/cli/kimi-code/`.
`file:line` citations are to the state studied. This document is derived ONLY from
`.vue/.ts/.css/.html/.json/.svg` sources (no `.md` was read).

Package aliases used below:

| Alias | Real path |
|---|---|
| `@moonshot-ai/app-ui` | `packages/app-ui` |
| `@moonshot-ai/app-client` | `packages/app-client` |
| `@moonshot-ai/app-core` | `packages/app-core` |
| `@moonshot-ai/app-components` | `packages/app-components` |
| `@moonshot-ai/app-i18n` | `packages/app-i18n` |
| `@moonshot-ai/app-composer` | `packages/app-composer` |
| `@moonshot-ai/app-markdown` | `packages/app-markdown` |
| desktop renderer | `apps/desktop/src/renderer` |

---

## 1. FULL TOKEN INVENTORY

### 1.1 Files and sizes

| File | Lines | Role |
|---|---|---|
| `packages/app-ui/src/style.css` | 1799 | Master token layer + global component CSS |
| `packages/app-ui/src/markdown-tokens.css` | 169 | Markdown/prose tokens (`--markdown-*`) + 4 `@property` decls |
| `apps/desktop/src/renderer/style.css` | 635 | Reset + fonts + logo-glyph animations + platform/safe-area tokens |

`apps/desktop/src/renderer/style.css:1` imports `@moonshot-ai/app-ui/style.css`, so the
app-ui layer is the base; the desktop file is an overlay.

Total unique custom-property names declared in `style.css`: **398**.

### 1.2 Theming mechanism (exact)

Root cascade, in order:

1. **`:root`** — light defaults + global `color-scheme: light dark` (`style.css:3-58`, `57`).
2. **`html[data-color-scheme="light"] { color-scheme: light; }`** (`style.css:63-65`).
3. **`html[data-color-scheme="system"] { color-scheme: light dark; }`** (`style.css:66-68`).
4. **`html[data-color-scheme="dark"] { color-scheme: dark; …dark values… }`** (`style.css:71-91`, v2 dark at `792-891`).
5. **`@media (prefers-color-scheme: dark) { html[data-color-scheme="system"] { …dark values… } }`** (`style.css:93-114`, v2 at `895-987`).

So **three** attribute states are possible on `<html>`: `data-color-scheme="light" | "dark" | "system"`.
`system` is the only value that defers to the OS media query. Dark values are duplicated
verbatim between the explicit `[data-color-scheme="dark"]` block and the
`@media (prefers-color-scheme: dark) [data-color-scheme="system"]` block.

Attribute writers:

- `packages/app-core/src/composables/useAppearance.ts:44-56` `applyColorScheme()` sets
  `document.documentElement.dataset.colorScheme = c` and rewrites every
  `meta[name="theme-color"]` content (pinned `#ffffff`/`#121212`, else per-`media`).
  Persisted under key `kimi-web.color-scheme` (`:12`), default `system` (`:39`).
- `apps/desktop/src/renderer/main.ts:118-131` mirrors the resolved scheme to the native
  shell via `kimiDesktop.setTheme()` by observing `data-color-scheme`.

**Font scale** — `data-font-scale` on `<html>`, four levels:

- `html[data-font-scale="small"]` → `--base-font: 12px` (`style.css:766`)
- `html[data-font-scale="medium"]` → `--base-font: 14px` (`style.css:765`, and `:root` doubles as fallback `:764`)
- `html[data-font-scale="large"]` → `--base-font: 16px` (`style.css:767`)
- `html[data-font-scale="xlarge"]` → `--base-font: 18px` (`style.css:768`)

`--base-font` drives the whole type ramp through `--ui-shift: calc(var(--base-font,14px) - 14px)` (`style.css:601`).
The Markdown scale is separate: `html[data-font-scale=...] { --markdown-font-scale: … }`
in `markdown-tokens.css:166-169` (`small = 12/14`, `medium = 1`, `large = 16/14`, `xlarge = 18/14`).
Persisted under `kimi-web.font-scale`, with a legacy `kimi-web.ui-font-size` px→step migration
(`useAppearance.ts:69-80`, `boot.js`).

**Low-DPI hairline** — `@media (max-resolution: 1.1dppx) { :root { --p-hairline: 1px; } }`
(`style.css:758-760`). On such displays body text is darkened for legibility
(`style.css:1014-1032`: light `--color-text .95 / muted .68 / faint .53`; dark `.9/.64/.5`).

**`data-menu-open`** — set on `<html>` by `apps/desktop/src/renderer/composables/useMenuDragRegions.ts:6-8`
(watches `anyMenuOpen`); used only to force `-webkit-app-region: no-drag` on the whole
tree while a menu is open (`apps/desktop/src/renderer/style.css:630-635`).

**Platform classes** — set on `<html>` in `main.ts`:
`macos-desktop` (`:107`), `windows-desktop` (`:111`), `custom-titlebar` (`:113`).
`macos-desktop` + a `vibrancy` class (settings switch) makes the root chain transparent so the
native `NSVisualEffectView` reads through; the sidebar gets `--color-sidebar-tint`
(`style.css:989-1012`, desktop `style.css:251-269`). Browser see-through uses
`html.browser-see-through` with a mask cutout (`desktop style.css:266-282`).

**`color-scheme` property** — declared `light dark` on `:root` (`style.css:57`), pinned to
`light`/`dark` per explicit attribute (`:63-68`, `:71-72`). Drives UA-rendered scrollbars/form
controls. `<meta name="color-scheme" content="light dark">` + two theme-color metas in
`apps/desktop/src/renderer/index.html:7-9`.

**Context roles** — `[data-context-role="…"]` sets a local `--context-color`
(`style.css:1002-1009`): `system`→text-muted, `definition`→context-definition, `user`→info,
`reminder`→context-reminder, `skill`→context-skill, `assistant`→context-assistant,
`tool`→orange, `compaction`→context-compaction.

### 1.3 Legacy aliases (`:root`, style.css:4-56)

| Token | Value | Line |
|---|---|---|
| `--dim` | `var(--color-text-muted)` | 4 |
| `--muted` | `var(--color-text-faint)` | 5 |
| `--faint` | `var(--color-text-quaternary)` | 6 |
| `--line` | `var(--color-line)` | 10 |
| `--line2` | `var(--color-subtle)` | 11 |
| `--canvas` | `#f9fbfc` / dark `#161717` | 12 / 88 |
| `--sh` | `0 1px 3px rgba(28,40,66,.05), 0 6px 18px rgba(28,40,66,.06)` / dark `0 1px 3px rgba(0,0,0,.35), 0 6px 18px rgba(0,0,0,.4)` | 13 / 89 |
| `--shc` | `0 1px 2px rgba(28,40,66,.05)` / dark `0 1px 2px rgba(0,0,0,.35)` | 14 / 90 |
| `--panel` | `#f5f5f5` / dark `#1f1f1f` | 15 / 73 |
| `--panel2` | `rgba(0,0,0,.05)` / dark `#121212` | 16 / 74 |
| `--bg` | `#ffffff` / dark `#121212` | 17 / 75 |
| `--blue` | `#1783ff` / dark `#1a88ff` | 21 / 76 |
| `--blue2` | `#167ff7` / dark `#258eff` | 22 / 77 |
| `--soft` | `#e8f3ff` / dark `rgba(26,136,255,.1)` | 23 / 78 |
| `--bd` | `rgba(23,131,255,.25)` / dark `rgba(26,136,255,.28)` | 24 / 79 |
| `--logo` | `#1783ff` / dark `#1a88ff` | 25 / 80 |
| `--bluebg` | `#e8f3ff` / dark `#292929` | 27 / 81 |
| `--blueln` | `rgba(23,131,255,.25)` / dark `rgba(255,255,255,.05)` | 28 / 82 |
| `--ok` | `#0e7a38` / dark `#3fb950` | 34 / 83 |
| `--warn` | `#a9610a` / dark `#d29922` | 35 / 84 |
| `--star` | `#eab308` / dark `#facc15` | 36 / 85 |
| `--err` | `#c0392b` / dark `#f85149` | 37 / 86 |
| `--hover` | `var(--color-hover)` | 39 / 87 |
| `--ui-font-size` | `var(--ui-b2)` | 43 |
| `--ui-font-size-sm` | `calc(var(--ui-font-size) - 1px)` | 44 |
| `--ui-font-size-xs` | `calc(var(--ui-font-size) - 2px)` | 45 |
| `--ui-font-size-lg` | `calc(var(--ui-font-size) + 1px)` | 46 |
| `--ui-font-size-xl` | `calc(var(--ui-font-size) + 2px)` | 47 |
| `--content-font-size` | `var(--md-b1)` | 48 |
| `--code-font-size` | `calc(var(--content-font-size) - 2px)` | 52 |
| `--mono` | `var(--font-mono)` | 53 |
| `--sans` | `var(--font-ui)` | 56 |

### 1.4 `--color-*` semantic palette

Light values are in the `:root` block at `style.css:116-244`. Dark values live in BOTH
`[data-color-scheme="dark"]` (`792-863`) and `@media…[data-color-scheme="system"]` (`897-962`),
identical. Below: name → light → dark → light-line / dark-line.

| Token | Light | Dark | Lines |
|---|---|---|---|
| `--color-bg` | `#ffffff` | `#121212` | 122 / 793,897 |
| `--color-surface` | `#f5f5f5` | `#1f1f1f` | 123 / 794,898 |
| `--color-surface-raised` | `#ffffff` | `#292929` | 124 / 795,899 |
| `--color-surface-overlay` | `#ffffff` | `rgba(255,255,255,.1)` | 131 / 796,900 |
| `--color-surface-sunken` | `#f5f5f5` | `#121212` | 132 / 797,901 |
| `--color-inline-code-bg` | `rgba(0,0,0,.03)` | `rgba(255,255,255,.1)` | 135 / 798,902 |
| `--color-well` | `#f5f5f5` | `#1f1f1f` | 142 / 799,903 |
| `--color-surface-deep` | `#f5f5f5` | `#0d0d0d` | 146 / 800,904 |
| `--color-media-alpha-bg-1` | `color-mix(bg 52%, text 48%)` | same formula | 151 |
| `--color-media-alpha-bg-2` | `color-mix(bg 42%, text 58%)` | same formula | 152 |
| `--media-alpha-canvas` | 16px checker conic-gradient | — | 153-158 |
| `--color-text` | `rgba(0,0,0,.9)` | `rgba(255,255,255,.84)` | 163 / 801,905 |
| `--color-text-strong` | `#000000` | `#ffffff` | 164 / 802,906 |
| `--color-text-muted` | `rgba(0,0,0,.6)` | `rgba(255,255,255,.56)` | 165 / 803,907 |
| `--color-text-faint` | `rgba(0,0,0,.45)` | `rgba(255,255,255,.42)` | 166 / 804,908 |
| `--color-text-on-accent` | `#ffffff` | (inherits) | 167 |
| `--color-line` | `rgba(0,0,0,.2)` | `rgba(255,255,255,.18)` | 168 / 805,909 |
| `--color-subtle` | `rgba(0,0,0,.05)` | `rgba(255,255,255,.05)` | 171 / 806,910 |
| `--color-line-strong` | `rgba(0,0,0,.24)` | `rgba(255,255,255,.26)` | 172 / 807,911 |
| `--color-scrim` | `rgba(0,0,0,.4)` | `rgba(0,0,0,.6)` | 176 / 808,912 |
| `--color-scrim-strong` | `rgba(0,0,0,.6)` | `rgba(0,0,0,.75)` | 177 / 809,913 |
| `--color-text-on-scrim` | `#ffffff` | (inherits) | 178 |
| `--color-selected` | `rgba(0,0,0,.05)` | `rgba(255,255,255,.1)` | 181 / 810,914 |
| `--color-selected-hover` | `rgba(0,0,0,.08)` | `rgba(255,255,255,.14)` | 184 / 813,915 |
| `--panel-tab-selected-bg` | `rgba(0,0,0,.12)` | `rgba(255,255,255,.18)` | 185 / 814,916 |
| `--color-hover` | `rgba(0,0,0,.03)` | `rgba(255,255,255,.05)` | 188 / 815,917 |
| `--color-sidebar-bg` | `#f9fbfc` | `#0d0d0d` | 193 / 816,918 |
| `--color-user-bubble-bg` | `#f5f5f5` | `#292929` | 196 / 818,919 |
| `--color-accent` | `#1783ff` | `#1a88ff` | 198 / 819,920 |
| `--color-accent-hover` | `#167ff7` | `#258eff` | 199 / 820,921 |
| `--color-accent-soft` | `#e8f3ff` | `rgba(26,136,255,.1)` | 200 / 821,922 |
| `--color-accent-bd` | `rgba(23,131,255,.25)` | `rgba(26,136,255,.28)` | 201 / 822,923 |
| `--color-success` | `#0e7a38` | `#3fb950` | 204 / 826,928 |
| `--color-success-soft` | `#e7f6ee` | `rgba(63,185,80,.14)` | 205 / 827,929 |
| `--color-success-bd` | `#bfe3cc` | `rgba(63,185,80,.28)` | 206 / 828,930 |
| `--color-warning` | `#a9610a` | `#d29922` | 207 / 829,931 |
| `--color-warning-soft` | `#fbf1e0` | `rgba(210,153,34,.14)` | 208 / 830,932 |
| `--color-warning-bd` | `#f0d9b8` | `rgba(210,153,34,.28)` | 209 / 831,933 |
| `--color-orange` | `#bc4c00` | `#f0883e` | 210 / 832,934 |
| `--color-orange-soft` | `#fff1e5` | `rgba(240,136,62,.14)` | 211 / 833,935 |
| `--color-danger` | `#c0392b` | `#f85149` | 212 / 834,936 |
| `--color-danger-soft` | `#fbeaea` | `rgba(248,81,73,.14)` | 213 / 835,937 |
| `--color-danger-bd` | `#f0cccc` | `rgba(248,81,73,.28)` | 214 / 836,938 |
| `--color-diff-add-bg` | `rgba(22,196,86,.1)` | `rgba(63,185,80,.14)` | 215 / 838,939 |
| `--color-diff-del-bg` | `rgba(255,77,77,.1)` | `rgba(248,81,73,.14)` | 216 / 839,940 |
| `--color-diff-add-fg` | `#16c456` | (inherits) | 217 |
| `--color-diff-del-fg` | `#ff4756` | (inherits) | 218 |
| `--color-fill-1` | `rgba(0,0,0,.03)` | `rgba(255,255,255,.05)` | 219 / 840,941 |
| `--color-fill-2` | `rgba(0,0,0,.05)` | `rgba(255,255,255,.1)` | 220 / 841,942 |
| `--color-fill-4` | `rgba(0,0,0,.25)` | `rgba(255,255,255,.25)` | 221 / 842,943 |
| `--favicon-dark-ink-filter` | `none` | `invert(0.88)` | 222 / 843,944 |
| `--favicon-light-ink-filter` | `invert(0.88)` | `none` | 223 / 844,945 |
| `--color-text-quaternary` | `rgba(0,0,0,.3)` | `rgba(255,255,255,.26)` | 224 / 845,946 |
| `--color-bg-translucent` | `rgba(255,255,255,.7)` | `rgba(18,18,18,.7)` | 225 / 846,947 |
| `--color-fill-on-inverted` | `rgba(255,255,255,.05)` | (inherits) | 226 |
| `--color-attention` | `#ff9f0a` | (inherits) | 227 |
| `--color-done` | `#8250df` | `#a371f7` | 229 / 848,948 |
| `--color-done-soft` | `#f3e8ff` | `rgba(163,113,247,.14)` | 230 / 849,949 |
| `--color-done-bd` | `#e0ccff` | `rgba(163,113,247,.28)` | 231 / 850,950 |
| `--color-context-definition` | `#84649a` | `#b59cc8` | 232 / 851,954 |
| `--color-context-assistant` | `#087f8c` | `#54bdc5` | 233 / 852,955 |
| `--color-context-reminder` | `#8a6d00` | `#d4b44a` | 234 / 853,956 |
| `--color-context-skill` | `#1a7f37` | `#56c271` | 235 / 854,957 |
| `--color-context-compaction` | `#b3407a` | `#e07ab0` | 236 / 855,958 |
| `--color-syntax-string` | `#0a3069` | `#a5d6ff` | 237 / 856,959 |
| `--color-syntax-number` | `#0550ae` | `#79c0ff` | 238 / 857,960 |
| `--color-syntax-keyword` | `#cf222e` | `#ff7b72` | 239 / 858,961 |
| `--color-info` | `#1783ff` | `#1a88ff` | 240 / 859,962 |
| `--color-term-magenta` | `#8250df` | `#d2a8ff` | 242 / 861,951 |
| `--color-term-cyan` | `#1b7c83` | `#76e3ea` | 243 / 862,952 |
| `--color-term-black` | `#24292f` | `#484f58` | 244 / 863,953 |
| `--color-search-match` | `#ffe066` | `rgba(255,197,49,.3)` | 1043 / 1047,1052 |
| `--color-search-match-current` | `#ffc531` | `rgba(255,197,49,.55)` | 1044 / 1048,1053 |
| `--color-sidebar-tint` | `rgba(255,255,255,.35)` | `rgba(0,0,0,.22)` | 999 / 1000,1011 |

### 1.5 Spacing (4px grid) — style.css:246-255

`--space-05:2px` (247), `--space-1:4px` (248), `--space-1-5:6px` (249),
`--space-2:8px` (250), `--space-3:12px` (251), `--space-4:16px` (252),
`--space-5:20px` (253), `--space-6:24px` (254), `--space-8:32px` (255).

### 1.6 Radius (incl. concentric-calculation family) — style.css:318-387

| Token | Value | Line |
|---|---|---|
| `--radius-xs` | `4px` | 318 |
| `--radius-sm` | `6px` | 319 |
| `--radius-md` | `8px` | 320 |
| `--radius-lg` | `12px` | 321 |
| `--radius-xl` | `16px` | 326 |
| `--radius-2xl` | `20px` | 327 |
| `--radius-composer` | `32px` (superellipse shell) | 328 |
| `--radius-dock-pill` | `10px` | 329 |
| `--radius-composer-media` | `calc(composer − media-inset − hairline)` | 330 |
| `--radius-composer-media-control` | `calc(composer-media − space-1 − hairline)` | 331 |
| `--corner-shape-composer` | `superellipse(1.5)` | 332 |
| `--radius-menu-row` | `var(--radius-sm)` | 334 |
| `--corner-shape-menu` | `var(--corner-shape-composer)` | 337 |
| `--radius-menu-item` | `calc(radius-lg − menu-pad − hairline)` = 8px | 345 |
| `--radius-select-option` | `calc(radius-md − space-1 − hairline)` = 3.5px | 349 |
| `--radius-dropdown-row` | `calc(radius-lg − space-1 − hairline)` = 7.5px | 353 |
| `--radius-full` | `999px` | 375 |
| `--radius-window` | `14px` (macOS Tahoe hidden-titlebar) | 381 |
| `--radius-window-chip` | `calc(radius-window − space-2)` = 6px | 387 |
| `--radius-context-segment` | `2px` | 256 |

### 1.7 z-index — style.css:461-478

`--z-base:0` (462), `--z-raised:1` (466), `--z-sticky:100` (467), `--z-dropdown:200` (468),
`--z-overlay:300` (469), `--z-modal:400` (470), `--z-modal-dropdown:500` (473),
`--z-toast:600` (474), `--z-tooltip:650` (477, above everything, pointer-events:none),
`--z-max:9999` (478, drag shield). Markdown z: `--markdown-z-gutter:2`, `--markdown-z-controls:2`,
`--markdown-z-edges:3`, `--markdown-z-scrollbar:4` (`markdown-tokens.css:27-30`).

### 1.8 Shadows (light) — style.css:480-499

`--shadow-xs: 0 1px 2px rgba(16,24,40,.04)` (481);
`--shadow-sm: 0 1px 2px rgba(16,24,40,.05), 0 1px 3px rgba(16,24,40,.06)` (482);
`--shadow-menu: 0 6px 18px lch(0% 0 0/.02), 0 3px 9px lch(0% 0 0/.04), 0 1px 1px lch(0% 0 0/.04)` (484-487);
`--shadow-input: 0 5px 16px -4px rgba(0,0,0,.07)` (496, identical in dark);
`--shadow-md: 0 4px 12px rgba(16,24,40,.07), 0 2px 4px rgba(16,24,40,.05)` (497);
`--shadow-lg: 0 12px 32px rgba(16,24,40,.12), 0 4px 10px rgba(16,24,40,.08)` (498);
`--shadow-xl: 0 24px 64px rgba(16,24,40,.18), 0 8px 20px rgba(16,24,40,.1)` (499);
`--shadow-send: 0 7px 16px -13px rgba(0,0,0,.38), 0 1px 2px rgba(0,0,0,.07)` (541);
`--shadow-send-hover: 0 8px 18px -13px rgba(0,0,0,.42), 0 1px 3px rgba(0,0,0,.09)` (542).

Dark shadows (`877-890`, `972-985`): `xs 0 1px 2px rgba(0,0,0,.2)`;
`sm 0 1px 2px rgba(0,0,0,.22), 0 1px 3px rgba(0,0,0,.18)`;
`menu 0 6px 18px rgba(0,0,0,.2), 0 3px 9px rgba(0,0,0,.24), 0 1px 1px rgba(0,0,0,.24)`;
`md 0 4px 12px rgba(0,0,0,.3), 0 2px 4px rgba(0,0,0,.24)`;
`lg 0 12px 32px rgba(0,0,0,.34), 0 4px 10px rgba(0,0,0,.28)`;
`xl 0 24px 64px rgba(0,0,0,.42), 0 8px 20px rgba(0,0,0,.32)`.

Glass/backdrop tokens: `--p-menu-backdrop: blur(24px) saturate(1.8)` (492),
`--p-card-backdrop: blur(12px)` (493), `--p-topbar-backdrop: saturate(150%) blur(12px)` (363),
`--color-menu-bg: rgba(255,255,255,.95)` / dark `rgba(41,41,41,.95)` (491 / 886),
`--color-menu-bg-frost: color-mix(bg 70%, transparent)` (356),
`--color-dock-panel-bg: color-mix(bg 90%, transparent)` (357),
`--color-topbar-bg-frost: color-mix(surface 78%, transparent)` (362).

### 1.9 Motion tokens — style.css:501-519

`--ease-out: cubic-bezier(0.16, 1, 0.3, 1)` (502);
`--ease-in-out: cubic-bezier(0.4, 0, 0.2, 1)` (503);
`--duration-fast: 120ms` (504); `--duration-base: 160ms` (505); `--duration-slow: 260ms` (506);
`--side-width-anim: width 0.28s cubic-bezier(0.4,0,0.2,1)` (507);
`--duration-hover-intent: 250ms` (508); `--duration-tooltip: 300ms` (510);
`--duration-spin: 700ms` (512); `--duration-flash: 1200ms` (516);
`--motion-panel-shift: 2px` (518); `--motion-panel-scale: 0.97` (519).
Desktop glyph-animation tokens (`apps/desktop/src/renderer/style.css:481-483`):
`--anim-rive-spin: 416.7ms`, `--anim-leftbar: 533.3ms`, `--anim-leftbar-shrink: 200ms`.

### 1.10 Fonts & type scale

Type families — style.css:546-570:

- `--font-ui-system` (547-552) — long stack: `-apple-system, BlinkMacSystemFont, "Segoe UI Variable Text", "Segoe UI", system-ui, "Ubuntu Sans", Ubuntu, "Adwaita Sans", Cantarell, "Noto Sans", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei UI", "Microsoft YaHei", "Noto Sans CJK SC", "Source Han Sans SC", "WenQuanYi Micro Hei", sans-serif, "Apple Color Emoji", "Segoe UI Emoji", "Segoe UI Symbol", "Noto Color Emoji"`.
- `--font-ui: var(--user-font-ui, -apple-system), var(--font-ui-system)` (553).
- `--font-display: var(--font-ui)` (554); `--font-kbd: var(--font-ui)` (555).
- `--font-mono-system: ui-monospace, "SF Mono", SFMono-Regular, Menlo, "Cascadia Mono", Consolas, monospace` (563-564).
- `--font-mono: var(--user-font-mono, ui-monospace), var(--font-mono-system)` (565).
- `--font-terminal: var(--user-font-terminal, ui-monospace), var(--font-mono-system)` (566).
- `--terminal-font-size: var(--user-terminal-size, var(--md-b2))` (569); `--terminal-line-height: 1.1` (568).
- `--font-transcript: var(--user-font-transcript, -apple-system), var(--font-ui-system)` (570).
- Kbd keycaps: `--kbd-height:18px`, `--kbd-min-width:18px`, `--kbd-padding-x:5px`, `--kbd-font-size:12px` (559-562).

Type scale — style.css:572-618. `--ui-shift = base-font − 14px` (601); `--md-shift = ui-shift` (602).

`--ui-t0: min(calc(20px + ui-shift), 24px)` (603); `--ui-t1: min(calc(18px + ui-shift), 22px)` (604);
`--ui-t2: calc(16px + ui-shift)` (605); `--ui-b1: calc(15px + ui-shift)` (606);
`--ui-b2: calc(14px + ui-shift)` (607); `--ui-c1: calc(12px + ui-shift)` (608);
`--ui-c2: calc(10px + ui-shift)` (609).
`--md-h1: calc(22px + md-shift)` (610); `--md-h2: calc(20px + md-shift)` (611);
`--md-h3: calc(18px + md-shift)` (612); `--md-b1: calc(14px + md-shift)` (616);
`--md-b2: calc(13px + md-shift)` (617); `--md-b3: calc(13px + md-shift)` (618).

Legacy ramp aliased into the scale (577-583): `--text-2xs: calc(ui-c1 − 1px)`, `--text-xs: ui-c1`,
`--text-sm: calc(ui-b2 − 1px)`, `--text-base: ui-b2`, `--text-lg: ui-t2`, `--text-xl: ui-t1`,
`--text-2xl: ui-t0`.

Line-heights (584-592): `--leading-solid:1`, `--leading-tight:1.25`, `--leading-caption:1.4`,
`--leading-normal:1.5`, `--leading-prose:1.6`, `--leading-relaxed:1.7`.
Weights (593-599): `--weight-regular:400`, `--weight-caption:450`, `--weight-option-label:475`,
`--weight-medium:500`, `--weight-ui-strong:525`, `--weight-section-label:600`, `--weight-semibold:700`.

Utility classes `.text-ui-*`/`.text-md-*` (773-785) lock line-height to integer px via
`round(size × ratio, 1px)` — UI ratios 1.40–1.50, MD ratios 1.56–1.625.

### 1.11 Focus / selection — style.css:620-640

`--p-focus-ring-w: 3px` (624); `--p-focus-ring: 0 0 0 var(--p-focus-ring-w) var(--color-accent-soft)` (625);
`--p-focus-ring-strong: 0 0 0 w accent-soft, 0 0 0 1px accent` (626);
`--p-selection: rgba(23,131,255,.2)` / dark `rgba(26,136,255,.2)` (629 / 823,924);
`--color-code-selection: rgba(23,131,255,.346)` / dark `.27` (631 / 824,926);
`--color-code-selection-text: currentColor` (632);
`--code-pad-block: calc(text-sm × (leading-normal − 1) / 2)` (636);
`--diff-sign-col: 14px` (640);
`--p-findring-w: 2px` (660).

### 1.12 Icon / geometry `--p-*` — style.css:642-755

Icon sizes: `--p-ic-sm:14px` (643), `--p-ic-md:16px` (644), `--p-ring-stroke:1.5px` (647),
`--p-ic-lg:20px` (648), `--p-ic-dock:18px` (649), `--p-empty-ico:28px` (652).
`--p-hairline: 0.5px` (655, → `1px` low-DPI 758-760).
`--p-pill-excerpt-max:24em` (661), `--p-quote-pill-excerpt-max:12em` (662),
`--p-tip-quote-lines:8.5lh` (667), `--p-tip-comment-lines:4.5lh` (668),
`--p-scroll-seam-h:18px` (675), `--p-sidebar-seam-h:13px` (679).
`--icon-button-sm:26px` (682), `--icon-button-xs:20px` (683), `--touch-target-min:44px` (687).
`--resize-handle-step:16px`, `--resize-handle-step-lg:48px` (692-693).
`--p-chip-num:20px` (696).
Layout: `--p-sidebar-w:264px` (699), `--p-content-max:760px` (700), `--p-content-wide:920px` (701),
`--p-table-cell-max:700px` (702), `--p-table-wide-max:1440px` (703), `--p-findbar-w:340px` (704),
`--p-bubble-max:78%` (707), `--p-subagent-card-min:180px` (709),
`--p-slash-menu-h:228px` (711), `--p-mention-menu-h:296px` (712),
`--p-mention-tip-w:320px` (714), `--p-add-menu-h: var(--p-slash-menu-h)` (753).
Media popover: `--p-mention-tip-media-w:300px` (719), `-h:220px` (720), `-min-w:190px` (721),
`-preview-min-h:64px` (722), `-check:12px` (723), `-ring:12px` (724), `-spin:10px` (725);
composer media `--p-composer-media-inset:var(--space-4)` (726), `-thumb:72px` (727),
`-control:var(--space-5)` (728), `-action:28px` (729); `--p-mention-tip-media-check-bg` (733).
`--p-selection-bubble-w:280px` (735), `--p-selection-comment-max-h:160px` (736),
`--p-tip-max-w:280px` (739), `--p-mention-tip-vmargin:var(--space-3)` (743),
`--p-mention-tip-spinner-lift:-0.1em` (746).
Opacity: `--opacity-stale:0.55` (749), `--opacity-hint:0.55` (750), `--opacity-send-disabled:1` (540).
Breakpoints: `--p-bp-sm:640px` (754), `--p-bp-md:980px` (755).
`--p-tip-line`/`--p-tip-ink`/`--p-tip-ink-weak` are declared on `.mention-tip` (1263-1265), not `:root`.
`--p-font-preview-height:140px` (567).

Menu geometry (416-459): `--menu-item-padding-block:5px` (421), `--menu-item-padding-inline:9px` (422),
`--menu-pad:3.5px` (344), `--menu-row-hug:var(--space-1-5)` (430), `--menu-rows-seam:1px` (431),
`--menu-row-gap-icon:7px` (432), `--menu-row-padding-block:var(--space-05)` (435),
`--menu-row-padding-inline:calc(space-4 − space-3 + hug)` (437), `--menu-row-touch-padding-block:11px` (438),
`--menu-scrollbar-width:3px` (444), `--menu-scrollbar-edge` (447), `--menu-scrollbar-track-inset` (448),
`--menu-scrollbar-thumb-min:24px` (451), `--menu-scroll-fade:var(--space-5)` (392).
Workbar pill: `--wm-x-size:calc(p-ic-sm + space-1)`=18px (458), `--wm-x-ring:var(--space-1-5)` (459).
Panel/file-tree: `--panel-tab-pad-x:10px` (398), `--panel-tab-max-w:168px` (399),
`--panel-tab-x-size:18px` (400), `--panel-tab-h:28px` (401), `--panel-launcher-w:288px` (402),
`--panel-default-w:460px` (406), `--file-tree-row-h:28px` (408), `--file-tree-row-radius:10px` (409),
`--file-tree-base-indent:var(--space-2)` (410), `--file-tree-indent-step:var(--space-3)` (411),
`--file-tree-panel-w:224px`/`-min-w:160px`/`-max-w:400px` (412-414).
Scroll edges: `--chat-scroll-edge-size:13px` (370), `--chat-block-placeholder-h:120px` (371),
`--color-chat-scroll-edge-strong/medium/soft` (372-374), `--color-chat-scrollbar(-hover)` (368-369),
`--color-menu-scrollbar(-hover)` (366-367).
Chat composer: `--color-composer-bg:#ffffff`/dark `#1f1f1f` (526 / 868,963),
`--color-composer-line:rgba(0,0,0,.13)`/dark `rgba(255,255,255,.12)` (527 / 869,964),
`--color-composer-focus-line:rgba(0,0,0,.25)`/dark `rgba(255,255,255,.25)` (528 / 870,965),
`--color-send-bg:rgba(0,0,0,.9)`/dark `rgba(255,255,255,.84)` (533 / 871,966),
`--color-send-bg-hover:#252525`/dark `rgba(255,255,255,.848)` (534 / 872,967),
`--color-send-icon:#ffffff`/dark `#1f1f1f` (535 / 873,968),
`--color-stop-glyph:var(--color-danger)`/dark `color-mix(danger 72%, transparent)` (537 / 874,969),
`--color-send-bg-disabled:rgba(0,0,0,.05)`/dark `rgba(255,255,255,.1)` (538 / 875,970),
`--color-send-icon-disabled:rgba(0,0,0,.27)`/dark `rgba(255,255,255,.28)` (539 / 876,971),
`--composer-send-icon-size:28px` (544), `--dialog-pad-x:22px` (338).

### 1.13 Browser `--browser-*` — style.css:257-317, 656-658

Annotation: `--browser-annotation-label-max-width:360px` (257), `--browser-annotation-popover-width:26rem` (258),
`--browser-annotation-popover-preview-height:180px` (259), `--browser-annotation-preview-max-height:30vh` (260).
Permission: `--browser-permission-border-width:var(--p-hairline)` (263),
`--browser-permission-border-color:var(--color-warning-bd)` (264),
`--browser-permission-breathe-duration:2.8s` (265), `--browser-permission-glow-gutter:var(--space-1)` (266),
`--browser-permission-glow-color:color-mix(warning 12%, transparent)` (267),
`--browser-permission-glow-rest/-peak` (268-269).
Shot: `--browser-shot-max-height:360px` (270), `--browser-shot-mark-color:var(--color-accent)` (271),
`--browser-shot-mark-width:2px` (272), `--browser-shot-mark-fill:color-mix(accent 14%, transparent)` (273),
`--browser-shot-mark-halo:0 0 0 1px white, 0 1px 4px rgb(0 0 0/.5)` (274),
`--browser-shot-mark-halo-color:white` (275), `--browser-shot-point-size:18px` (276).
Receipt: thumb 32×20px (277-278), frame 120×75px min-w 72px (279-281), pending-width 480px (282).
Live/sources: `--browser-live-dot-halo:1px` (283), `--browser-sources-favicon-size:16px` (284),
`-fallback-icon-size:11px` (285), `-list-max-height:320px` (286).
Control: `--browser-control-edge:2px` (287), `-target-fill:color-mix(accent 8%, transparent)` (288),
`-scan-height:120px` (289), `-scan-duration:1.1s` (290), `-scan-fill:color-mix(accent 16%, transparent)` (291),
`-scan-edge:color-mix(accent 70%, transparent)` (292), `-button-height:32px` (293),
`-pointer-shadow: drop-shadow(0 2px 4px rgb(0 0 0/.22)) drop-shadow(0 5px 10px rgb(0 0 0/.18))` (294),
`-ring-size:32px` (295), `-ring-width:3px` (296), `-ring-fill:color-mix(accent 20%, transparent)` (297),
`-ring-shadow:0 0 0 2px white, 0 2px 8px rgb(0 0 0/.65)` (298), `-pointer-width:20px` (299),
`-pointer-height:28px` (300), `-pointer-label-width:128px` (301).
Glow: `-glow-line:2px` (302), `-glow-band:12px` (303), `-glow-blur:20px` (304), `-glow-bloom:.8` (305),
`-glow-core:.4` (306), `-glow-duration:8s` (307),
`-glow-cyan: color-mix(in oklch, accent 40%, #22d3ee)` (308),
`-glow-violet: color-mix(in oklch, accent 40%, #8b5cf6)` (309),
`-glow-magenta: color-mix(in oklch, accent 55%, #d946ef)` (310),
`-glow-spectrum: conic-gradient(accent, cyan, violet, magenta, accent)` (311).
Agent dialog: `-breathe-duration:2.4s` (312), `-halo-rest` (313), `-halo-peak` (314), `-tab-inset:16px` (315),
popover `-width:360px`/`-max-height:420px` (316-317).
Settings: `--browser-settings-row-min-height:52px` (656), `-control-width:200px` (657),
`-control-min-width:160px` (658).

### 1.14 markdown-tokens.css full inventory (169 lines)

Four `@property` registrations for the animatable edge-fade ratios: `--markdown-edge-top/bottom/left/right`
(syntax `<number>`, inherits true, initial 0) at lines 1-23. On `:root` (25-164):

- Geometry/z: `--markdown-font-scale:1` (26); z-gutter/controls/edges/scrollbar 2/2/3/4 (27-30).
- Families: `--markdown-font-family` (31, = transcript stack), `--markdown-code-font-family` (32, = mono stack).
- Weights/letter-spacing: regular 400 (33), emphasis 600 (34), `--markdown-letter-spacing:0` (35).
- Type ramp: h1 `calc(1.25rem × scale)` lh 1.6 (36-37), h2 1.125rem lh 28/18 (38-39),
  h3 1rem lh 1.625 (40-41), body 0.875rem lh 22/14 (42-43), quote (44-45), table (46-47),
  code (48-49), code-header 0.875rem lh 20/14 (50-51), image-caption 0.75rem lh 1.5 (52-53).
- Colors via `light-dark()`: text `rgb(0 0 0/90%)`/`rgb(255 255 255/84%)` (55),
  secondary-icon 45%/42% (56), link `#0f6ef2`/`#3393ff` (57), link-hover-bg mix 10% (58),
  link padding/radius (59-61), border 13%/12% (62), quote-rule 15%/18% (63),
  inline-code-bg = `var(--color-selected)` (64), code-bg `#ffffff`/`#292929` (65),
  code-header-bg (66), code-action-bg (67), code-action-hover-bg (68),
  code-toggle-bg (69), code-toggle-selected-bg `#ffffff`/`#4d4d4d` (70),
  task checked/unchecked = fill-4 (71-72), task-check `#ffffff` (73),
  image-bg `#f5f5f5`/`#1f1f1f` (74), image-caption-bg `rgb(0 0 0/60%)` (75), image-caption-color `#ffffff` (76),
  syntax heading/property `#2f6fc4`/`#5397e6` (77-78), string `#22863a`/`#98c379` (79),
  keyword `#a500b5`/`#d876e3` (80), function (81), number `#8b6b00`/`#d5a700` (82),
  comment `#737373`/`#909090` (83).
- Spacing: block-space-before .75rem (85), heading 1.25rem (86), paragraph-gap 1rem (87),
  divider 1.75rem (88), divider-width = `--p-hairline` (89), list-indent 1.5rem (90),
  list-item-gap .5rem (91), list-group-gap .75rem (92), task-size 1.5rem (93),
  task-label-gap .5rem (94), task-item-gap .75rem (95), quote-gutter 1.5rem (96),
  quote-rule-width .125rem (97), quote-rule-inset .125rem (98), quote-rule-radius 999rem (99),
  math-display-padding-bottom .25em (100).
- Inline code: `--markdown-inline-code-font-size-adjust: ex-height 0.5` (102), pad-inline .25rem (103),
  pad-block 0 (104), radius .25rem (105).
- Code block: gutter-bg `#ffffff`/`#292929` (106), edge-size .8125rem (107),
  edge strong/medium/soft colors (108-110), max-height 31.25rem (111),
  scrollbar size .625rem (112), idle-size .25rem (113), edge-gap .25rem (114),
  transition-duration 120ms (115), idle-delay 500ms (116), thumb 18%/16% (117), thumb-hover 55%/50% (118),
  radius 1rem (119), border-width `--p-hairline` (120), pad-inline 1rem (121), pad-bottom 1rem (122),
  header pad-start 1rem (123), pad-end .5rem (124), pad-block .5rem (125), header-min-height (126),
  action-gap .375rem (127), action-size 1.625rem (128), action-icon-size .875rem (129),
  action-radius .5rem (130), toggle-padding .125rem (131), toggle-radius 1.25rem (132),
  toggle-item pad-inline .75rem (133), pad-block .0625rem (134), min-width 2rem (135), gap .25rem (136),
  radius 1rem (137), inactive-radius .25rem (138), toggle-preview-radius 1.25rem (139),
  backdrop-blur .9375rem (140), shadow none (141).
- Diagram (Mermaid): actor-bg `#fff8e6` (142), actor-border `#ffcc4b` (143), actor-text `#2e2f33` (144).
- Table: fade-size 2.25rem (146), border-width 1px (147), column-border `--p-hairline` (148),
  radius .75rem (149), cell pad-block .375rem (150), pad-start/end .5rem (151-152),
  header-border 1px (153), header-column-border 1px (154), row-border `--p-hairline` (155),
  selection-bg `rgb(15 110 242/10%)`/`rgb(51 147 255/18%)` (156).
- Image: radius .75rem (157), border-width `--p-hairline` (158), placeholder w 100% (159),
  placeholder h 8rem (160), caption pad-inline .75rem (161), pad-block .5rem (162),
  caption-shadow `.0625rem .0625rem .125rem rgb(0 0 0/20%)` (163).

### 1.15 Desktop renderer style.css tokens

`--titlebar-height: env(titlebar-area-height, 40px)` and `--media-preview-top-inset: var(--titlebar-height)`
on `html.custom-titlebar` (`:18-21`); safe-area `--safe-top/right/bottom/left` from
`env(safe-area-inset-*)` defaulting 0 (`:172-176`); `--dock-card-top-clearance:72px` (`:182`);
`--question-card-body-min-h:120px` (`:187`); `--header-collapsed-clearance:78px` (`:196`),
`--header-collapsed-clearance-macos:146px` (`:197`); `--content-font-size: calc(md-b1 + 2px)` under
640px (`:473-477`); `--anim-rive-spin/leftbar/leftbar-shrink` (`:480-484`).
`@supports (interpolate-size: allow-keywords) { :root { interpolate-size: allow-keywords } }` (`:159-163`).
Additional tokens live in components: `--dock-inline-left/right:16px` and `--fade:48px`/`--veil:72px`
(`apps/desktop/src/renderer/components/chat/ChatDock.vue:709-710,727-728`),
`--terminal-h:260px` and `--panel-head-h:48px`/`--panel-head-inset`
(`apps/desktop/src/renderer/App.vue:2965,2995-2996`),
`--browser-hole-x/y/w/h` (set from JS; consumed `desktop style.css:276-279`).

---

## 2. EVERY ANIMATION

### 2.1 Global `@keyframes` inventory

All `@keyframes` in source (name → file:line → what it does):

| # | Keyframes | file:line | Animates |
|---|---|---|---|
| 1 | `mention-tip-media-rot` | `packages/app-ui/src/style.css:1664` | rotate 360° (upload spinner) |
| 2 | `mention-tip-spin` | `packages/app-ui/src/style.css:1752` | rotate 360° (probe spinner) |
| 3 | `kw-dot-pulse` | `app-ui/.../StatusDot.vue:63` | scale 1→2.7, opacity 1→0 (running dot halo) |
| 4 | `ctx-ring-spin` | `app-ui/.../ContextRing.vue:78` | rotate 360° (indeterminate ring) |
| 5 | `ui-progress-bar-travel` | `app-ui/.../ProgressBar.vue:52` | translateX −100%→300% |
| 6 | `ui-skeleton-breathe` | `app-ui/.../Skeleton.vue:23` | opacity .5↔1 |
| 7 | `kimi-dialog-overlay-in` | `app-ui/.../Dialog.vue:188` | opacity 0→1 |
| 8 | `ui-dialog-sheet-up` | `app-ui/.../Dialog.vue:261` | translateY 101%→0 (mobile sheet) |
| 9 | `spin` | `app-components/src/FilePreview.vue:861` | rotate 360° |
| 10 | `se-locate-fade` | `app-components/src/PinnedSessionList.vue:756` | locate flash |
| 11 | `re-flash` | `app-components/src/settings/HostsPanel.vue:789` | bg accent-soft→transparent |
| 12 | `wi-glance` | `app-components/src/chat/WorkingIndicator.vue:71` | translateX eye glance |
| 13 | `wi-blink` | `app-components/src/chat/WorkingIndicator.vue:77` | scaleY blink |
| 14 | `wi-breathe` | `app-components/src/chat/WorkingIndicator.vue:81` | opacity 1↔.45 |
| 15 | `toc-directory-in` | `app-components/src/chat/ConversationToc.vue:396` | translate −space-1→0 |
| 16 | `composer-tip-in` | `app-components/src/composer/Composer.vue:3953` | tip entrance |
| 17 | `se-locate-fade` | `app-components/src/WorkspaceGroup.vue:315` | locate flash |
| 18 | `bt-glance` | `app-components/src/settings/BrowserTabTitleSetting.vue:267` | eye glance |
| 19 | `bt-blink` | `app-components/src/settings/BrowserTabTitleSetting.vue:273` | scaleY blink |
| 20 | `sr-land` | `app-components/src/chat/SessionRatingRow.vue:532` | squash/stretch landing |
| 21 | `sr-blink` | `app-components/src/chat/SessionRatingRow.vue:543` | scaleY blink |
| 22 | `sr-ring` | `app-components/src/chat/SessionRatingRow.vue:570` | ring expand+fade |
| 23 | `sr-spark` | `app-components/src/chat/SessionRatingRow.vue:595` | particle burst |
| 24 | `think-breathe` | `app-components/src/chat/ThinkingBlock.vue:163` | opacity 1↔.45 |
| 25 | `fts-spin` | `app-components/src/FileTreeSidebar.vue:277` | rotate 360° |
| 26 | `gload-pop` | `app-components/src/GlobalLoading.vue:151` | logo pop entrance |
| 27 | `gen-title-dot` | `app-components/src/SessionRow.vue:1008` | title-dot pulse |
| 28 | `peek-enter-blink` | `app-components/src/KimiMascotPeek.vue:75` | scaleY blink on entry |
| 29 | `pp-flash` | `app-components/src/settings/ProvidersPanel.vue:311` | bg flash |
| 30 | `ws-locate-fade` | `app-components/src/sidebar/SessionListPanel.vue:1266` | locate flash |
| 31 | `sidebar-toggle-btn-in` | `apps/desktop/src/renderer/App.vue:2955` | opacity 0→1 |
| 32 | `kimi-card-in` | `apps/desktop/src/renderer/style.css:341` | opacity 0 + translateY(8px) scale(.995) → 1 |
| 33 | `kimi-check-in` | `apps/desktop/src/renderer/style.css:345` | scale .4→1.15→1 |
| 34 | `kimi-eye-look` | `apps/desktop/src/renderer/style.css:379` | eye translateX glance |
| 35 | `kimi-eye-blink` | `apps/desktop/src/renderer/style.css:388` | eye scaleY blink |
| 36 | `kimi-eye-blink-once` | `apps/desktop/src/renderer/style.css:403` | one blink |
| 37 | `leftbar-arrow` | `apps/desktop/src/renderer/style.css:505` | sidebar toggle arrow fly |
| 38 | `leftbar-arrow-expand` | `apps/desktop/src/renderer/style.css:523` | expand variant |
| 39 | `rightbar-arrow` | `apps/desktop/src/renderer/style.css:553` | right-panel arrow |
| 40 | `rightbar-arrow-expand` | `apps/desktop/src/renderer/style.css:572` | right expand |
| 41 | `nc-plus-spin` | `apps/desktop/src/renderer/style.css:589` | +90° spin w/ scale |
| 42 | `folder-plus-spin` | `apps/desktop/src/renderer/style.css:614` | +90° spin w/ scale |
| 43 | `control-blocked` | `apps/desktop/src/renderer/components/browser/BrowserControlSurface.vue:309` | danger pulse |
| 44 | `control-hold` | `…/BrowserControlSurface.vue:310` | scale .4→1 hold ring |
| 45 | `control-appear` | `…/BrowserControlSurface.vue:311` | opacity 0→1 |
| 46 | `control-spectrum` | `…/BrowserControlSurface.vue:312` | conic spectrum rotate |
| 47 | `control-click` | `…/BrowserControlSurface.vue:313` | ring scale 1→2 + fade |
| 48 | `control-target` | `…/BrowserControlSurface.vue:314` | opacity 0→1 |
| 49 | `control-scan` | `…/BrowserControlSurface.vue:315` | scan sweep translateY |
| 50 | `control-scan-reduced` | `…/BrowserControlSurface.vue:316` | opacity-only scan |
| 51 | `control-click-reduced` | `…/BrowserControlSurface.vue:317` | opacity-only click |
| 52 | `browser-agent-dialog-breathe` | `apps/desktop/src/renderer/components/browser-overlay/BrowserOverlayMenu.vue:584` | halo breathe |
| 53 | `cursor-blink` (vscode) | `apps/vscode/webview-ui/src/styles/index.css:133` | caret blink |
| 54 | `glow-pulse` (vscode) | `apps/vscode/webview-ui/src/styles/index.css:147` | glow pulse |
| 55 | `slide-in-from-bottom` (vscode) | `apps/vscode/webview-ui/src/styles/index.css:166` | slide in |
| 56 | `settings-row-highlight` | `apps/desktop/.../settings/settings-common.css:46` | accent row highlight |
| 57 | `dbg-in` | `apps/desktop/.../DebugMenu.vue:179` | pop entrance |
| 58 | `upd-in` | `apps/desktop/.../UpdateIndicator.vue:202` | pop entrance |
| 59 | `mRunPulse` | `apps/desktop/.../mobile/MobileSwitcherSheet.vue:521` | opacity 1↔.35 |
| 60 | `ws-pop` | `apps/desktop/.../chat/ConversationPane.vue:1352` | dropdown pop down |
| 61 | `ws-pop-up` | `apps/desktop/.../chat/ConversationPane.vue:1356` | dropdown pop up |
| 62 | `ptb-tab-enter` | `apps/desktop/.../panel/PanelTabBar.vue:646` | tab opacity+translateY |
| 63 | `browser-permission-breathe` | `apps/desktop/.../panel/PanelTabBar.vue:668` | permission glow breathe |
| 64 | `mobile-settings-row-highlight` | `apps/desktop/.../mobile/MobileSettingsSheet.vue:564` | accent row highlight |
| 65 | `rc-device-refresh-spin` | `apps/desktop/.../remote-control/RemoteControlDeviceList.vue:291` | rotate 360° |
| 66 | `kimi-screen-spin` | `apps/desktop/src/main/app/screens.ts:204` | startup spinner (inlined HTML) |

### 2.2 Animation/transition table (duration + easing)

| Name / selector | Animates | Duration | Easing | file:line |
|---|---|---|---|---|
| `kimi-card-in` (tokens) | opacity, translateY 8px, scale .995 | used with base/slow | `--ease-out` | desktop `style.css:341-344` |
| `kimi-check-in` | scale .4→1.15→1 | (token-driven) | — | desktop `style.css:345-349` |
| `.ch-eyes` `kimi-eye-look` | translateX 0/±2px glance | **16s** | ease-in-out infinite | desktop `style.css:371-387` |
| `.ch-eye` `kimi-eye-blink` | scaleY 1→.12 | **11s** | ease-in-out infinite | desktop `style.css:374-392` |
| `.blink-now .ch-eye` `kimi-eye-blink-once` | scaleY 1→.1→1 | 0.24s | ease-in-out | desktop `style.css:400-406` |
| `#bar-divider` transition | transform translateX(−1.5px) scaleY(.5) | `--anim-leftbar-shrink` 200ms | linear | desktop `style.css:487-495` |
| `#bar-arrow` `leftbar-arrow` | arrow fly (matrix+translate) | `--anim-leftbar` 533.3ms | linear 1 forwards | desktop `style.css:496-511` |
| `#bar-arrow-expand` `leftbar-arrow-expand` | fly from left | 533.3ms | linear | desktop `style.css:514-529` |
| `#rbar-divider` transition | translateX(1.5px) scaleY(.5) | 200ms | linear | desktop `style.css:535-543` |
| `#rbar-arrow` `rightbar-arrow` | mirrored fly | 533.3ms | linear | desktop `style.css:544-559` |
| `#rbar-arrow-expand` `rightbar-arrow-expand` | mirrored fly | 533.3ms | linear | desktop `style.css:563-578` |
| `#p1` `nc-plus-spin` (hover) | rotate 0→90° + scale to 1.15 | `--anim-rive-spin` 416.7ms | linear 1 forwards | desktop `style.css:581-603` |
| `#af-p1` `folder-plus-spin` (hover) | rotate 0→90° + scale | 416.7ms | linear 1 forwards | desktop `style.css:606-628` |
| `.ui-spinner` JS `el.animate` | rotate 0→360° | **850ms** iterations ∞ | linear (default) | `app-ui/.../Spinner.vue:27-30` |
| `.ui-spinner--xs` arc | stroke-dasharray 67.7 / offset 45.9 | — | — | `Spinner.vue:67-70` |
| `.kw-dot--running::after` `kw-dot-pulse` | scale 1→2.7, opacity 1→0 | 1.4s | `--ease-out` infinite | `StatusDot.vue:55-66` |
| `.ctx-ring-fill` transition | stroke-dashoffset, stroke | 0.3s | ease | `ContextRing.vue:65-68` |
| `.ctx-ring--indeterminate .ctx-ring-fill` `ctx-ring-spin` | rotate 360° | `--duration-flash` 1200ms | linear infinite | `ContextRing.vue:72-80` |
| `.ui-progress-bar__indicator` `ui-progress-bar-travel` | translateX −100%→300% | `--duration-flash` 1200ms | `--ease-in-out` infinite | `ProgressBar.vue:39-55` |
| `.ui-skeleton` `ui-skeleton-breathe` | opacity .5↔1 | 1.2s | `--ease-in-out` infinite | `Skeleton.vue:14-26` |
| `.ui-dialog__overlay` `kimi-dialog-overlay-in` | opacity 0→1 | `--duration-base` 160ms | `--ease-out` | `Dialog.vue:177-191` |
| `.ui-dialog` `kimi-card-in` | entrance | `--duration-slow` 260ms | `--ease-out` | `Dialog.vue:192-203` |
| `.ui-dialog` (≤640px) `ui-dialog-sheet-up` | translateY 101%→0 | `--duration-slow` | `--ease-out` | `Dialog.vue:236-263` |
| `.ui-tip__bubble` transition | opacity | `--duration-fast` 120ms | `--ease-out` | `TooltipBubble.vue:277-280` |
| `.ui-pill` transition | background, color | `--duration-base` | `--ease-out` | `Pill.vue:46-47` |
| `.mention-tip` transition | opacity | `--duration-fast` | `--ease-out` | `app-ui/src/style.css:1272-1279` |
| `.mention-tip-media-spin` `mention-tip-media-rot` | rotate 360° | `--duration-slow` 260ms | linear infinite | `style.css:1662-1666` |
| `.mention-tip-spinner` `mention-tip-spin` | rotate 360° | `--duration-spin` 700ms | linear infinite | `style.css:1750-1756` |
| `.mention-tip-copy` transition | opacity, color, background | `--duration-fast` | `--ease-out` | `style.css:1447-1451` |
| `menu-pop` enter/leave | opacity, transform scale(.97) translateY(±2px) | base in / fast out | `--ease-out` | `app-components/src/lib/anchored-menu.css:20-37` |
| `composer-menu-pop` | opacity, scale(.97) translateY(±2px) | base in / fast out | `--ease-out` | `Composer.vue:4828-4850` |
| `sheet` (`BottomSheet`) | opacity; panel translateY(102%) | `--duration-slow` | `--ease-out` | `BottomSheet.vue:147-162` |
| `jump-pill` | opacity, translate | `--duration-base` | `--ease-out` | `JumpToBottomPill.vue:51-57` |
| `pill` (ConversationPane) | opacity, translate | 0.2s | ease | `ConversationPane.vue:1515-1522` |
| `diff-content` | opacity | `--duration-base` | `--ease-out` | `DiffView.vue:654-661` |
| `tree-collapse` | block-size, opacity, translateY(−3px) | base/fast | `--ease-out` | `FileTree.vue:261-280`; `DiffView.vue:500-515` |
| `dock-panel` enter/leave | opacity, translateY(`--motion-panel-shift`) scale(`--motion-panel-scale`) | base in / fast out | `--ease-out` | `ChatDock.vue:947-960` |
| `app-toast-top/bottom` | opacity, translateY(±6px); move transform | base in / fast out | `--ease-out` | `AppToasts.vue:206-238` |
| `app-toast-right` | opacity, transform | base in / fast out | `--ease-out` | `AppToasts.vue:237-241` |
| `apeek` (ApprovalCard) | opacity | `--duration-base` | `--ease-out` | `ApprovalCard.vue:613-620` |
| `afb` (ApprovalCard feedback) | grid-template-rows, opacity | `--duration-slow` | `--ease-out` | `ApprovalCard.vue:872-882` |
| `abtn` | opacity, translateY(4px) | `--duration-fast` | `--ease-out` | `ApprovalCard.vue:905-914` |
| `.settings-group>.row.row-highlighted` `settings-row-highlight` | bg + inset ring | `--duration-flash` 1200ms | `--ease-out` | `settings-common.css:41-55` |
| `AnnotationSection .section-expansion` | grid-template-rows 0fr↔1fr | `--duration-base` | `--ease-out` | `AnnotationSection.vue:24` |
| `AnnotationSection .section-heading svg` | transform rotate(90deg) | `--duration-base` | `--ease-out` | `AnnotationSection.vue:20` |
| `.mascot-canvas` transition | opacity 0→1 | 0.25s | ease | `KimiMascot.vue:169-172` |
| `.mascot-peek .eyes` transition | transform scaleY | `--duration-fast` | `--ease-out` | `KimiMascotPeek.vue:67-74` |
| `.mascot-peek.peek-enter .eyes` `peek-enter-blink` | scaleY 1→.08→1 | 0.24s delay .45s backwards | `--ease-in-out` | `KimiMascotPeek.vue:75-84` |
| `.gload-logo` `gload-pop` | entrance | 0.55s | `cubic-bezier(0.22,1,0.36,1)` both | `GlobalLoading.vue:119-151` |
| `.sr-land` | squash/stretch scale | 480ms | `cubic-bezier(0.3,1.5,0.5,1)` | `SessionRatingRow.vue:528-536` |
| `.sr-blink` | scaleY | 260ms | ease-in-out | `SessionRatingRow.vue:540-547` |
| `.sr-ring` | scale .45→1.45 + fade | 640ms | `--ease-out` forwards | `SessionRatingRow.vue:567-578` |
| `.sr-spark` | rotate/translate/fade | 600ms | `--ease-out` forwards | `SessionRatingRow.vue:584-598` |
| `.think.streaming .think-title` `think-breathe` | opacity | 1.6s | `--ease-in-out` infinite | `ThinkingBlock.vue:160-170` |
| `.working-indicator .wi-eyes` `wi-glance` | translateX glance | 2.4s | `--ease-in-out` infinite | `WorkingIndicator.vue:44,71-75` |
| `.wi-eye` `wi-blink` | scaleY | 2.4s | `--ease-in-out` infinite | `WorkingIndicator.vue:53,77-80` |
| `.wi-label` `wi-breathe` | opacity | 1.6s | `--ease-in-out` infinite | `WorkingIndicator.vue:63,81-85` |
| `.sr-fade` transition (ChatPane) | opacity | base | `--ease-out` | `ChatPane.vue:2094` |
| `.toc-directory` `toc-directory-in` | translate −space-1→0 | `--duration-fast` | `--ease-out` | `ConversationToc.vue:394-399` |
| `.composer-tip` `composer-tip-in` | entrance | `--duration-base` | `--ease-out` | `Composer.vue:3912,3943` |
| `.gen-title-dot` `gen-title-dot` | pulse | 0.9s | `--ease-out` infinite | `SessionRow.vue:1000,1008` |
| `.pp-row.flash` `pp-flash` | bg accent-soft→transparent | 1.2s | `--ease-out` | `ProvidersPanel.vue:310-315` |
| `.re-row.flash` `re-flash` | bg flash | 1.2s | `--ease-out` | `HostsPanel.vue:788-793` |
| `.se-locate`/`.ws-locate` `…-locate-fade` | locate flash | `--duration-flash` | `--ease-out` forwards | `PinnedSessionList.vue:754,756`; `WorkspaceGroup.vue:313`; `SessionListPanel.vue:1264` |
| `.dbg` `dbg-in` | opacity, scale(.85) | `--duration-base` | `--ease-out` | `DebugMenu.vue:177-184` |
| `.upd` `upd-in` | opacity, scale(.85) | `--duration-base` | `--ease-out` | `UpdateIndicator.vue:200-207` |
| `.app.macos-desktop .sidebar-toggle-btn` `sidebar-toggle-btn-in` | opacity 0→1 | 0.18s delay 0.12s backwards | `--ease-out` | `App.vue:2931,2946,2955` |
| `.ws-menu` `ws-pop`/`ws-pop-up` | opacity, translateY, scale(.99) | `--duration-base` | `--ease-out` | `ConversationPane.vue:1345,1352-1360` |
| `.ptb-tab.is-entering` `ptb-tab-enter` | opacity, translateY(space-1) | `--duration-base` | `--ease-out` | `PanelTabBar.vue:643-651` |
| `.ptb-tab.awaiting-permission::before` `browser-permission-breathe` | box-shadow rest↔peak | `--browser-permission-breathe-duration` 2.8s | `--ease-in-out` infinite | `PanelTabBar.vue:661,668-672` |
| `.browser-agent-dialog` `browser-agent-dialog-breathe` | halo box-shadow | 2.4s | `--ease-in-out` alternate infinite | `BrowserOverlayMenu.vue:576,584` |
| `.rc-device-refresh` `rc-device-refresh-spin` | rotate 360° | 700ms | linear infinite | `RemoteControlDeviceList.vue:289-293` |
| `.srow .run` `mRunPulse` | opacity 1↔.35 | 1.4s | ease-in-out infinite | `MobileSwitcherSheet.vue:519-525` |
| `.control-pointer` transition | transform | `--duration-base` | `--ease-out` | `BrowserControlSurface.vue:299` |
| `.control-held-ring` `control-hold` | scale .4→1 | `--duration-base` | `--ease-out` forwards | `BrowserControlSurface.vue:304,310` |
| `.control-ring` `control-click` | scale 1→2 + fade | `calc(slow×3)` | `--ease-out` forwards | `BrowserControlSurface.vue:305,313` |
| `.control-target` `control-target` | opacity 0→1 | `--duration-base` | `--ease-out` | `BrowserControlSurface.vue:306,314` |
| `.control-scan` `control-scan` | translateY sweep | `--browser-control-scan-duration` 1.1s | `--ease-in-out` forwards | `BrowserControlSurface.vue:307,315` |
| `.control-toolbar.blocked` `control-blocked` | danger pulse ×2 | `calc(slow×2)` | `--ease-out` | `BrowserControlSurface.vue:308,309` |
| `.control-spectrum` `control-spectrum` | conic rotate 360° | `--browser-control-glow-duration` 8s | linear infinite | `BrowserControlSurface.vue:274,312` |
| `.control-bloom`/`.control-line` transitions | opacity | `--duration-slow` | `--ease-out` | `BrowserControlSurface.vue:269,272` |
| `md-code-edges` transition | `@property` edge ratios | `--duration-slow` | `--ease-out` | `codeScrollbars.css:9-12` |
| `.md-code-scrollbar-thumb` transition | height/width/background | 120ms | ease-out | `codeScrollbars.css:30,33` |
| `.sidebar`/`--side-width-anim` | width | 0.28s | `cubic-bezier(0.4,0,0.2,1)` | `style.css:507` |
| `padding-left` app-panel | padding | 0.28s | `cubic-bezier(0.4,0,0.2,1)` | (grep'd transition) |
| `.terminal-panel` transition | height | `--duration-slow` | `--ease-in-out` | `App.vue:2975` |
| startup `.spinner` `kimi-screen-spin` | rotate 360° | (inlined) | linear | `screens.ts:204-207` |

### 2.3 The logo (Kimi Code mark) eye-blink system

- Sidebar logo SVG: `apps/desktop/src/renderer/components/Sidebar.vue:346` (`viewBox="0 0 32 28.2791"`),
  `.ch-eyes` group (`:356`) containing two `.ch-eye` paths (`:357-358`).
  Click-to-blink: `blinkOnce()` at `:306-314` toggles `.blink-now` for 300ms; bound `@click="onLogoClick"` (`:346`).
- Onboarding `BrandLogo.vue` uses the same classes (`.ch-eyes`/`.ch-eye`, `:51-53`) with
  `blinkOnce()` at `:14-22` and `@click="blinkOnce"` (`:38`). It is also the font-preview brand
  (`main.ts:103` provides `BrandLogo` under `FontPreviewBrandKey`), and a two-tile light/dark swap
  (`.bl-tile-light`/`.bl-tile-dark`, `:74-92`).
- Timing/keys: see §2.2 rows for `kimi-eye-*` (16s look, 11s blink, 0.24s once). Both
  `.ch-eyes`/`.ch-eye` are disabled under `prefers-reduced-motion` (`desktop style.css:393-396`).
- The animated sidebar-toggle glyph IDs (`#bar-divider`, `#bar-arrow`, `#bar-arrow-expand`) live in
  `packages/app-client/src/icons/kimi/left-panel.svg`, `left-panel-expand.svg`;
  `#rbar-*` in `right-panel.svg`, `right-panel-expand.svg`; `#p1` in `add-conversation.svg`;
  `#af-p1` in `folder-plus.svg`. `#bar-divider` `transform-origin: 9.3px 12px`;
  `#rbar-divider` `transform-origin: 14.7px 12px`; `#af-p1` `transform-origin: 18.4px 16.3px`.

### 2.4 Mascot (Rive)

`packages/app-components/src/KimiMascot.vue`: loads `@rive-app/canvas` + inline `mascot/kimi_avatar_default.riv`
(`:4,32-36`); inputs `light/dark` (`:7,26`), `hoverspace` (`:9,82`), trigger `click_avator` (`:8,86`).
Disabled entirely under reduced motion (`:30`). Static SVG fallback with radial gradient
`#117DFB → #449BFF(.759) → #77B6FF` (`:112-117`), body `#2389FF` (`:122`).

### 2.5 Reduced-motion overrides (exhaustive list)

Global kill-switch: `@media (prefers-reduced-motion: reduce) { *, *::before, *::after { animation-duration:.001ms !important; animation-delay:0 !important; animation-iteration-count:1 !important; transition-duration:.001ms !important } }`
(`apps/desktop/src/renderer/style.css:356-365`). Pseudo-elements are listed explicitly on purpose
(the running dots' pulse ring would otherwise keep ticking).

Per-file reduced-motion handling (each sets `animation: none`/`transition: none`):
`Spinner.vue:37`, `ContextRing.vue:81-85`, `Skeleton.vue:28-30`, `Markdown.vue:1324,1339`,
`codeScrollbars.css:50-52`, `WorkspaceGroup.vue:319`, `KimiMascot.vue:30,173-175`,
`KimiMascotPeek.vue:79-85`, `WorkingIndicator.vue:90-95`, `ToolDisclosure.vue:82`,
`BrowserFold.vue:72`, `SearchSessionsDialog.vue:318`, `SessionListPanel.vue:1208,1270`,
`BrowserTabTitleSetting.vue:381`, `FontSettingsPage.vue:679`, `SessionRatingRow.vue:600-605`,
`ConversationToc.vue:474`, `SwarmTool.vue:451`, `BrowserLiveEntry.vue:83`, `SessionRow.vue:799`,
`ModelPicker.vue:463`, `ActivityRun.vue:374`, `ThinkingBlock.vue:172-178`,
`BrowserSources.vue:394`, `SidebarSectionHeader.vue:127`, `ComposerMediaRail.vue:376`,
`Composer.vue:3953-3956`, `PinnedSessionList.vue:760,831`, `GlobalLoading.vue:155`,
`SettingsDialog.vue:1840`, `settings-common.css:56-63`, `PanelTabBar.vue:672-674`,
`ApprovalCard.vue:918-926`, `RemoteControlDeviceList.vue:464-468`,
`BrowserOverlayMenu.vue:702-707`, `MobileSettingsSheet.vue:574-580`,
`AnnotationSection.vue:25`, `MediaThumb.vue:413`, `QuestionCard.vue:40`, `screens.ts:205-207`.
JS-level gates: `usePageTitle.ts:133` (no ticker), `usePointerDragSession.ts:137`,
`useTranscriptScroll.ts:54`, `scrollController.ts:160`, `browserControlPresentation.ts:33`,
`browserAnnotationHost.ts:156` (0ms), `browserOverlayDialog` (`BrowserOverlayMenu.vue:159,246`),
`MobileSettingsSheet.vue:95`, `SettingsDialog.vue:271`, `SessionRatingRow.vue:66`,
`SessionListPanel.vue:575` (smooth→auto), `QuestionCard.vue:40`, `ApprovalCard.vue:64`.

### 2.6 `@property` registrations (animatable custom props)

`--markdown-edge-top/bottom/left/right` (`markdown-tokens.css:1-23`); `--sw-edge-top/bottom`
(`SwarmTool.vue:412-420`); `--preview-w` (`panel/PanelTabs.vue:565-569`).

---

## 3. ICONS

### 3.1 `packages/app-client/src/icons/icons.ts` (1002 lines)

- **Imports:** 476 `~icons/*` import statements across **four** collections:
  `~icons/kimi/` ×210, `~icons/material-icon-theme/` ×138, `~icons/ri/` ×78, `~icons/tabler/` ×78
  (some kimi SVGs imported twice — once as component, once `?raw`).
- **`IconName`** union: `icons.ts:491-730` — 240 members (see full list below).
- **`IconSize = 'sm' | 'md' | 'lg'`** (`:732`).
- **`SIZE_PX: { sm:14, md:16, lg:20 }`** (`:734`).
- **`interface IconEntry { component; svg }`** (`:736-739`); `entry()` builder (`:741-743`).
- **`ICONS: Record<IconName, IconEntry>`** map (`:745-986`).
- **`getIcon(name)`** → `ICONS[name]` (`:988-990`).
- **`applySize(svg, px)`** strips `width`/`height` and injects `class="kw-icon" width=px height=px aria-hidden="true"` (`:992-996`).
- **`iconSvg(name, size='md')`** returns sized raw SVG string (`:998-1002`).

Full `IconName` list (240, in source order):
`volume-off, volume, plus, chat-new, calendar-close, calendar-schedule, calendar-todo,
tab-close-others, tab-close-right, tab-close, tabs-close-all, close, check, circle-check,
circle-check-filled, circle-empty, key-arrow-down, key-arrow-left, key-arrow-right, key-arrow-up,
key-backspace, key-command, key-control, key-enter, key-option, key-plus, key-shift, key-tab,
checkbox-checked, state-open, state-done, archive, browser, at, pointer, shape-square, shape-circle,
line, arrow-up-right, highlight, typography, grid-dots, blur, eraser, redo, screenshot, search,
session-info, copy, text-wrap, text-wrap-disabled, list-numbers, refresh, link, external-link, pip,
download, map-pin, camera, microphone, bell, printer, zoom-scan, crosshair, history, undo, send,
image, settings, sliders, light-mode, dark-mode, follow-system, log-in, log-out, hand, full-access,
shield-question, side-chat, chevron-down, chevron-right, chevron-left, chevron-up, arrow-up,
arrow-down, arrow-right, arrow-left, minus, microscope, flask, panel-collapse, panel-collapse-right,
panel-expand, panel-expand-right, expand, collapse, list, view-switch, tree-view, sort, grip,
session-admin, folder, folder-closed, folder-jump, folder-plus, folder-solid, folder-tree,
folder-symlink, file, file-symlink, file-diff, file-text, file-edit, file-plus, file-off, attachment,
image-off, eye, eye-off, code, terminal, server, device-desktop, device-mobile, device-rotate,
pencil, tool, glob, globe, translate, check-list, mcp, plugin, skill, bolt, keyboard, trash, git-fork,
git-merge, git-pull-request, message, mail, user, info, help-circle, alert-triangle, clock,
tab-new-right, browser-pointer, robot, sparkles, sparkling, tower, gen-title, histogram, music,
emoji, target, pause, play, power, pin, stop, star, star-outline, unpin, dots-horizontal, model,
thinking, ft-typescript, ft-javascript, ft-vue, ft-svelte, ft-astro, ft-python, ft-ruby, ft-go,
ft-rust, ft-java, ft-jar, ft-kotlin, ft-scala, ft-swift, ft-c, ft-h, ft-cpp, ft-csharp, ft-php,
ft-console, ft-powershell, ft-command, ft-database, ft-graphql, ft-prisma, ft-html, ft-xml, ft-svg,
ft-css, ft-sass, ft-less, ft-json, ft-yaml, ft-toml, ft-editorconfig, ft-markdown, ft-mdx, ft-lua,
ft-r, ft-dart, ft-zig, ft-makefile, ft-cmake, ft-diff, ft-proto, ft-file, ft-log, ft-pdf, ft-image,
ft-audio, ft-video, ft-zip, ft-font, ft-exe, ft-dll, ft-npm, ft-pnpm, ft-yarn, ft-docker, ft-git,
ft-readme, ft-license, ft-tsconfig, ft-jsconfig, ft-eslint, ft-prettier, ft-vite, ft-vitest, ft-webpack`.

Notable alias mappings (`:745-986`): `plus`→KimiAdd, `chat-new`→KimiAddConversation,
`settings`→KimiSetting, `log-in`/`log-out`→KimiSignIn/SignOut, `check-list`→KimiTodo,
`message`→KimiComment, `dots-horizontal`→KimiMore, `sparkles`→KimiTask, `pointer`→TablerPointer,
`state-open`→TablerCircleDashed, `state-done`→TablerCircleCheck, `tree-view`→RiNodeTree,
`folder`→KimiFolderOpen / `folder-closed`→KimiFolder, `folder-solid`→RiFolderFill,
`bolt`→RiFlashlightLine, `sparkling`→RiSparklingLine, `pin`/`unpin`→RiPushpinLine/RiUnpinLine,
`star`/`star-outline`→RiStarFill/RiStarLine, all `ft-*`→material-icon-theme.

### 3.2 `~icons/kimi/*` SVG collection — 109 files

`packages/app-client/src/icons/kimi/`:

```
add-conversation add archive arrow-down arrow-left arrow-right arrow-up at browser-pointer
browser check checkbox-checked chevron-down chevron-right chevron-up circle-check-filled
circle-check circle-empty clip clock close collapse comment copy dark-mode download edit
expand file-text file folder-jump folder-open folder-plus folder-tree folder follow-system
full-access gen-title globe grip hand histogram image-failed image info key-arrow-down
key-arrow-left key-arrow-right key-arrow-up key-backspace key-command key-control key-enter
key-option key-plus key-shift key-tab keyboard left-panel-expand left-panel light-mode link
list mail mcp microscope minus model more music pause pencil pin-to-top play plugin power
question refresh right-panel-expand right-panel robot screenshot search send server
session-info setting shield-question side-chat sign-in sign-out skill sliders stop
tab-close-others tab-close-right tab-new-right target task terminal thinking todo translate
trash undo unpin-from-top user view-switch warning
```

Collection is registered as `kimi: FileSystemIconLoader(iconsDir)`
(`packages/vite-preset/src/index.ts:57-64`); the `?raw` raw-export behavior is added by
`rawIconPlugin` (`:29-46`); the module type is declared in
`packages/vite-preset/src/icons.d.ts` and `packages/app-composer/src/icons.d.ts`.

### 3.3 `~icons/ri/*` — 25 Remix Icon sources

`braces-line, calendar-close-line, calendar-schedule-line, calendar-todo-line, code-line,
emotion-line, external-link-line, eye-line, eye-off-line, file-add-line, flashlight-line,
folder-fill, git-fork-line, git-merge-line, git-pull-request-line, node-tree, pushpin-line,
sort-desc, sparkling-line, star-fill, star-line, tools-line, unpin-line, volume-mute-line,
volume-up-line`.

### 3.4 `~icons/tabler/*` — 38 Tabler sources

`adjustments-horizontal, arrow-forward-up, arrow-up-right, bell, blur, camera, chevron-left,
circle, circle-check, circle-dashed, copy-x, crosshair, device-desktop, device-mobile,
device-mobile-rotated, eraser, file-diff, file-symlink, flask, folder-symlink, grid-dots,
highlight, history, line, list-numbers, map-pin, microphone, paperclip, picture-in-picture,
pointer, printer, refresh, square, square-x, text-wrap, text-wrap-disabled, tower, typography,
zoom-scan`.

### 3.5 `~icons/material-icon-theme/*` — file-type sources (138 imports)

`astro, audio, c, cmake, command, console, cpp, csharp, css, dart, database, diff, dll, docker,
document, editorconfig, eslint, exe, font, git, go, graphql, h, html, image, jar, java,
javascript, jsconfig, json, kotlin, less, license, log, lua, makefile, markdown, mdx, npm, pdf,
php, pnpm, powershell, prettier, prisma, proto, python, r, readme, ruby, rust, sass, scala,
svelte, svg, swift, toml, tsconfig, typescript, video, vite, vitest, vue, webpack, xml, yaml,
yarn, zig, zip` (mapped to the `ft-*` names; some are also used for tree/file-type detection).

### 3.6 `app-ui` `Icon.vue` + resolver

`packages/app-ui/src/components/ui/Icon.vue` (29 lines): injects `IconResolverKey`
(default `() => undefined`), computes `resolve(props.name)`, renders `<component :is="comp"
class="kw-icon" :width="px" :height="px" :aria-label="label" :aria-hidden="label ? undefined : true">`.
`px = SIZE_PX[size]`.

`packages/app-ui/src/icons.ts` (9 lines) is the shared contract:
`IconResolverKey: InjectionKey<(name) => Component | undefined> = Symbol('IconResolver')`;
`SIZE_PX = { sm:14, md:16, lg:20 }`; `type IconSize = keyof typeof SIZE_PX`.
Provider wires it in `apps/desktop/src/renderer/main.ts:102`:
`app.provide(IconResolverKey, (name) => getIcon(name as IconName)?.component)`.

The `.kw-icon` primitive style (`display:inline-block; flex:none; vertical-align:-0.15em`) is
`apps/desktop/src/renderer/style.css:200-210`.

`packages/app-composer/src/shared/icons.ts` is a parallel small registry (17 names) for composer
pills/mentions, re-exporting `iconSvg`; `features/mention/icons.ts` builds mention glyphs from it.

---

## 4. FONTS & TYPOGRAPHY

### 4.1 Bundled fonts — `packages/app-core/src/lib/bundledFonts.ts`

`BUNDLED_FONTS` (three variable families, `:3-31`):

| family | label | kind | weight range |
|---|---|---|---|
| `Schibsted Grotesk Variable` | Schibsted Grotesk | sans | 400–900 |
| `Noto Sans SC Variable` | Noto Sans SC | sans | 100–900 |
| `JetBrains Mono Variable` | JetBrains Mono | mono | 100–800 |

Helpers: `getBundledFont(family)` alias-resolves (`:33-36`); `bundledFontsOfKind(kind)` (`:38-40`).

### 4.2 Bundled-font loading — `packages/app-core/src/composables/loadBundledFonts.ts`

`LOADERS` (`:1-13`): imports `@fontsource-variable/schibsted-grotesk/wght.css` + `wght-italic.css`;
`@fontsource-variable/noto-sans-sc/wght.css`; `@fontsource-variable/jetbrains-mono/wght.css` +
`wght-italic.css`. `loadBundledFont(family)` memoizes and warms via `document.fonts.load('1em "family"')`
(`:17-33`); `loadBundledFonts(families)` fans out (`:35-37`).

### 4.3 Font prefs — `packages/app-core/src/composables/useFontPrefs.ts`

Targets `ui | transcript | code | terminal` (`:4,16`); `FontMode = same|system|kimi|custom` (`:6`);
follows: `transcript→ui`, `terminal→code` (`:17`). Constants `FONT_SIZE_MIN=9`, `MAX=32`,
`FONT_FAMILIES_MAX=16` (`:19-21`); default mode `kimi` (`:23`).
`KIMI_CODE_FAMILIES` (`:41-46`): ui/transcript = `[Schibsted Grotesk Variable, Noto Sans SC Variable]`;
code/terminal = `[JetBrains Mono Variable]`.
`TARGET_VARS` (`:151-156`) maps each target to CSS vars:
`ui → --user-font-ui/--base-font`; `transcript → --user-font-transcript/--user-transcript-size`;
`code → --user-font-mono/--user-code-size`; `terminal → --user-font-terminal/--user-terminal-size`.
`quoteFontFamily` (`:160-164`) quotes non-keyword families and expands `ui-monospace` to the
mono stack. `fontCssVars` (`:166-172`) produces `[name, value]` pairs; only `terminal` writes a size.
`applyFontPrefs` (`:190-201`) writes/removes properties on `document.documentElement.style` and
calls `loadBundledFonts`. Persisted under `kimi-web.fonts` (`:56`), synced across tabs (`:212-214`).
Sanitization caps family length to 100 chars, strips `"`/`\` (`:74-78`), and normalizes
`-apple-system`→`system-ui`.

### 4.4 System-font detection — `defaultFontFamilies.ts` + `useLocalFonts.ts`

`defaultFontFamilies.ts`: `SYSTEM_STACK_VARS` (`:7-12`) → `--font-ui-system` / `--font-mono-system`;
`fontFamilyKind()` (`:20-26`); `parseFontFamilyList()` (`:28-35`); canvas probe text
`'mmmmmmmmmmlli WQ@#0123'` (latin) / `'永和九年岁在癸丑暮春之初'` (cjk) (`:15-18`);
`resolvePrimaryFontFamilies()` (`:48-59`); `readSystemFontFamilies()` (`:61-73`).
`useLocalFonts.ts`: uses the Local Font Access API `queryLocalFonts()` (`:40-71`), tracks
`state: idle|querying|ready|unavailable` (`:3`), prefers upright style faces (`:36-38,62`),
gated by `navigator.permissions.query({name:'local-fonts'})` (`:77-87`).

### 4.5 Font metadata parsing — `fontMetadata.ts`

`parseFontNames(buffer)` reads the `name` table (`:24-69`), decoding records ids 1/6/16/19,
mapping platform/encoding/language, capping text at 240 (id 19) / 160 chars.
`localeScore` ranks candidate languages vs locale (`:71-83`); `fontMetadataText()` selects the
display/sample name (`:85-90`); `readFontMetadata(blob, postscriptName?)` handles TTC/OTF/WOFF
container headers and picks the collection face (`:92-126`).

### 4.6 `boot.js` font var writing — `apps/desktop/src/renderer/public/boot.js`

Pre-paint script (runs before the app bundle). Reads `kimi-web.color-scheme` → sets
`dataset.colorScheme`; `kimi-web.font-scale` (maps legacy `xxlarge`→`xlarge`, migrates
`kimi-web.ui-font-size` px→step) → `dataset.fontScale`; then `kimi-web.fonts` JSON → writes
`--user-font-*` and `--user-terminal-size` on `documentElement.style`, replicating the
`fpMode`/`fpFamilies`/`fpList` logic from `useFontPrefs.ts` including the `kimi` fallback families
(`Schibsted Grotesk Variable, Noto Sans SC Variable` / `JetBrains Mono Variable`) and the
`same`-follow resolution for transcript/terminal. Everything is wrapped in try/catch.

### 4.7 Type-scale tokens

See §1.10 for the full `--ui-*`/`--md-*`/`--text-*` ramp and `.text-ui-*`/`.text-md-*`
utility classes. `body` base font is `var(--sans)` at `var(--ui-font-size)`, weight 400,
line-height 1.6, `font-optical-sizing:auto`, antialiased (`desktop style.css:321-338`).
`b/strong` are pinned to `--weight-medium` (not UA `bolder`, `desktop style.css:51-57`);
code disables ligatures (`desktop style.css:213-220`).

---

## 5. i18n KEY MAP

### 5.1 Structure — `packages/app-i18n/src`

- `index.ts` re-exports `createKimiI18n` + `KimiI18nKey`.
- `createKimiI18n.ts`: `messages = { en, zh }` (`:5`); `detect()` (`:9-18`) reads
  `localStorage['kimi-locale']` (`:7`), else `navigator.language` startsWith `zh` → `zh`, else `en`;
  `createKimiI18n({locale})` builds vue-i18n with `legacy:false`, `fallbackLocale:'en'`,
  `warnHtmlMessage:false` (`:22-31`). Type `KimiI18n` (`:20`).
- `KimiI18nKey.ts`: `KimiI18nApi { t(key, params?), locale? }` (`:4-7`);
  `KimiI18nKey: InjectionKey<KimiI18nApi> = Symbol('KimiI18n')` (`:9`); `useKimiI18n()` injects,
  falls back to `useI18n()`, else identity `t = (key) => key` (`:11-25`).
- `browser.ts`: re-exports only `browserEn`/`browserZh` (`:1-2`).
- `locales/en.ts` (87 lines): default-exports one object with 42 namespaces, each imported from
  `locales/en/<ns>.ts`. Same layout under `locales/zh/`.

### 5.2 Interpolation, plurals, escaping conventions

- **Interpolation:** `{name}` braces (vue-i18n). Examples: `sidebar.allPinned: '{count} conversations pinned'`,
  `header.changed: '{n} changed'`, `conversation.compactedTokens: ' ({before} → {after} tokens)'`.
- **Pluralization:** pipe-separated `singular | plural` with `{count}`/`{n}`
  (vue-i18n v9 `t('…', n)`). Examples: `composer.pastedTextLines: '{n} line | {n} lines'` (`composer.ts:63`),
  `composer.pastedTextChars` (`:64`), `tools:*` counts (`tools.ts:20-38`), `conversation.turnFiles.titleOne/Other`.
- **Special chars:** apostrophes escaped as `\'` (`settings.hosts.deleteMessage`); `@` escaped as
  `{'@'}` (e.g. `settings.hosts.targetHint: "user{'@'}host…"`); HTML allowed via `warnHtmlMessage:false`
  (`<kbd>` used in `composer.placeholderRunning*`).

### 5.3 Namespace leaf-key counts (en, approx.)

| Namespace | keys | Namespace | keys |
|---|---|---|---|
| tools | 741 | header | 39 |
| settings | 389 | filePreview | 36 |
| browser | 279 | model | 31 |
| conversation | 145 | app | 30 |
| sidebar | 139 | commands | 27 |
| providers | 136 | devices | 26 |
| workspace | 126 | tasks | 25 |
| login | 87 | browserReference | 24 |
| panel | 79 | onboarding | 23 |
| warnings | 74 | fileTree | 22 |
| status | 74 | terminal | 20 |
| inspector | 70 | mention | 18 |
| composer | 70 | mobile | 17 |
| shortcuts | 53 | diff | 12 |
| admin | 53 | mediaPreview | 11 |
| remoteControl | 43 | common | 10 |
| approval | 42 | sideChat | 9 |
| | | question | 9 |
| | | selection | 6 |
| | | account | 6 |
| | | serverAuth | 5 |
| | | theme | 4 |
| | | layout | 3 |
| | | thinking | 2 |
| | | sessions | 1 |

### 5.4 UI-critical namespace key listings

**common** (`common.ts`): confirm, cancel, close, dismiss, loading, copy, decrease, increase,
errorBoundaryTitle, errorBoundaryRetry.

**app** (`app.ts`): connecting(+StageAuth/Server/Config/Sessions/Session), connectingRetrySuffix,
connectingIssueNetwork/Timeout/Api/Unknown (Title+Message), externalLinkOpenFailed(Title/Message/Copy/Copied),
screenshotSaveFailed(Title/Message), menuFile/Edit/View/Help, applicationMenu, quitConfirm*.

**sidebar** (`sidebar.ts`, 139): sessionsHeader, workspaces, viewSwitcher/viewGroup/viewFlat/viewGrouped,
sortGroup/sortManual/sortRecent, sessionAdmin, collapseAll/expandAll, newChat, newWorkspace,
newWorkspaceNeedsConnection, dropToAddWorkspace, options, rename, genTitle(+Unavailable), setEmoji,
sessionEmojiTitle, removeEmoji, randomEmoji, searchEmoji, recentEmojis, noEmojiResults,
emojiGroup{Faces,Nature,Food,Activity,Objects,Symbols}, copyPath, copySessionId, copied, copyFailed,
archive, archiveToast{Undo,Mid,Settings,Tail}, tabOpen/tabDone/tabWorkspaces, complete, markDone,
markUnread, markRead, reopen, noDoneSessions, noOpenSessions, completeToastLead, reopenToastLead,
fork, reload, export, pin, unpin, pinned(+Options/SessionsGroup/DisplayCompact/DisplayWorkspace),
collapsePinned/expandPinned, collapseProjectsSection/expandProjectsSection,
collapseSessionsSection/expandSessionsSection, resizePinnedAria, delete(+ConfirmTitle/Message/Button/Toast),
removeWorkspace, signOut, notSignedIn, signIn, defaultUserName, upgradeMembership, logoutConfirm*,
language, backendTitle, noSessions, allPinned, showMore, loadMore, showLess, loadingMore,
collapseSidebar/expandSidebar, search(+Placeholder/Hint/HintSelect/HintOpen/HintClose/Clear/NoResults/Empty),
update*, forcedUpgrade*, rc* (SelectDevice/CurrentDevice/Connectable/Unavailable/Online/Offline/DevicesLoadFailed),
openDirectoryAria, openDirectoryFailed.

**conversation** (`conversation.ts`, 145): jumpToLatestAria, backToBottom, toc, historyPrevious/Next,
newMessages, loading, starting, requesting, working(+Retry), steer*(Sending/Waiting/Injected/Unread/Read/
WaitingTooltip/InjectedTooltip), emptyWorkspaceHint, switchWorkspace, recentSessions, viewMoreSessions,
sessionAdminTooltip, addWorkspace, moreWorkspaces, pickFolder, compacting, compactedPlain/Auto/Tokens,
viewSummary, undo(+Tooltip/Confirm/ne), forkFromHere, turnInterrupted/Failed/FailedMaxSteps/Resume/ResumeText,
sessionRating* (Question/Bad/Fine/Good/Thanks/Undo), yesterday, loadOlder, loadingOlder, widenTable,
restoreTableWidth, copyTable(+Selection/As/WholeTable), selectTableColumn, copyPath, revealInFolder,
openWith, openInDefaultApp, openLinkExternally, openLinkInSidebar, wrapCode/unwrapCode,
showLineNumbers/hideLineNumbers; nested: `cron` (fired/missed/job/oneShot/coalesced/missedCount/
finalDelivery/expand/collapse), `fold` (worked/workedUnknown), `turnFiles` (titleOne/Other/more/moreOne/
showLess/diffUnavailable/rebuilding/openFile), `goal` (continuation/bubble/showPrompt/hidePrompt),
`notification` (sentBy/senderShort/outputFileLabel/taskIdLabel/timeLabel/bodyLine/reason/userStopped/
statusTitle/status/groupTitle/copyPath/copied/rawPayload/outputTruncated/question/fields),
`userMessage` (expand/collapse), `search` (placeholder/searching/results/resultsCapped/noResults/previous/next/close).

**composer** (`composer.ts`, 70): inputLabel, placeholder, commandArgumentHint, send, continue,
queueLabel, placeholderRunning(+Mobile/Steer/SteerMobile), runningSteerTip*(Lead/Settings/Tail/Dismiss),
starting, queuePending/Steer/SteerMobile, queueDragTitle, editQueued, queuedAttachments,
attachmentImage/Video, imagesAndVideos, mentionNamed, attachmentOpenUnsupported, dropToAttach,
remove(+Named), mediaAttachments, uploading, uploadFailed, addMenu, addFiles(+Desc), addScreenshot(+Desc),
screenshotFailed, screenshotSessionGone, addGoalDesc, addPlanDesc, addSwarmDesc, addTowerDesc, noCommands,
slashSheetTitle, slashSearchPlaceholder, mentionSheetTitle, mentionSearchPlaceholder,
addSlash(+Desc), addMention(+Desc), interrupt(+Confirm/Title), expandTitle, collapseTitle,
thinkingSuffix(+Effort), noArgCommand, localFolderOnRemote, pastedText* (Lines/Chars/View/Title/Copied/
Save/DiscardTitle/DiscardMessage/Discard).

**settings** (`settings.ts`, 389): title, close, tabs{general,browser,agent,account,providers,hosts,
remoteControl,advanced,archived,shortcuts,plugins,lab}, hosts{…~50}, lab{…}, plugins{…},
appearance, backTo, fonts, notifications(+Enabled/Hint/Sound/Hint/Denied/Title/…),
notifyQuestionTitle/ApprovalTitle/Fallback/QuestionFallback/ApprovalFallback, account, signedIn,
signedOutHint, planUsage{…}, colorSchemeHint, appIcon(+Hint/Default/Black),
uiFontSize(+Hint/Small/Medium/Large/Xlarge), uiFont(+Hint), transcriptFont(+Hint), codeFont(+Hint),
terminalFont(+Hint), fontPreview(+Caption/UiSessionOne/UiSessionTwo/UiSessionLanding/ApolloGo/Landed/Copy/Crater),
fontRemoveFamilyTooltip, fontsKimiCode, fontOrigin* (BuiltIn/SystemDefault/Installed/Manual),
fontSystemUi + per-script design tokens.

**shortcuts** (`shortcuts.ts`, 53): `actions` object with 23 entries (nextPanelTab, previousPanelTab,
summonApp, captureScreenshot, newSession, closeSessionView, searchSessions, archiveSession,
toggleSideChat, toggleSidebar, toggleRightPanel, openFolder, openInDefaultApp, openSettings,
toggleTerminal, openDiffTab, toggleFilesPanel, sidebarTabOpen/Done/Workspaces, selectPrevSibling/
NextSibling, send, newline — each `{label, desc}`); searchPlaceholder, unassigned, unassign, edit,
reset, resetAll, recording, invalid, notGlobal, globalTaken, channelDisabled, reserved,
reservedSteer, reservedFind, conflict, keys{shift,command,option,control,enter,backspace,tab,plus,
arrowUp/Down/Left/Right}.

**panel** (`panel.ts`, 79): compactionUnavailable, terminalRestoreFailed, closeOthers, closeToRight,
closeAll, tabs{diff,file,files,turnDiff,compaction,agent,term,browser,inspector}, inspector{count,
pause,resume,clear,download,allSources,sourceClient,allSessions,allAgents,search,errorsOnly,follow,
typesHint,heartbeat,heartbeatHint,empty,emptyFiltered,copy,copied,closeDetail,http{…~40}}, newTab,
closeTab, expand, collapse, hide, openPanel, launcherAria.

**browser** (`browser.ts`, 279): saveDialog{download,screenshot}, permissionPending,
beforeUnload{title,message,stay,leave}, pageDialogs{…}, dialogRecords{…}, records{searchHistory,
searchDownloads,noResults,today,yesterday}, sites{…}, control*(Paused,Unknown,OverlayRunning,
OverlayPaused,OverlayUnknown,Elapsed,Takeover,TakeoverHint,Pointer,Typing,Key,Scroll,ActivityTarget,
Activities{reading,inspecting,capturing,clicking,hovering,typing,pressing,selecting,checking,
scrolling,dragging,navigating,waiting,answering}), controlledTab, controlOutOfView, forkTabsFailed,
ariaLabel, navigationAria, back, forward, reload, menuButton, openInDefaultBrowser,
menu{…}, find{…}, device{…}, settings{searchEngine…userAgent*~30}, downloads{…}, history{…},
tabMenu{…}, addressAria, addressPlaceholder, clearData(+Title/Message/Confirm), unavailable,
invalidAddress, loadFailed, retry, empty{…}.

**approval** (`approval.ts`, 42): browserDetails, allowOp, opVerb{…}, field{…}, title{…},
subagentBadge, danger, searchQueryLabel, searchScope, feedbackPlaceholder, approve, approveSession,
reject, feedback(+Submit/Cancel), approvePlan, revise, rejectAndExit, expandPlan, collapsePlan.

**question** (`question.ts`, 9): back, nextQuestion, otherLabel, otherPlaceholder, submit, dismiss,
minimize, expand, hint.

**tasks** (`tasks.ts`, 25): copy, fieldOutput, copied, stop, dockTasks, dockBash, dockSubagent,
todoProgressTitle, stateDone, stateFail, stateCancelled, running, closePanel, openPanel,
timingRunning, timingDone, emptyTasks, emptyTodo, openDetail, toBackground, collapse, expand,
transcriptLoadError, copyCommand, copyOutput.

**header** (`header.ts`, 39): openInEditor(+Short), openInApp, chooseOpenApp, copyAll,
copyFinalSummary, copied, lastUsed, copyPath, changed, gitTooltip, detached, openPr, options,
copySessionId, pinSession/unpinSession, renameSession, forkSession, archiveSession, markSessionDone,
reopenSession, exportSession, reloadSession, sessionReloaded, devBadge, sessionInfo(+ many
sessionInfo* subkeys, primary/changes/noChanges/loading/openedTabs/availableTabs/more).

**theme** (`theme.ts`, 4): colorSchemeLabel, light('Moon bright'), dark('Moon dark'), system.

**mention** (`mention.ts`, 18), **selection** (`selection.ts`, 6), **sideChat** (`sideChat.ts`, 9),
**terminal** (`terminal.ts`, 20), **diff** (`diff.ts`, 12), **fileTree** (`fileTree.ts`, 22),
**filePreview** (`filePreview.ts`, 36), **mediaPreview** (`mediaPreview.ts`, 11),
**warnings** (`warnings.ts`, 74), **commands** (`commands.ts`, 15), **onboarding** (`onboarding.ts`, 5),
**layout** (`layout.ts`, 3), **thinking** (`thinking.ts`, 2), **sessions** (`sessions.ts`, 1: `justNow`),
**status** (`status.ts`, 74), **model** (`model.ts`, 31), **providers** (`providers.ts`, 136),
**devices** (`devices.ts`, 26), **mobile** (`mobile.ts`, 17), **admin** (`admin.ts`, 53),
**remoteControl** (`remoteControl.ts`, 43), **workspace** (`workspace.ts`, 126),
**account** (`account.ts`, 6), **serverAuth** (`serverAuth.ts`, 5), **browserReference**
(`browserReference.ts`, 24) — key lists captured in the grep output for each file.

---

## 6. THEMING ASSETS

### 6.1 Favicon pipeline

**(a) Dynamic canvas favicon** — `packages/app-client/src/composables/usePageTitle.ts` (178 lines):

- `CANVAS_SIZE = 64` (`:16`), `GLANCE_MAX_PX = 6.5` (`:17`).
- `FAVICON_KEYFRAMES` (`:19-25`): 5 poses — `center` (glance 0, blink 1, fg 2800ms / bg 6000ms),
  `left` (−1, 1, 500/1000), `right` (1, 1, 500/1000), `center` (0, 1, 360/1000),
  `blink` (0, 0.15, 140/1000).
- `drawFaviconPose(ctx, glance, blink)` (`:54-71`): clears, fills `#1783FF` rounded rect
  (2,12,60×40,r10), draws two white eyes (5px wide, height `max(2, 16×blink)`, shifted by
  `glance×6.5px`).
- `prerenderFaviconFrames()` (`:73-95`) renders each pose to a PNG data URL.
- `usePageTitle()` (`:97-178`) sets `document.title`, then (in the web shell only, not the desktop
  bridge) swaps `link[rel~="icon"]` href on a timer; honors `prefers-reduced-motion` (`:131-149`),
  and stretches intervals when `document.hidden` (background). Restores/removes the link on unmount.

Used at `apps/desktop/src/renderer/App.vue:332` (`usePageTitle({ title: desktopBridge ? 'Kimi Code' : client.documentBaseTitle })`).

**(b) Favicon ink detection** — `packages/app-core/src/lib/faviconInk.ts`:
`classifyFaviconPixels` (`:30-59`) samples a 32×32 image and returns `'dark' | 'light' | null`
based on luminance/alpha/chromatic thresholds; `readFaviconInk` (`:91-98`) caches 256 verdicts and
skips `prefers-color-scheme`-adaptive inline SVGs. Consumed by
`packages/app-ui/src/components/ui/Favicon.vue` (`ui-favicon[data-ink]` applies
`--favicon-dark-ink-filter`/`--favicon-light-ink-filter`, `:22-23`).

**(c) Static favicon** — `apps/desktop/src/renderer/public/favicon.ico`; linked
`<link rel="icon" href="/favicon.ico" sizes="64x64">` (`index.html:5`).
Browser-tab favicons resolved via `apps/desktop/src/renderer/lib/browserFavicons.ts`
(host→favicon map, 30s refresh) + `apps/desktop/src/main/browser/browser-favicon.ts`.

### 6.2 App-icon set (Dock / "open in" app icons)

`apps/desktop/src/renderer/assets/app-icons/` (21 PNGs):
`arc, brave, chrome, cursor, edge, explorer, finder, firefox, ghostty, git-bash, iterm2, kitty,
preview, safari, terminal, vscode-insiders, vscode, warp, windows-terminal, xcode, zed`.
Imported and mapped in `apps/desktop/src/renderer/lib/nativeOpenIn.ts:5-…` and surfaced through
`App.vue:111,513` (`openInAppIcon`). The "Dock icon" setting (Default/Black) is
`settings.appIcon*` and the icon-tool pipeline is `scripts/icon-tools/build-brand-icons.mjs`
(builds from `KIMI CODE LOGO/` + `apps/desktop/build/`, continuous-corner squircle mask,
`ICON_CORNER_RATIO = 0.26`).

### 6.3 `boot.js` — `apps/desktop/src/renderer/public/boot.js`

Loaded synchronously in `<head>` (`index.html:10`) BEFORE the app bundle. Responsibilities:
(1) `dataset.colorScheme` from `kimi-web.color-scheme`; (2) `dataset.fontScale` from
`kimi-web.font-scale` (maps `xxlarge`→`xlarge`, migrates legacy `kimi-web.ui-font-size` px→step
using ≤13/≤15/≤17 thresholds, default medium); (3) writes font CSS vars `--user-font-ui/--base-font`,
`--user-font-transcript/--user-transcript-size`, `--user-font-mono/--user-code-size`,
`--user-font-terminal/--user-terminal-size` from `kimi-web.fonts`, replicating the
mode/families resolution from `useFontPrefs.ts`. Wrapped in try/catch.

### 6.4 HTML metas — `apps/desktop/src/renderer/index.html`

- `<meta name="color-scheme" content="light dark">` (`:7`).
- `<meta name="theme-color" content="#ffffff" media="(prefers-color-scheme: light)">` (`:8`).
- `<meta name="theme-color" content="#121212" media="(prefers-color-scheme: dark)">` (`:9`).
- `<meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1, viewport-fit=cover, interactive-widget=resizes-content">` (`:6`).
- `<link rel="icon" href="/favicon.ico" sizes="64x64">` (`:5`), `<title>Kimi Code</title>` (`:11`).
- `<html lang="en">` (`:2`).

`applyColorScheme` rewrites the theme-color metas at runtime (`useAppearance.ts:44-56`):
pinned scheme writes the resolved hex to BOTH metas; `system` restores the per-`media` values.

### 6.5 Dark-mode glTF/asset swaps

`BrandLogo.vue` swaps `bl-tile-light`/`bl-tile-dark` (`.bl-tile-dark{display:none}` by default;
dark flips them, `:74-92`). `.md .markdown-renderer img` removes markstream's min-size floor
(`desktop style.css:412-415`).

---

## 7. QUICK REBUILD CHECKLIST

1. Three CSS files, one import chain (`app-ui/style.css` → desktop `style.css`; app-ui imports
   `markdown-tokens.css` first).
2. `:root` light + `html[data-color-scheme]` (`light`/`dark`/`system`) + `@media
   (prefers-color-scheme:dark) html[data-color-scheme="system"]` dark duplicates.
3. `data-font-scale` (small/medium/large/xlarge → base-font 12/14/16/18) drives `--ui-shift`.
4. `--p-hairline` 0.5px → 1px at ≤1.1dppx; text ink darkened on low-DPI.
5. Motion: `--ease-out: cubic-bezier(.16,1,.3,1)`, `--ease-in-out: cubic-bezier(.4,0,.2,1)`,
   durations 120/160/260ms, plus flash 1200ms and spin 700ms.
6. Logo eyes: 16s glance + 11s blink + 0.24s click-blink; glyph hover spins at 416.7ms,
   toggle arrows at 533.3ms.
7. Icons: 240 names, 4 collections (kimi 109 SVGs, ri 25, tabler 38, material 69 file-types),
   `SIZE_PX sm/md/lg = 14/16/20`, `.kw-icon` inline-block vertical-align −0.15em.
8. Fonts: Schibsted Grotesk + Noto Sans SC (sans) + JetBrains Mono (mono), 4 targets with
   transcript→ui / terminal→code follows; pre-paint via boot.js.
9. i18n: en/zh, 42 namespaces, `{name}` interpolation, `a | b` plurals, `{'@'}`/`\'` escapes.
10. Favicon: 64×64 canvas, 5 keyframes, `#1783FF` tile + white eyes, 256-entry ink cache with
    `invert(0.88)` filters.
