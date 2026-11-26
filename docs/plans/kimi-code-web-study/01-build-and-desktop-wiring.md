# 01 — Build system, desktop wiring, CLI↔web serving, packaging

**Author:** subagent (build/desktop wiring pass) · **Source:** `/mnt/sda3/work/projects.old/cli/kimi-code`
Roots: `apps/desktop`, `apps/kimi-code`, `apps/vis`.

---

## 1. Web build variant (`vite.web.config.ts`)

Same Vite root as the renderer — `src/renderer` — but a different output dir and `define`s:

| Key | web | renderer/desktop |
|---|---|---|
| `__KIMI_DEV_PROXY_TARGET__` | `KIMI_SERVER_URL \|\| http://127.0.0.1:58627` | `''` (embedded server) |
| `__KIMI_CLIENT_VERSION__` | `apps/kimi-code/package.json` version | `apps/desktop` version |
| `__KIMI_CODE_DESKTOP__` | **`false`** | **`true`** |
| `__KIMI_CORE_REF__` | not set | `apps/kimi-code` git branch@sha |

Preset (`@moonshot-ai/vite-preset`) always adds: `__KIMI_BUILD_TIME__`, `__KIMI_COMMIT_SHA__`, `__KIMI_BRANCH__`; plugins `@vitejs/plugin-vue` + `unplugin-icons` (custom `kimi` collection from `FileSystemIconLoader(iconsDir)`, 109 SVGs) + a `rawIconPlugin` for `~icons/*?raw`; `assetsInclude` for `.riv`/`rive.wasm`; `build.target='es2022'`; `worker.format='es'`. `iconsDir` = `<app-client>/src/icons/kimi`.

**Output:** `outDir = ./web-dist`, `emptyOutDir: true`. Default `index.html` entry only (no multi-entry input like the renderer). `publicDir` = `src/renderer/public` (copies `boot.js`, `favicon.ico`).

**Web stubs (the desktop→web seam)** — `resolve.alias` maps desktop-only modules to inert replacements:
- `web-stubs/EmptyComponent.vue` (`<template><div v-if="false"/></template>`) replaces any path matching `terminal/(TerminalPanel|TerminalDropZone|TerminalResizeHandle|PanelTermTab)\.vue$`, `browser/PanelBrowserTab\.vue$`, `TerminalFontPreview\.vue$`.
- `web-stubs/remoteControlQr.ts` replaces `lib/remoteControlQr` (returns `undefined`; drops `qrcode`).

Stubs are import-path regexes, so the components are still referenced but short-circuited at bundle time. Anything desktop-only not stubbed must self-guard via `window.kimiDesktop?.…`.

**HTML variant:** plugin `kimi-web-html-variant` rewrites `<title>Kimi Code</title>` → `Kimi Code Web`.
**Dev stub:** `rcDevicesStubPlugin` serves canned `/v1/remote/devices` JSON when `KIMI_RC_DEVICES_STUB=1`.
**Proxy:** dev server on `WEB_PORT||5175` (`strictPort:false`) proxies `/api/v1` (ws) + `/api/v2` to `serverTarget`. Preview on `WEB_PREVIEW_PORT||4175`. Renderer dev server by contrast binds `127.0.0.1:5174` with no proxy (embedded server).

---

## 2. Desktop main process (`src/main/`)

**Entry:** `out/main.cjs` built by `tsdown` from `src/main/app/index.ts` — sets app names, registers `app://`/`shot://` schemes, starts crash reporter + logging + shell-env probe, imports `./lifecycle` → `main()`.

**Window lifecycle:** `lifecycle.ts:main()` — single-instance lock, launch tracking, deep-link registration, then on `whenReady`: `registerRendererProtocol`, `initScreenshot`, `buildMenu`, `createWindow`, tray, auto-updater, deep-link routing. Window = `BaseWindow` + a `WebContentsView`; extra windows attached: browser-view, browser-automation, browser-overlay, browser-annotations. White-screen watchdog.

**App URL scheme:** `app://renderer/index.html?kimi_desktop=1&platform=…&kimi_origin=…[&kimi_embedded=1][&kimi_vibrancy=…]#token=…`; serves `desktop-dist` with SPA fallback + path-traversal guard.

**Embedded server** (`src/main/server/`): `startDesktopServer()` calls `startServer({host:'127.0.0.1', port:0, webAssetsDir, corsOrigins:['app://renderer',…], authTokenService:createDesktopAuthTokenService(homeDir), debugEndpoints})`. Per-launch 32-byte base64url secret; `installEmbeddedServerAuthInjection()` injects `Authorization: Bearer <secret>` into renderer→embedded-origin requests. `connect-target.ts`: `{external:true, origin, token}` when `KIMI_SERVER_URL` set, else embedded.

**IPC** — all channels prefixed `kimi:` (~190), single `IPC` const in `ipc-channels.ts`, handlers in `register.ts`, bridge in `preload.ts`. Groups: App/window/shell (theme, open-external, dialog-open/save, open-in, fullscreen, menu-action, shortcut, vibrancy, track, launch-action, deep-link-auth, jump-list, tray-*, dock-icon-choice, selection-context-menu, locale), Power (prevent-system-sleep, set-prevent-lid-sleep), Updates/release, Quit-confirm, Diagnostics (renderer-log, startup-milestone), Terminal (create/input/resize/close + output/exit), Browser (tabs/nav/data/sites/permissions/annotations/receipts/control/overlay), Screenshot, Provider (provider-models-fetch).

**Preload bridge:** `contextBridge.exposeInMainWorld('kimiDesktop', api)` — app controls (`setTheme`, `openExternal`, `showOpenDialog`, `getPathForFile`, `log`, `track`, …), event subscriptions (`onMenuAction`, `onShortcut`, `onFailureToast`, `onUpdateStatus`, `onNativeTerminalOutput/Exit`, all `onBrowser*`, `onScreenshot*`), tray/dock/jump-list, updates, vibrancy/power, terminal, screenshot, and the full `NativeBrowserBridge`. Sub-surfaces have their own preloads (`browser-control-preload.cjs`, `browser-overlay-preload.cjs`, `shotPreload.cjs`, `shotPinPreload.cjs`, `search-worker.cjs`, `browser-receipt-worker.cjs`). Typebox validators shared via `src/shared/`.

**Browser subsystem** (`src/main/browser/`, ~46 files): view lifecycle, automation, agent control + ownership, annotation scripts, dialogs/permissions, sites, data/downloads, receipts (+worker), MCP bridge, overlay/control preloads.
**Terminal** (`src/main/terminal/`): `node-pty` manager, `resolveDefaultShell`, `defaultShellEnv`, SSH targets, init/get/killAll/waitForTerminalExits.
**Screenshot** (`src/main/screenshot/`): native capture + overlay/pin preloads + frame/capture-stream + controller.
**Shell/system:** tray, menu, dock icon, jump list, taskbar, context menu, external links, shortcuts; open-in apps; shell-env probe; power-save blocker; prevent-lid-sleep; provider-models-fetch.
**Deep links:** scheme `kimi-code`; `kimi-code://open?root=…&new=1`, `kimi-code://auth/success`.
**Release/updates:** electron-updater wrapper with rollout gating, canary, release-channel, stable-settings-import.
**Diagnostics:** log, crash-reporter, telemetry, track, trace, startup-milestones, diagnostics-export, incidents, log retention, system metrics.

---

## 3. Shared code (`src/shared/`, 34 files)

Typebox-validated, imported by both main and renderer. `identity.ts` (`DESKTOP_PRODUCT_NAME='kimi-code-desktop'`, `DESKTOP_UI_MODE='desktop'`, `DESKTOP_WINDOWS_APP_ID`, `DESKTOP_DISPLAY_NAME='Kimi Code'`, `DESKTOP_REPLY_STYLE_GUIDE`); browser core (`browser.ts` + `browser-{schema,validator,run,receipt,annotation,data,dialogs,overlay,panel-state,sites,autoplay,sound,user-agent,zoom,control,automation,search,download-status}.ts`); `terminal-activity.ts`; misc (`action-ids`, `error-signature`, `global-shortcut`, `prevent-sleep`, `runtime-environment`, `screenshot-guidance`, `screenshot-pin`, `track-events`). `browser-aot-plugin.mjs` precompiles the typebox schemas for preload builds.

Renderer-side desktop detection: `app-core/src/lib/desktopFlag.ts` — reads compile-time `__KIMI_CODE_DESKTOP__` OR URL query `kimi_desktop`, persists `platform`/`kimi_native_titlebar` to sessionStorage; exports `isDesktop/isMacosDesktop/isWindowsDesktop/isLinuxDesktop/hasCustomTitleBar/hasDesktopBridge()`.

---

## 4. CLI ↔ web serving

**Build→embed:** `apps/kimi-code/scripts/sync-web-dist.mjs` runs `pnpm --filter kimi-code-app run build:web`, asserts `web-dist/index.html`, `rmSync`+`cpSync` `apps/desktop/web-dist` → `apps/kimi-code/dist-web`. Wired as the CLI's `prebuild`. `dist-web` is **not tracked**; `check-web-assets.mjs` fails a build without it.

**Serving:** CLI `apps/kimi-code/src/cli/sub/web/run.ts` resolves `webAssetsDir` (native SEA dir if present, else `<root>/dist-web`; dev returns `undefined` if absent → API-only) and passes it to `startServer`. `kap-server`'s `start.ts` calls `registerWebAssetRoutes(app, dir)` — Fastify `GET /` + `GET /*` with reserved-path 404s (`/api*`, `/documentation*`), SPA fallback to `index.html`, immutable caching for hashed `assets/*`, correct MIME, path-traversal safe.

**Native (SEA) embedding:** web bundle shipped inside a Node SEA blob with a `WebAssetManifest` and extracted at runtime to a home cache with sha256 verification.

**URL/token handoff:** openable URL = `<origin>/#token=<token>`; renderer `api/config.ts` also reads `?kimi_origin=` (persisted to sessionStorage).

---

## 5. `apps/vis` (separate read-only visualiser — contrast)

Stack: **React 19 + Vite + Tailwind v4 + TanStack Query** (`web/`) and **Hono + @hono/node-server** (`server/`). No Electron, no live agent, no WebSocket. Reads `$KIMI_CODE_HOME` session dirs.
- Server `createApp()` mounts `/api` with optional bearer auth (`VIS_AUTH_TOKEN`): sessions list/delete/reveal, detail, wire, agents, blobs, tasks+output, cron, logs, context, imports. Static: single-file gzip HTML when embedded else on-disk with SPA fallback.
- Data access reads `<home>/sessions/<bucket>/session_*/` (`state.json`, `agents/<id>/wire.jsonl`); `context-projector`/`wire-reader`/`blob-resolver` import `agent-core-v2` wire/context types (read-only reuse).
- CLI `kimi vis` decodes the generated `VIS_WEB_GZIP_B64` and starts the vis server on port 0.
- **Differences vs main app:** different server framework (Hono vs Fastify), different frontend (React vs Vue), no live agent/WS, different auth envelope, different dev ports, single-file gzip asset vs hashed asset dir.

---

## 6. Native modules & packaging

`native/` built by `predev`/`build`: `screenshot-window-list` (macOS Objective-C overlay/capture + swift window list; Windows MSVC) and `clamshell-tool` (macOS lid-sleep prevention).
`electron-builder.config.cjs`: appId `com.kimi.code.desktop` (+canary/preview), productName `Kimi Code`, protocols `kimi-code://`, `asar` with `node-pty` unpacked, `extraResources` (desktop-dist, native binaries, tray icons), targets mac dmg+zip / win NSIS / linux AppImage+deb+rpm, `afterPack` icon catalog + canary cache patch, publish to `https://code.kimi.com/kimi-code/desktop/`.
e2e: Playwright Electron with fixtures, dependency-graph projects (`smoke`→`gate-session-api`→`approvals-state`; `gate-turn-engine`→`turns-transcript`; `app-shell`), workers 1; a `main-shim.cjs` blocks native dialogs/shell and can run invisible/quiet.

---

## 7. Dev workflow

- CLI: `pnpm dev` → `tsx src/main.ts`; `dev:server` sets `KIMI_CODE_DEV_SERVER=1` + `main.ts web --no-open --debug-endpoints`.
- Desktop: `pnpm dev` → Vite dev server + `tsdown` (unminified) + Electron with `KIMI_RENDERER_DEV_URL`.
- Web: `pnpm dev:web` → `vite --config vite.web.config.ts` on `:5175` proxying to `KIMI_SERVER_URL` (expects a separately-running daemon). `pnpm build:web` → `web-dist`.
- Renderer server-URL resolution priority: `?kimi_origin=` → `VITE_KIMI_SERVER_HTTP_URL` → page origin → `http://127.0.0.1:58627`.

---

## 8. Minimum to stand up an independent web app + what to drop

**Keep:** (1) the server (`kap-server` `startServer` with `webAssetsDir`, or run `kimi web` and point a browser at it) — everything is `/api/v1` REST + WS on `127.0.0.1:58627`, bearer token; (2) the renderer bundle built with `vite.web.config.ts` (`__KIMI_CODE_DESKTOP__=false`), with the API client (`api/bootstrap.ts` → `createKimiWebApi`); (3) the web stubs + alias rules; (4) the `~icons/kimi` collection + `vite-preset` + title-swap; (5) the existing runtime `window.kimiDesktop?.…` guards.

**Drop:** the entire Electron main process + preloads, the embedded-server bootstrap + `app://` protocol + auth injection, native modules + electron-builder + e2e harness + the multi-entry renderer inputs, desktop-only deps (`electron`, `electron-updater`, `node-pty`, `fabric`, `@xterm/*`, `qrcode`, `@rive-app/canvas`, `semver`, `@modelcontextprotocol/sdk`), and the CLI's sync/SEA plumbing (needed only to embed/serve from the native binary).

**Cross-origin caveat:** desktop serves same-origin and injects `Authorization` at the session layer, so the renderer never manages the token; a cross-origin web app must deliver/refresh the bearer token in its credential store and the server's CORS (`corsOrigins`) must include the new origin, or the browser blocks the preflight.
