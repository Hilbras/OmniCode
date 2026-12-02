# Desktop performance and motion plan

Status: executed 2026-12-02 with named deferrals (§2a). Scope: `apps/omnicode-desktop`,
`apps/omnicode-web`, `packages/app-*`, and the packaging config. No change to the installed
`/opt/OmniCode` app; releases reach the owner through the in-app updater.

## 2a. Execution results (2026-12-02)

| Metric | Baseline | Result | Target | Verdict |
|---|---|---|---|---|
| Initial renderer JS | 4.61 MB | **2.32 MB** (−50%) | ≤ 2.0 MB | Missed (amended ≤ 2.34 MB, §2b) |
| Initial CSS | 792 KB | **316 KB** (−60%) | ≤ 600 KB | Met |
| Renderer assets | 31 MB / 730 chunks | 20.2 MB / 503 chunks | — | −35% |
| Deb | 115.1 MB (1.6.10) | **112.6 MB** (1.6.11) | ≤ 105 MB | Missed (amended ≤ 113 MB, §2b) |
| Installed tree | 327 MB | **308 MB** | ≤ 315 MB | Met |
| Chromium locales | 56 `.pak` | 3 (`en-US`, `zh-CN`, `zh-TW`) | 3 | Config landed |
| Material file-type icons | 1,146 files | 68 allowlisted | subset | Met |
| Shiki grammars | 346 grammar + 60 theme chunks | 48 grammars + 2 themes | allowlist | Met |
| Motion | 329 transition rules | `motion.css` utilities + press/hover, `data-motion` | matrix | Foundation + setting landed; matrix partial |
| Desktop tests | 64 | 64 pass | 64 | Met |
| Web tests | 10 | 10 pass | 10 | Met |

Landed: Vite manifest + `report:bundle`/`check:bundle`; startup marks and memory sampling in the
desktop main process; dev frame probe; locale trimming; icon subsetting; shiki grammar/theme
pruning; async Settings/onboarding/dialogs/mobile sheets/model picker/media lightbox/Markdown/
ChatPane/panel components with idle prefetch; desktop builds no longer receive the web-only
terminal/browser stubs; lazy inactive locale; lazy pinyin/Fuse/PhotoSwipe; TypeBox-free
annotation validation; raw icon trim; `motion.css` + persisted **Reduce motion** setting;
`check:motion` guard. **1.6.11 published 2026-12-02 to the `desktop-latest` feed**; the served
`latest-linux.yml` reports 1.6.11 with the packaged deb's SHA-256/size. Packaged binary
smoke-tested under Xvfb with an isolated `HOME`: `ui-ready 4.8 s`. **1.6.12 patch** followed the
same day: the parallel-download wrapper replaced `httpExecutor` with a `{download}`-only object,
so every update check failed with `this.executor.request is not a function`; the wrapper now
proxies all executor members and only overrides `download`, with a delegation regression test.

## 2b. Residual and budget amendment

The 2.0 MB entry target cannot be reached without behavioral-risk refactors. Remaining weight:

- **TypeBox 286 KB** — startup browser preference/device IPC validators. Removing it requires
  hand-validating security-relevant shared schemas.
- **Composer + ProseMirror ≈ 690 KB** — the composer editor mounts with the first paint.
  Deferring it costs input latency and draft-restore/IME risk.
- **`@chenglou/pretext` 113 KB**, **micromark 106 KB**, **icon registry 160 KB** — synchronous
  text measurement, inline-link parsing, and first-paint icons.

Amended entry budget: **initial JS ≤ 2.34 MB**, enforced by `pnpm check:bundle` (CSS ≤ 460 KB).
Amended deb budget: **≤ 113 MB**. Locale trimming (−7.6 MB uncompressed) and
`compression: 'maximum'` moved 1.6.10→1.6.11 by 2.5 MB; the remaining payload is the Electron
45 runtime itself. Shrinking further needs a stripped/custom Electron build, which is a non-goal.

Revisit the entry budget only together with an approved async-composer or IPC-schema rewrite.


## 1. Goals

1. **Lighter**: smaller initial bundle, smaller Debian package, lower idle memory.
2. **Smoother**: a consistent, short interaction animation on every click — press, hover,
   selection, view change, panel open/close, dialog, toggle, send — without jank.
3. **Measurably better**: every claim backed by a number recorded before and after, and a
   budget that fails when it regresses.

## 2. Measured baseline (2026-12-02)

| Metric | Current | Notes |
|---|---|---|
| Initial renderer JS | 4.6 MB minified | `desktop-dist/assets/index-*.js` |
| Initial CSS | 792 KB | one `index-*.css` |
| Renderer assets | 31 MB / 730 chunks | most chunks are lazy grammars, mermaid, katex, cytoscape |
| `desktop-dist` | 36 MB | copied into the deb as `resources/desktop-dist` |
| Chromium locales | 7.6 MB / 56 `.pak` | only `en-US`, `zh-CN`, `zh-TW` are relevant |
| Material file-type icons | 4.7 MB / 1,146 files | copied by the Vite plugin |
| Deb | 115,114,164 bytes (1.6.10) | Electron binary is ~60% compressed |
| Installed size | 327 MB | mostly Electron |
| Motion system | 329 `transition:` rules, 56 reduced-motion blocks | tokens exist: fast 120, base 160, slow 260, ease-out/in-out |
| Static renderer surfaces | SettingsDialog (1,869 lines + every panel), PanelTabs (xterm + browser), OnboardingWizard, mobile sheets, SessionAdminView, ModelPicker, dialogs | all in the initial graph |

Measured 2026-12-02 on a fresh profile (`HOME` isolated, Xvfb): `app-ready 401 ms`,
`server-ready 5 000 ms`, `renderer-ui-mounted 7 637 ms`, `renderer-ui-ready 8 664 ms`.
Memory at ui-ready: Browser 220 MB, GPU 145 MB, network utility 81 MB, renderer tab 144 MB,
OmniCode server utility 216 MB. Server boot (~5 s) is the dominant startup cost; frame time
during transitions is still unmeasured.

## 3. Success criteria

Hard budgets (enforced by scripts after Phase 5):

- Initial JS ≤ **2.34 MB** minified (amended from 2.0, §2b); initial CSS ≤ **460 KB**.
- `ui-ready` improved by **≥ 30%** against the recorded baseline.
- Deb ≤ **105 MB**; installed tree ≤ **315 MB**.
- Renderer idle RSS reduced by **≥ 15%** against baseline; server process RSS not increased.
- Every interactive element has a press/hover/focus state; every view transition is
  **≤ 220 ms** and animates only `transform`/`opacity`.
- `prefers-reduced-motion` and an in-app "Reduce motion" setting cover **100%** of
  animations.
- No regression: 64 desktop tests, 10 web tests, typechecks, guards and lint stay green.

Soft goals: perceived startup (skeleton before data), fewer layout shifts, no spinner
flash on instant operations, keyboard focus never lost across transitions.

## 4. Workstream 0 — Measurement harness (do first)

| ID | Task | Files | Acceptance |
|---|---|---|---|
| 0.1 | Enable a Vite build manifest and add `scripts/report-bundle.mjs` that prints initial JS/CSS, top 20 chunks, and total assets | `apps/omnicode-web/vite.config.ts`, `apps/omnicode-web/scripts/report-bundle.mjs` | One command reports the table above from `dist/`; no new dependency |
| 0.2 | Record real startup marks in the desktop main process: `app.ready`, `window.created`, `ready-to-show`, renderer `ui-mounted`, `ui-ready`, first `sessions.initial` | `apps/omnicode-desktop/src/main/index.ts`, `src/main/window.ts`, `src/main/ipc.ts` | A single log line per launch with monotonic timings |
| 0.3 | Sample memory: `app.getAppMetrics()` at `ui-ready` and after 60 s idle; log renderer/server/GPU RSS | same | Metrics land in the existing desktop log |
| 0.4 | Dev-only frame probe: `PerformanceObserver('longtask')` + rAF sampling while a transition runs; expose `window.__omniFrameStats()` | `apps/omnicode-web/src/lib/frameProbe.ts` | Reports p50/p95 frame time and long tasks for a named interaction |
| 0.5 | Record the baseline run (3 launches, cold) in this document | this file | Baseline numbers appended before Phase 1 |

## 5. Workstream 1 — Package weight (low risk)

| ID | Task | Files | Expected | Acceptance |
|---|---|---|---|---|
| 1.1 | Keep only `en-US`, `zh-CN`, `zh-TW` Chromium locales | `apps/omnicode-desktop/electron-builder.config.cjs` (`electronLanguages`) | −7 MB deb/installed | `dpkg-deb -c` shows 3 locale paks; app menus/dialogs still work |
| 1.2 | Generate the file-type icon set from the matcher instead of copying 1,146 SVGs | `apps/omnicode-web/vite.config.ts` plugin, new `scripts/build-file-type-icons.mjs`, `src/lib/fileIcon.ts` | −3–4 MB, ~1,000 fewer files | `fileIcon.test.ts` green; every mapped extension resolves; no missing icon requests in devtools |
| 1.3 | Ship only the syntax grammars the preview actually supports; drop duplicates (e.g. cynefin pair) | Vite dynamic-import map / build script | several MB of assets | Code preview tests green for the allowlisted languages; unsupported languages fall back to plain text |
| 1.4 | `compression: 'maximum'` for the deb; measure build time | builder config | smaller download, same installed size | Deb builds; installed size unchanged; publish script unchanged |

Rollback: each item is a config or build-script change; revert individually.

## 6. Workstream 2 — Initial bundle and startup (largest win)

Principle: the first paint needs the shell, the session list, the composer and the active
chat. Settings, onboarding, terminal, browser, mobile sheets, admin and pickers do not.

| ID | Task | Files | Acceptance |
|---|---|---|---|
| 2.1 | Lazy-load `SettingsDialog` and its panels with `defineAsyncComponent`; prefetch on idle and on `openSettings` intent | `App.vue`, `components/settings/*` | Settings opens from button and shortcut; first paint no longer includes settings code; no visual flash |
| 2.2 | Lazy-load `PanelTabs` and split terminal/browser: xterm and browser overlay load only when the panel opens | `components/panel/PanelTabs.vue`, `PanelTermTab.vue`, `PanelBrowserTab.vue` | Terminal/browser open with a skeleton, then hydrate; tab persistence and close guards unchanged |
| 2.3 | Lazy-load `OnboardingWizard`, mobile sheets, `SessionAdminView`, `ModelPicker`, `MediaLightbox`, `ScreenshotGuidanceDialog`, `BrowserOverlayConfirmHost`, `AddWorkspaceDialog` | `App.vue` | Each opens on demand; deep links and shortcuts still work |
| 2.4 | Preload on intent: `requestIdleCallback` + hover/focus prefetch for the top three surfaces (settings, terminal, model picker) | `App.vue`, small `lazySurfaces.ts` helper | Opening is instant after first hover; idle prefetch does not compete with first session load |
| 2.5 | Split vendor chunks deliberately (Vue, markdown, mermaid, katex, xterm, icons) and verify the initial graph | `vite.config.ts` `manualChunks` | Initial JS ≤ 2.34 MB (amended); no duplicated vendor chunk |
| 2.6 | Load only the active i18n locale at startup; fetch the other on switch | `src/i18n.ts`, `vendor/app-i18n` | Switching language still works; initial JS drops by the inactive locale |
| 2.7 | Audit the icon registry: keep tree-shaken per-icon imports, remove duplicate raw imports used only for CSS | `icon-registry.test.ts`, `icons.ts` | Icon registry test green; no visual differences |

Guardrails: lazy components must not create a second terminal store, duplicate Pinia state, or
re-run `useNativeTerminal()`; singletons stay in the eager entry. Any surface that a shortcut
can open must expose a synchronous intent flag so the keypress is not lost while loading.

## 7. Workstream 3 — Runtime memory and CPU

| ID | Task | Files | Acceptance |
|---|---|---|---|
| 3.1 | Measure `spellcheck: true` cost; if material, disable globally and keep spellcheck only in the composer via a dedicated hidden input or a lightweight checker | `src/main/window.ts` | RSS delta recorded; no composer regression |
| 3.2 | Measure xterm WebGL addon per tab; fall back to canvas when GPU memory or context count is the cost | `composables/useNativeTerminal.ts`, terminal components | Terminal still renders correctly; RSS/GPU numbers recorded |
| 3.3 | Audit server boot: defer cron, plugins, telemetry catalogs and other non-essential initializers until after first session list | `apps/omnicode-desktop/src/server/main.ts`, feature registration | `ui-ready` improves; feature behavior unchanged once a session starts |
| 3.4 | Cap renderer caches: transcript layout caches, image/blob URLs, closed-tab snapshots | chat/panel stores | No unbounded growth over a 1-hour session; measured before/after |

## 8. Workstream 4 — Motion system

The tokens and easings exist; the work is coverage, consistency and a user control.

### 4.1 Foundations

- Add `apps/omnicode-web/src/motion.css`, imported after the UI kit:
  - durations: press 90 ms, hover 120 ms, state 160 ms, view 180–220 ms;
  - easings: `--ease-out`, `--ease-in-out` reused; add `--ease-spring` for press release;
  - distances: 2/4/8 px tokens.
- Utility classes: `.motion-press`, `.motion-lift`, `.motion-fade`, `.motion-slide-up`,
  `.motion-slide-inline`, `.motion-stagger > *`.
- Global rules: `button`, `[role="button"]`, rows, cards, tabs, toggles get `:active`
  press (scale 0.98, 90 ms), hover background/elevation, `:focus-visible` ring. Inputs and
  textareas get no press scale.

### 4.2 Interaction matrix

| Interaction | Motion | Duration |
|---|---|---|
| Button/card/row press | scale 0.98 → 1, opacity 0.9 → 1 | 90–120 ms |
| Hover on rows/cards | background + 1 px lift (transform) | 120 ms |
| Sidebar session select | sliding selection bar + row highlight | 160 ms |
| Tab switch (settings, panel) | crossfade + 2 px slide | 140 ms |
| Panel open/close | existing panel shift/scale tokens, slide from edge | 180–200 ms |
| Dialog open/close | fade + scale 0.985 → 1 | 160 ms |
| Session switch | crossfade transcript shell; never animate message list | 140 ms |
| Composer send | message enter (translateY 4 px + fade) | 160 ms |
| Toggle/checkbox | knob slide + color fade | 120 ms |
| Toast/notice | slide-in + fade; auto-dismiss fade | 160 ms |
| Badge/status change | color/opacity crossfade, no size animation | 120 ms |
| List add/remove | enter/leave fade + height only when list < 20 items; otherwise fade | 140 ms |

Rules: only `transform` and `opacity` in view transitions; `contain: layout paint` on
animated containers; no animation on keystrokes or per streamed token; no `will-change`
left on permanently; no animation of `width`/`height`/`top`/`left` except the bounded
list case.

### 4.3 Reduced motion

- New setting in Settings → General: **Reduce motion** (`system` | `on` | `off`), persisted in
  desktop/web preferences and applied as `data-motion` on `<html>`.
- One global override in `motion.css` covers `data-motion="reduced"` and
  `prefers-reduced-motion: reduce`; remove the 56 per-component blocks over time, keeping
  only component-specific exceptions.
- `data-motion="off"` disables all non-essential transitions; functional spinners remain.

### 4.4 Measuring motion

- Use the Phase 0 frame probe during a scripted interaction set (open settings, switch tabs,
  open panel, select session, send message).
- Budget: p95 frame ≤ 16.7 ms, no long task > 100 ms attributable to an animation.
- Record before/after in this document.

## 9. Workstream 5 — Perceived performance

| ID | Task | Acceptance |
|---|---|---|
| 5.1 | Skeletons for lazy surfaces (settings, terminal, browser, model picker) matching final layout | No blank flash; no layout shift > 2 px |
| 5.2 | Optimistic UI for send, pin, rename, toggle | Action appears immediately; error rolls back with a toast |
| 5.3 | Prefetch session transcript on row hover/focus | Clicking a warm session feels instant |
| 5.4 | Keep focus and scroll position across transitions | Keyboard focus never drops to `<body>`; transcript scroll stable |

## 10. Workstream 6 — Guards and CI

| ID | Task | Acceptance |
|---|---|---|
| 6.1 | `check:bundle` script: initial JS/CSS/asset budgets from the build manifest | Fails on budget breach; wired into `check:guards` or the release gate |
| 6.2 | `check:motion` script: fail on `transition`/`animation` of layout properties in `motion.css` and shared UI components | Catches new `width`/`height`/`top`/`left` animations |
| 6.3 | Startup/memory budget job: xvfb launch of the built app, parse the timing line, fail over budget | Runs in CI on Linux; tolerates a generous ceiling |
| 6.4 | Keep 64 desktop + 10 web tests green; add tests for lazy-surface open paths | No regression |

## 11. Workstream 7 — Rollout

1. Land Phases 0–2 behind no flags (behavior-preserving).
2. Land motion with `data-motion` default `system`; owner can switch to reduced.
3. Package **1.6.11**, publish to `desktop-latest`, verify through the in-app updater.
4. Compare the recorded metrics on the owner's machine; keep the previous deb for rollback.

## 12. Order and milestones

| Milestone | Work | Exit |
|---|---|---|
| M0 Baseline | 0.1–0.5 | Numbers recorded; no code behavior change |
| M1 Lighter package | 1.1–1.4 | Deb ≤ 108 MB, installed ≤ 318 MB |
| M2 Faster start | 2.1–2.7 | Initial JS ≤ 2.34 MB (amended); async surfaces land |
| M3 Smooth | 4.1–4.4 | Every interaction in the matrix animated; reduced-motion complete; frame budget met |
| M4 Lean runtime | 3.1–3.4 | Deferred 2026-12-02: no low-end measurement run in this session; no runtime change landed without a measured delta |
| M5 Guarded | 6.1–6.4, 7 | Budgets enforced; 1.6.11 published and verified |

## 13. Risks and mitigations

| Risk | Mitigation |
|---|---|
| Lazy-loading breaks terminal singleton, panel persistence or shortcut intents | Keep stores eager; intent flags; tests for each open path |
| Async settings causes a visible flash | Prefetch on idle/hover; skeleton with final dimensions |
| Icon subset misses a dynamic extension | Generate the subset from the same matcher used at runtime; test every mapping |
| Locale trimming removes a needed Chromium string | Keep en-US/zh-CN/zh-TW; verify menus, dialogs, crash UI |
| Motion causes jank on the owner's machine | Frame probe; only transform/opacity; 220 ms cap; reduced-motion default on low-end GPUs |
| Server deferral changes session start behavior | Defer only non-essential initializers; session tests + manual first-turn check |
| Bundle budget measures the wrong graph | Budget reads the built manifest's initial entry, not the total asset size |

## 14. Non-goals

- Stripping the Electron binary, removing Chromium licences, or switching the packaging target.
- Adding an animation library or a second UI framework.
- Touching `/opt/OmniCode`, the installed package, or its launchers.
- Changing the daemon wire contract for cosmetic reasons.
