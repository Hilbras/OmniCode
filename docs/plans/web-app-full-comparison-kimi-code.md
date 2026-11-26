# Full web-app comparison — OmniCode `apps/web` vs kimi-code renderer

Date: 2026-11-22. Read-only study; no source was changed.

## Scope and method

| | Project A | Project B |
|---|---|---|
| Name | OmniCode web app | kimi-code desktop renderer + `kimi-code-app` web build |
| Root | `/mnt/sda3/work/Hilbras/OmniCode/apps/web` | `/mnt/sda3/work/projects.old/cli/kimi-code/apps/desktop` |
| UI source | `apps/web/{components,composables,api,lib,shared,...}` + vendored `apps/web/vendor/app-*` | `apps/desktop/src/renderer` + workspace `packages/app-*` |
| Backend | OmniCode daemon (`packages/server`, REST `/api/v1` + `/api/v2`, WS `/api/v1/ws`) | KAP (`packages/kap-server`) + Electron main (`apps/desktop/src/main`) |
| Comparison basis | Current working tree (uncommitted changes present) | Checked-out tree at commit `83e4dde93` |

Method: six independent read-only deep dives (architecture/build, component inventory, feature behavior, API/wire, i18n/theming/branding, tests/gates), followed by direct verification of the two highest-impact claims. Earlier studies are in `docs/plans/kimi-web-full-parity-plan.md` and `docs/plans/kimi-web-audit-results.md`; this document consolidates and, where measured data disagrees with those docs, records the discrepancy.

---

## 1. Verdict

**A is a high-fidelity, single-package fork of B's renderer — not an independent web app.** Every one of B's ~285 renderer components has a counterpart in A; A adds exactly one new component (`OmniCodeLogo.vue`). Seven of B's `app-*` workspace packages were copied verbatim into `apps/web/vendor/` (identical source-file counts per package). What is genuinely new is concentrated in four seams:

1. **Protocol compatibility** — `apps/web/api/compat.ts` (609 lines) + a patched vendored `app-core` translation layer, making a Kimi client believe it is talking to a KAP daemon.
2. **Terminal transport** — `apps/web/api/terminalBridge.ts` + owner-authorized server WS dispatch, replacing Electron IPC/node-pty.
3. **Branding and skin** — studio-gold overlay CSS, motion layer, new logo/SVGs, partial string rebrand.
4. **Build flattening** — one Vite config with ~44 aliases instead of a pnpm workspace plus shared Vite preset, with desktop-only components aliased to an empty stub.

The important consequence: **feature parity at the source level is near-total, but shipped behavior is not**. The built web bundle stubs the terminal panel UI and browser panel tab, drops the entire Electron main process (screenshot, browser engine, window/tray/updater/diagnostics), and synthesizes empty data for hosts, remote control, client configs, and plugin previews. Test coverage is the largest asymmetry: A has 47 test files of which only 5 are reachable by its Vitest config; B has ~667 `.test.ts` plus 62 Playwright specs.

---

## 2. Scale comparison

| Metric | A — OmniCode web | B — kimi-code |
|---|---|---|
| Renderer source files | 70 app `.vue` / 142 app `.ts` + 216 vendor `.vue` / 562 vendor `.ts` | renderer 69 `.vue` / 99 `.ts` / 4 `.css` + 34 shared; `app-*` 216 `.vue` / 561 `.ts` |
| Total `.vue` components | **286** (284 shared + 1 new logo + root) | **285** |
| `app-*` source files (per package) | app-client 135, app-components 225, app-composer 59, app-core 155, app-i18n 90, app-markdown 61, app-ui 56 | 135, 225, 59, 154, 90, 61, 56 |
| Byte-identical vendored files | app-core 147/155, app-i18n 86/90, app-composer 42/59, app-ui 43/56, app-markdown 40/61, app-client 47/135, app-components 31/225 | baseline |
| Electron main process | none | 125 `.ts` files |
| Test files | 47 in `apps/web`; only 5 wired | 263 desktop `tests/` + 400 in `app-*` + 4 renderer = ~667; 62 Playwright specs |
| i18n leaf keys per locale | 3,042 (`en`) / 3,042 (`zh`) | 3,041 / 3,041 |
| CSS files | 12 (adds `omnicode-theme.css`, `omnicode-motion.css`) | 4 in renderer |

The identical per-package file counts but low byte-identity in `app-components` (31/225) and `app-client` (47/135) show the port is **structural, not literal**: the component tree was copied whole and then edited in place for branding and web adaptation. By contrast, `app-core` is almost untouched (147/155), with only the API transport files and `useAppearance.ts` modified.

---

## 3. Architecture and build stack

### 3.1 Boot sequence — ported

`main.ts` is line-for-line the same order on both sides (134 lines in A vs 132 in B): trace configuration → client error capture → font prefs → optional desktop callbacks → `setKimiClientDeps()` → `createApp(App).use(i18n)` → Pinia → injection keys (`KimiI18nKey`, `IconResolverKey`, `FontPreviewBrandKey`, toast) → OS-class hooks → mount → startup milestone → theme forwarding observer. The only changes are import aliases, renamed compile-time flags (`__OMNICODE_*` vs `__KIMI_*`), and two extra CSS imports. `App.vue` is 3,051 lines in both; after alias normalization the sole functional difference is the page title (`desktopBridge ? 'OmniCode' : …`).

### 3.2 Build tooling — same stack, different shape

Both use Vue 3.5.35, Pinia 4.0.3, vue-i18n 11.x, Vite 6.3.3, TypeScript 6.0.2, vue-tsc, Vitest 4.1.4 and `unplugin-icons`.

| Aspect | A | B |
|---|---|---|
| Vite configuration | One flat `vite.config.ts` (~44 `resolve.alias` entries mapping every `@vendor/*` subpath, `@shared/*`, icon collections, 3 stubs) | Shared factory `packages/vite-preset` + `vite.web.config.ts` (outDir `web-dist`) + `vite.renderer.config.ts` (outDir `desktop-dist`, 6 HTML rollup inputs) |
| Defines | Both `__OMNICODE_*` and all `__KIMI_*` (the latter hard-coded `false`/empty) | `__KIMI_*` only, with real desktop flag per config |
| Dev proxy | `/api/v1`, `/api/v2`, `/v1` → `127.0.0.1:58627` | `/api/v1`, `/api/v2`; B's web config adds `rcDevicesStubPlugin` and HTML title transform |
| Type config | Standalone `tsconfig.json` with ~60 `paths` duplicating Vite aliases; tests excluded | `tsconfig.json` for Node main + `tsconfig.renderer.json` for renderer/renderer-tests |
| Package composition | One self-contained app; vendored `package.json` files still declare `@moonshot-ai/*` + `workspace:*` but are never installed | Real pnpm workspace with 8 UI packages + preset |
| Serving | `omnicode web` serves `apps/omnicode-cli/dist-web` built by `scripts/build-web-asset.mjs`; also embedded into CLI via generated asset | Electron loads `desktop-dist`; `vite preview` on 4175 for web variant |

Adding a new upstream subpath export requires manually editing three A files (`vite.config.ts`, `tsconfig.json`, and the vendored `package.json`).

### 3.3 Web-vs-desktop shimming — verified

Both web builds alias desktop-only components to `web-stubs/EmptyComponent.vue`. A's `vite.config.ts:72-81` aliases `TerminalPanel`, `TerminalDropZone`, `TerminalResizeHandle`, `PanelTermTab`, `PanelBrowserTab` and the remote-control QR helper. **Verified directly**: these aliases are live in the current working tree, so in the built web app the terminal host UI and browser panel tab render nothing, even though their source and the terminal backend bridge exist. This conflicts with the earlier live-audit note G3 ("terminal toggle now renders"); the tunnel works server-side (a direct WS probe streams `TERMINAL_OK`), but the shipped bundle cannot mount xterm. Treat G3 as partially implemented and requiring a build-level decision.

Neither project injects a fake Electron API. All 35 renderer files referencing `window.kimiDesktop` use optional chaining; A keeps them verbatim. B additionally stubs `TerminalFontPreview.vue` in its web config; A instead re-skinned the wordmark component in place.

---

## 4. Component and UI inventory

| Feature area | A | B | Status |
|---|---:|---:|---|
| Chat core | 11 | 11 | ported |
| Chat rich + tool-call renderers | 87 | 87 | ported |
| Browser chrome + overlay | 18 | 18 | ported (UI only, no engine) |
| Terminal | 5 | 5 | ported source; host components stubbed in build |
| Panel infrastructure | 8 | 8 | ported |
| Settings | 32 | 32 | ported + web adaptation |
| Dialogs | 10 | 10 | ported |
| Onboarding | 3 | 3 | ported |
| Window chrome / global | 7 | 7 | ported + rebrand |
| Mobile / remote control | 5 | 5 | ported (native sinks absent) |
| Composer | 9 | 9 | ported |
| File tree / workspace | 29 | 29 | ported |
| Admin | 6 | 6 | ported |
| Markdown | 3 | 3 | ported (one typing-only change) |
| UI primitives | 42 | 42 | ported |
| Inspector / screenshot / pin / web-stub | 8 | 8 | ported |
| New: `OmniCodeLogo.vue` | 1 | — | new |

Of 284 shared `.vue` files, 249 are byte-identical after alias normalization, 21 differ only in `../shared` path depth, and 14 have real content changes (one typing-only). **No B component is missing from A.**

Meaningful content changes:

- `components/settings/SettingsDialog.vue`: `visibleSettingsTabs(true, …)` — all tabs shown in web even without a desktop bridge (B hides browser/shortcuts/remote-control in web); dialog widened.
- `components/browser/BrowserSettingsTab.vue`: explicit "Browser controls are available in the OmniCode desktop app…" fallback notice.
- `Sidebar.vue`, `onboarding/BrandLogo.vue`, `vendor/app-components/src/GlobalLoading.vue`: Kimi SVG replaced with `OmniCodeLogo`.
- `KimiCodeWordmark.vue`, `KimiMascot.vue`, `KimiMascotPeek.vue`: gold palette, OmniCode wording, but original filenames/component names retained.
- `DebugMenu.vue`, `ForcedUpgradeDialog.vue`, `UpdateIndicator.vue`, `SettingsDialog.vue`: `__KIMI_CLIENT_VERSION__` → `__OMNICODE_CLIENT_VERSION__` (pinned 1.7.4).
- `BrowserTabTitleSetting.vue`: hard-coded blue → `var(--color-accent)`.
- `FontUiPreview.vue`: sample strings rebranded.

---

## 5. Feature / behavior matrix

Status legend: **ported** = verbatim; **adapted** = material change; **stubbed** = source present but inert in build; **missing** = no counterpart; **new** = A-only.

| Domain | A implementation | B implementation | Status |
|---|---|---|---|
| xterm UI, selection quote, screen reader, activity, fullscreen, transcript scroll | `components/terminal/` (5), `composables/` (18) | same paths | ported source, **stubbed in build** |
| PTY bridge | `api/terminalBridge.ts`, `composables/useNativeTerminal.ts`, `packages/server/src/routes/terminals.ts`, `wsConnectionV1.ts` | `window.kimiDesktop` + `src/main/terminal/{manager,processes}.ts` + 8 IPC channels + node-pty | **adapted**; Electron main dropped |
| Browser chrome / overlay / helpers | `components/browser` (10), `browser-overlay` (8), `lib/browser*`, `shared/` | same | ported, no backend |
| Browser engine (WebContentsView, CDP, automation, downloads, MCP, subagents) | none | `src/main/browser/` (48), `src/main/screenshot/` (11), native Swift/C++ | **missing** |
| Browser panel | `PanelBrowserTab` aliased to empty stub; honest settings fallback | native panel | stubbed + new fallback |
| Chat components, stores, prompt pipeline, conversation pool | `components/chat` (11), vendor chat 109, composer 59, 24 Pinia stores | same | ported verbatim |
| Cold transcript load | `vendor/app-client/.../useConversations.ts` adds REST initial page (`pageSize: 50`) | co-shipped daemon, no cold REST load | new/adapted |
| Panel framework | `components/panel` (6), vendor panel, `useSessionInfoLayout` | same | ported; Files tab survives reload in live audit |
| Settings / onboarding | 12 tabs forced visible; onboarding, login, forced-upgrade UI | same, gated by desktop bridge | ported + rebrand |
| Hosts / remote control / plugins / client configs | empty responses synthesized by compat; QR stub | real native implementations | **stubbed** |
| Window / tray / jump list / vibrancy / sleep / clamshell / updater / notifications / telemetry sinks | renderer hooks present but inert (no bridge, flags false); updater dialog ported | `src/main/{window,shell,system,release,diagnostics}` + native helpers | hooks ported, main **missing** |
| Inspector / debug UI | `inspector/` (5), `debug/rendererErrors.ts`, `?ocdebug=1` frame recorder, standalone `apps/omnicode-inspect` | renderer inspector/debug; main diagnostics/watchdog | UI ported, main missing; A-only tooling new |

**No renderer feature was deliberately deleted.** The losses are the Electron main process, native integrations, and the web-impossible browser engine. Conversely, several ported features are inert because their backend was replaced by a stub or because the build aliases their UI away.

---

## 6. API, transport and wire contracts

### 6.1 Connection model

| | A | B |
|---|---|---|
| REST base | `${origin}/api/v1` + `/api/v2` | `${origin}/api/v1` |
| Default origin | `window.location.origin` else `http://127.0.0.1:58627`; `?kimi_origin=` override | identical |
| WS | `ws(s)://<origin>/api/v1/ws` | identical path |
| WS subprotocol | `omnicode.bearer.<token>` | `kimi-code.bearer.<token>` |
| Handshake | server sends `server_hello`; client sends `client_hello` injected by compat, then `subscribe` + `subscribe_v2` | no hello; on open re-send `subscribe` per tracked session |
| Streaming | WS only; `transcript.reset` / `transcript.ops` deltas → compat → KAP `turns` | WS only; native KAP `turns`, `turn`, `item.*`, `notice` |
| Auth | `Authorization: Bearer`, `X-Kimi-Client-*` headers, token in URL fragment; A's server is multi-provider parameterized | single managed provider; device-code flow |

Envelope and identity headers are shared (`{code, msg, data, request_id, details?}`, `X-Request-Id`, `X-Kimi-Client-*`). A's daemon additionally has `stack` in the envelope. Reconnect, stale-socket detection and exponential backoff are inherited unchanged by A; A's server adds cursors, epochs, `resync_required` and `max_event_buffer_size`.

### 6.2 Why a compat layer exists

The two backends share ancestry but diverge in conversation and session shapes:

| Concept | B / KAP | A / OmniCode |
|---|---|---|
| Turns endpoint | `GET /sessions/{id}/agents/{a}/turns?before_ordinal=` | `GET /sessions/{id}/transcript?agent_id=&before_turn=` |
| Frame fields | snake_case (`tool_call_id`, `started_at`) | camelCase (`toolCallId`, `startedAt`, `customKind`) |
| Session | flat `cwd`, `activity` | `metadata.cwd`, `busy`, `main_turn_active` |
| Events | `session`, `workspace`, `config` with `change` | `event.session.*`, `event.workspace.*` with dotted names |
| Ack | `response{request_id, code, msg}` | `ack{id, code, msg, payload}` |
| Progress | `progress{percent,status,custom_kind,custom_data}` | `progress{percent,kind,customKind,customData}` |

`vendor/app-core/src/api/compat.ts` defines six hooks (`mapRestRequest`, `adaptRestData`, `syntheticRestData`, `wsBearerPrefix`, `mapWsOutbound`, `mapWsInbound`) threaded through `daemon/{client,http,ws}.ts`. The A implementation in `apps/web/api/compat.ts` performs:

- **REST rewrites**: turns → transcript; `/mcp/*` → `/@v2/mcp/*`; git-status batch → singular.
- **Synthetic responses** for hosts/SSH, client configs, remote-control devices, plugin preview, workspace fs list, project config dirs.
- **Response adaptation**: session `cwd`/`activity`, workspace defaults (fixes the live `ws.additionalDirs is not iterable` crash), by-workspace grouping, git batch wrapping, boot endpoints, transcript→turn conversion with a 64-entry bounded LRU.
- **WS outbound**: first-subscribe `client_hello`; `subscribe` fans out to `subscribe` + `subscribe_v2`; `task.*` converted to empty subscribe and later faked with a successful `response`.
- **WS inbound**: `ack` → `response`; drop `server_hello`; transcript frames → `turns`; dotted events → KAP shapes.

### 6.3 OmniCode-only vs kimi-only wire features

**OmniCode-only**: bearer prefix, hello handshake, `subscribe_v2`, transcript frames, resync/cursors/epochs, WS terminal frames, `/api/v2`, action-style `::` routes, event-sourced `wire.jsonl` persistence, multi-provider OAuth, `/memory`, `/gui/store/*`, `/snapshot`, `/search`, `ocdebug=1` recorder.

**Kimi-only**: `response` frames and native KAP conversation frames, `task.*` watch/stop/background, agent feed frames (`agent`, `context`, `goal`, `todo`), active `HostRouter` with `/hosts/{id}/proxy`, host CRUD/SSH config, remote-control devices, session ratings, swarm/tower/goal modes, capability marketplaces, Electron terminal IPC + node-pty, ACP terminal runner.

### 6.4 Known unmapped areas

- `task.*` commands are faked; no real task output streaming.
- Hosts, remote control, client configs, plugin preview, workspace fs list are synthetic.
- **Approvals/questions are not established**: A's server exposes `/sessions/{id}/approvals` and `/questions`, while the vendored client calls `/sessions/{id}/interactions/{id}`; compat has no mapping for those paths and does not translate `event.approval.*` / `event.question.*` into KAP `interaction` frames. This is a likely functional block worth a dedicated live probe.
- Session-scoped `/sessions/{id}/fs:*` requires a session lease and returns `50001` when another process holds it (prior audit G2/G6).

---

## 7. i18n, theming, branding, assets

### 7.1 i18n — near-exact port

Same `vue-i18n` setup, same 43 namespaces, same `en`/`zh` locales. Measured leaf keys: B 3,041 per locale, A 3,042 — the only added key is `browser.settings.unavailableInWeb`. Only four files differ across the whole locale tree: three rebranded values in `en/app.ts` / `zh/app.ts` and the added web key in `en/browser.ts` / `zh/browser.ts`. No keys removed or renamed. (The earlier parity plan's "2×1,482 keys" figure is stale; measured data is 3,041/3,042.)

### 7.2 Theming — deliberate divergence

`style.css` is byte-identical except the import line; `vendor/app-ui/src/style.css` still carries Kimi's blue `#1783ff` tokens. A loads two new stylesheets after it:

- `omnicode-theme.css` (8,457 B) — studio-gold palette (light accent `#b87f24`, dark `#e5b94a`; warm parchment / near-black cocoa surfaces), overriding ~50 semantic variables by cascade, no `!important`.
- `omnicode-motion.css` — `oc-view-in` / `oc-dialog-in` keyframes, reduced-motion aware.

`useAppearance.ts` differs only in `SCHEME_BG` (`#fafaf7` / `#0d0b08`) and still persists under `kimi-web.color-scheme`. **Verified gap**: A ships `public/boot.js` (anti-FOUC theme/font bootstrap) but its `index.html` omits `<script src="/boot.js">`, which B has. A also lost B's stricter viewport meta and `<meta name="color-scheme">`. Result: theme/font preferences apply only after Vue mounts.

### 7.3 Branding — partial

Done: sidebar, title bar, onboarding logo, global loading, document title, static OmniCode SVGs, `index.html` title/favicon, FontUiPreview samples, build version define.

Remaining: `KimiCodeWordmark.vue`, `KimiMascot.vue`, `KimiMascotPeek.vue` filenames and exported names; `kimi_avatar_default.riv`; static `public/favicon.ico` is byte-identical to B's Kimi icon; `shared/identity.ts` still declares `DESKTOP_DISPLAY_NAME='Kimi Code'` and `kimi-code-desktop`; roughly 205 visible "Kimi" strings across unmodified locale files (login, onboarding, settings, providers, devices, approval, sidebar, etc.). Functional identifiers (`createKimiWebApi`, `useKimiWebClient`, storage keys, `X-Kimi-*` headers) were intentionally kept.

### 7.4 Static assets

The 21 app icon PNGs are identical. A adds two gold SVGs and a new logo component; drops all desktop packaging assets (23 files in B's `build/`) and the 30-file `KIMI CODE LOGO/` source art.

---

## 8. Tests and quality gates

| | A | B |
|---|---|---|
| Test files in app | 47 `.test.ts` | 62 Playwright specs + 1 isolation spec + 263 desktop tests + 400 package tests |
| Actually wired | **5** (4 produce cases; live smoke skipped without token) | all, across Vitest + Playwright 6 projects |
| UI/e2e runner | none | Playwright 1.63, 6 tiered projects, smoke tag, quarantine manifest |
| Component tests | none in `apps/web` | 39 renderer tests with jsdom + `@vue/test-utils` |
| QA meta-gates | root `check:guards`, `check:generated`, `check:tests`, `preflight` | `qa:layers`, `qa:mutation`, `qa:capture-released`, `test:smoke`, L0 protected manifest |
| Typecheck coverage | `vue-tsc --noEmit`, but `tsconfig.json` excludes `**/*.test.ts` | `tsc` + `vue-tsc -p tsconfig.renderer.json`, renderer tests included |

Coverage mapped: compat/REST/WS mapping and icon registry are covered in A; cold load has one case; live daemon integration is opt-in. Missing from A's web suite: reconnect, streaming/transcript rendering, terminal UI, browser tools, settings, approvals, sessions/workspaces/files, released-corpus recovery, mutation testing, protected L0 smoke gate.

**Critical reachability finding**: 42 of A's 47 test files never run. Four are unique and important (web fallbacks: `api/config.test.ts`, `composables/useFullscreen.test.ts`, `lib/nativeOpenIn.test.ts`, `lib/nativeWorkspacePicker.test.ts`); 38 are vendored duplicates under `vendor/*/src/`. `apps/web/vitest.config.ts` includes only `test/**/*.test.ts`, and `scripts/check-test-reachability.mjs` globs `apps/*/test/**` and `apps/*/*/test/**` — neither covers `apps/web/{api,composables,lib,vendor}/**`, so the guard does not catch this. This is the reverse of the repo's stated test-reachability law and should be treated as a defect in the guard's coverage, not as a green suite.

A has one advantage in gates: `check:generated` verifies the embedded web/vis assets and generated manifests; B has no equivalent.

---

## 9. Prioritized gap register

New IDs (N1–N8) are from this study; G1–G10 refer to `docs/plans/kimi-web-audit-results.md`.

| Priority | ID | Gap | Evidence / next step |
|---|---|---|---|
| P0 | N1 | Terminal UI aliased to `EmptyComponent` in the built app despite a working daemon bridge | `vite.config.ts:72-75`; decide: expose the panel in web, or document terminal as daemon-only and remove the dead bridge |
| P0 | N2 | 42 unwired test files; guard misses them | fix `apps/web/vitest.config.ts` include + `check-test-reachability.mjs` globs, then triage real failures |
| P1 | N3 | Approval/question path mismatch: client `/interactions/{id}` vs server `/approvals` `/questions`; no WS event translation | live probe of an approval card; add compat mapping if broken |
| P1 | G2/G6 | Session-scoped `fs:*` fails with `50001` under a foreign session lease | prefer workspace-scoped listing with a real root; regression test |
| P1 | G5 | Transcript search returns "No results" for present terms | determine virtualized-DOM vs unmapped `/search`; targeted probe |
| P1 | N4 | `boot.js` shipped but never loaded → FOUC and late theme restore | add script tag to `apps/web/index.html` (one-line fix) + browser verify |
| P2 | N5 | ~205 visible Kimi strings + Kimi filenames/mascot/favicon remain | Phase 6 of parity plan; rebrand visible strings, keep functional identifiers |
| P2 | N6 | No UI-level tests in `apps/web` (chat, composer, panels, settings) | mine B's renderer specs; add jsdom/Vitest component tests |
| P2 | N7 | No reconnect / cold-recovery / protected-smoke gate in web | port B's `qa:layers` concepts at web scope |
| P2 | G7/G8 | Hosts inert, `task.*` faked | document as web limitations (already partially done) or implement |
| P3 | N8 | Dependency drift (`markstream-vue` 1.1.4 vs 2.0.19, several `latest`/`*`) and 3-file alias duplication | align on next upstream sync; consider generating alias tables |

Prior audit statuses worth carrying forward: G1 fixed (`adaptWorkspace`), G3 implemented server-side with residual UI verification, G4 resolved by explicit fallback policy, G9/G10 addressed (26 passed + 2 env-skipped, 15 s icon timeout).

---

## 10. Relationship to earlier docs

- `kimi-web-full-parity-plan.md` — the execution plan whose Phases 0–10 are largely complete; this document is the full cross-repo comparison that plan was based on, refreshed against the current tree.
- `kimi-web-audit-results.md` — live browser audit (11 verified working areas, 10 gaps). This study adds source-level and build-level evidence; where they disagree (terminal UI, i18n key count), this document records the measured result and flags it.
- Owner decisions D1–D9 and the scope boundary (`apps/web` only; keep compat seam; no unapproved `packages/*` edits) are unchanged. The terminal server change was separately authorized and is already landed.

## 11. Verification notes

Claims checked directly during this study:

1. `apps/web/vite.config.ts:72-81` aliases terminal host components and the browser panel tab to `EmptyComponent.vue` — confirmed.
2. `apps/web/index.html` has no `<script src="/boot.js">` while B's renderer `index.html` does — confirmed.
3. Vendored `app-*` source-file counts match B exactly; byte-identity varies sharply by package — confirmed by SHA-256 comparison.
4. i18n leaf keys measured by parsing locale object literals: 3,042 (A) vs 3,041 (B) — confirmed; supersedes the stale "1,482" figure in the parity plan.

Not re-verified in this study: live browser behavior of approval cards (N3) and the built terminal panel mount (N1). Both need an interactive session with a running daemon before any code change.
