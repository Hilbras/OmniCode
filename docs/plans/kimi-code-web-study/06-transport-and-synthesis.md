# 06 — Client transport + protocol cross-map + build blueprint

**Author:** lead (this session) · **Sources:** `packages/app-core/src/api/`, `apps/desktop/src/renderer/api/`, and the OmniCode target `packages/{server,transcript,client-contract,API}`.
**Purpose:** the wire-level client (what the browser actually sends/receives) and how it must differ for OmniCode. Companion to reports 01–05 (which cover build/desktop, client state, server routes, renderer UI, and the reusable UI packages).

> **Decisive framing.** The kimi web app is a **Vue 3 renderer** (shared desktop+web build) talking to a **Fastify+ws daemon** (`kap-server`), over a REST envelope + a WS event stream. OmniCode's `packages/server` is the *same lineage* (same envelope, same `transport/ws/v1/` layout) but its WS is **protocol v2** (`client_hello`/`subscribe_v2`/`ack`, `transcript.reset`/`transcript.ops`, seq/epoch cursors, terminal channels) and its render model is the **transcript package**, not kimi's conversation-turns. So: mine kimi for **UI architecture + component inventory + design system + client state patterns**, but write the **wire client against OmniCode's own protocol** (`packages/client-contract`, `packages/server/src/protocol`).

---

## 0. TL;DR architecture

```
            kimi-code (upstream)                          OmniCode (target)
  ┌──────────────────────────────────┐        ┌────────────────────────────────────┐
  │ apps/desktop/src/renderer (Vue)  │        │ apps/<new-web>/  (build target)    │
  │   App.vue (3051) composition root│        │   ← model this on the renderer     │
  │   components/ (69 .vue)          │        │                                    │
  ├──────────────────────────────────┤        ├────────────────────────────────────┤
  │ 7 app-* packages (reusable UI)   │        │ reuse the same layering, vendored  │
  │  app-core(21k) app-client(30k)   │        │ or imported: app-ui/app-markdown/  │
  │  app-components(54k) composer(7k)│        │ app-composer equivalents           │
  │  app-markdown(12k) app-ui(6k) i18n│       │                                    │
  ├──────────────────────────────────┤        ├────────────────────────────────────┤
  │ app-core/api  (client transport) │        │ NEW client core (small): envelope  │
  │  REST envelope + WS v1 subs      │        │  REST + WS v2 (subscribe_v2,       │
  │  conversation turns reducer      │        │  transcript ops reducer)           │
  ├──────────────────────────────────┤        ├────────────────────────────────────┤
  │ kap-server (Fastify+ws, 32k)     │        │ packages/server (Fastify+ws)       │
  │  /api/v1/*  + /api/v1/ws  (v1)   │        │  /api/v1/* + /api/v1/ws (v2)       │
  │  webAssets.ts serves SPA         │        │  webAssets.ts serves SPA           │
  └──────────────────────────────────┘        └────────────────────────────────────┘
```

---

## 1. Repository shape (upstream)

`pnpm@12.5.1`, Node 22, TypeScript 7, Vitest 4, tsdown, oxlint — a near-identical toolchain to OmniCode.

Workspaces (`pnpm-workspace.yaml`): `packages/*`, `apps/*`, `apps/vis/server`, `apps/vis/web`, `tests/scenarios`, `docs`.

Key trees:
- **`apps/desktop`** — the Electron app **and both web builds**. `src/renderer` is the Vite root for *both* the desktop renderer (`vite.renderer.config.ts`) and the web variant (`vite.web.config.ts`). ~201 files / ~37k LOC in `src/renderer`.
- **`apps/kimi-code`** — the CLI/daemon (`kimi web`, `kimi server`). Builds/serves `dist-web`.
- **`apps/vis`** — a *separate* read-only visualiser (Hono server + React web). Architectural contrast only; not the chat app.
- **`packages/kap-server`** — the Fastify+ws daemon (32k LOC): REST + WS + serving the SPA.
- **7 UI packages** (`app-core`, `app-client`, `app-components`, `app-composer`, `app-markdown`, `app-ui`, `app-i18n`) — the reusable client stack. Line counts: app-core 20.7k, app-client 30.2k, app-components 53.7k, app-composer 7.1k, app-markdown 11.6k, app-ui 6.4k, app-i18n 6.8k.
- **`packages/agent-core-v2`** — the DI×Scope agent engine (with `core`, `klient`, `node-sdk`, `acp-server`, `remote-control`, `product`, `oauth`, `minidb`, `telemetry`, `tree-sitter-bash`, `vite-preset`).

**Dependency graph of the UI packages** (moonshot-only edges):
```
app-i18n        (leaf)
  ↑
app-ui  ← app-core
  ↑
app-composer ← app-core, app-client*
app-markdown ← app-core, app-client*, app-composer, app-ui, app-i18n
app-client ← app-composer, app-core, app-i18n, app-ui, vite-preset*
app-components ← app-client*, app-composer*, app-core*, app-i18n*, app-markdown*, app-ui*
```
(`*` = also devDependency.) The renderer sits on top of all of them.

---

## 2. Build system (how the web variant is produced)

Two Vite configs share one root (`src/renderer`):

| | `vite.renderer.config.ts` (desktop) | `vite.web.config.ts` (web) |
|---|---|---|
| `__KIMI_CODE_DESKTOP__` | `true` | **`false`** |
| `__KIMI_DEV_PROXY_TARGET__` | `''` (embedded server) | `KIMI_SERVER_URL || http://127.0.0.1:58627` |
| `__KIMI_CLIENT_VERSION__` | desktop pkg version | `apps/kimi-code` version |
| outDir | `desktop-dist` | **`web-dist`** |
| dev server | `127.0.0.1:5174`, no proxy | `WEB_PORT||5175`, proxies `/api/v1` (ws) + `/api/v2` |
| extra entries | overlay/control/screenshot/pin/capture-host HTML | default `index.html` only |

`@moonshot-ai/vite-preset` (`packages/vite-preset/src/index.ts`) always adds: `@vitejs/plugin-vue`, `unplugin-icons` (a custom `kimi` icon collection + `~icons/*?raw`), `assetsInclude` for `.riv`/`rive.wasm`, `build.target='es2022'`, `worker.format='es'`, and defines `__KIMI_BUILD_TIME__`/`__KIMI_COMMIT_SHA__`/`__KIMI_BRANCH__`.

**Web stubs** (`vite.web.config.ts:83-98`): `resolve.alias` swaps desktop-only modules for inert replacements:
- `TerminalPanel.vue`, `TerminalDropZone.vue`, `TerminalResizeHandle.vue`, `PanelTermTab.vue` → `web-stubs/EmptyComponent.vue` (`<div v-if="false"/>`)
- `browser/PanelBrowserTab.vue` → same empty stub
- `TerminalFontPreview.vue` → empty stub
- `lib/remoteControlQr` → `web-stubs/remoteControlQr.ts` (returns `undefined`; drops the `qrcode` dep)

A `kimi-web-html-variant` plugin rewrites `<title>Kimi Code</title>` → `Kimi Code Web`. An optional `rcDevicesStubPlugin` serves canned `/v1/remote/devices` when `KIMI_RC_DEVICES_STUB=1`.

**Build→serve pipeline:** `apps/kimi-code/scripts/sync-web-dist.mjs` runs `pnpm --filter kimi-code-app run build:web`, then copies `apps/desktop/web-dist` → `apps/kimi-code/dist-web`. `dist-web` is **not tracked**; `check-web-assets.mjs` fails a build with no `dist-web/index.html`. The daemon serves it via `webAssets.ts` when `webAssetsDir` is passed.

**Runtime web-omission gates** (not just aliases): `panelLauncherItems`/`PanelTabs.presentedTabs` filter out `browser`/`term` when `!hasDesktopBridge()`; `visibleSettingsTabs()` hides `browser`,`shortcuts`,`remoteControl`; screenshot/tray/jump-list/quit-confirm/vibrancy/prevent-sleep/native-Open-In/native-picker/dock-icon/selection-menu are all bridge-gated no-ops.

---

## 3. The server (`kap-server`) — what the client talks to

`startServer(opts)` (`src/start.ts:159`): default `127.0.0.1:58627`; instance registry under `<home>/server/instances` (15s heartbeat, pid liveness); **refuses non-loopback binds without TLS**; boots the engine scope via `bootstrap(...)`; builds Fastify (`requestTimeout=0`, validation/serialization compilers neutered, `genReqId=resolveRequestId`→ULID); installs hooks in order — host check → origin/CORS → auth (bearer) → security headers (non-loopback only); registers `/api/v1` routes + WS v1 + optional web assets; listens with port-retry.

**Envelope** (`protocol/envelope.ts`): `{code:int, msg:string, data:T|null, request_id:string, details?:unknown}`. `code===0` success; errors also ride HTTP 200 (the HTTP status is only meaningful for middleware failures).

**Error codes** (`protocol/error-codes.ts`): grouped 40001 validation; 40110–40113 auth; 40401–40421 not-found; 40901–40940 conflict; 41001–41003 expired; 41301–41305 size; 50001–50005 internal; 60001–60002 tool. Middleware adds 40101 Unauthorized, 42901 rate-limit, 40301 host.

**Transport for the browser:** REST `/api/v1/**` + a platform WebSocket `/api/v1/ws`. There is **no SSE**. A separate JSONL-RPC transport (`transport/jsonlRpcStream.ts`, `stdioRpc.ts`, host-proxy `/api/v1/hosts/:id/proxy`) exists for the CLI/ACP/SSH-host paths, not the browser.

**Route surface** (complete `defineRoute` method+path pairs, `src/routes/`):

*meta/health*: `GET /healthz`, `GET /meta`, `GET /kap.md`, `POST /shutdown`.
*auth/oauth*: `GET /auth`; `POST|GET|DELETE /oauth/login`, `POST /oauth/logout`, `GET /oauth/usage|userinfo|region`.
*config*: `GET|POST /config`, `GET /client-configs/{name}`.
*models/providers*: `GET /models`, `POST /models/{tail}`, `GET|POST /providers`, `PUT|DELETE /providers/{id}`, `POST /providers:action`, `POST /providers/{tail}`, `GET /catalog/providers`, `GET /catalog/providers/{id}`.
*sessions*: `POST /sessions`, `GET /sessions/{id}`, `POST /sessions/{id}/profile`, `POST /sessions/{id}/title/generate`, `POST /sessions/{tail}` (action dispatcher), `GET /sessions/{id}/warnings`.
*sessions list/batch*: `GET /sessions`, `POST /sessions::archive`, `POST /sessions::restore`.
*conversation*: `GET /sessions/{id}/agents/{agentId}/turns`, `POST /sessions/{id}/agents/{tail}` (`:close`).
*prompts*: `GET /sessions/{id}/prompts`, `POST /sessions/{id}/prompts`, `POST /sessions/{id}/steer`, `POST /sessions/{id}/prompts::steer`, `POST /sessions/{id}/prompts/{tail}` (`:abort`).
*interactions*: `GET /sessions/{id}/interactions`, `POST /sessions/{id}/interactions/{id}`.
*fs/files*: `POST /sessions/{id}/{tail}` (`fs:<action>`), `POST /workspace/fs::list|search|suggest`, `POST /fs::suggest|mkdir`, `GET /sessions/{id}/fs/*:download`, `GET /fs::browse|home|content`, `POST|GET|DELETE /files[/{id}]`, `GET /sessions/{id}/media/{file_id}`, `GET /sessions/{id}/file-history/changes|content`.
*workspaces/skills/context/env*: `GET|POST /workspaces`, `PATCH|DELETE /workspaces/{id}`, `GET|POST /workspaces/{id}/trust`, `POST /workspaces/{id}/untrust|primary`, `GET /workspaces/project-config-dirs`, `GET /sessions/{id}/skills`, `GET /workspaces/{id}/skills`, `POST /sessions/{id}/skills/{tail}`, `GET /sessions/{id}/context/summary|items[/{id}]`, `GET /sessions/{id}/environment|environments`.
*search*: `POST /search`.
*ops*: `GET /tools`, plugins (`GET|POST /plugins…`, `POST /plugins/preview`), capabilities, mcp (`/mcp/servers…`, `/mcp/auth:*`), hosts (`/hosts…`), remote-control (`/remote-control…`), `POST /sessions/{id}/rating`, `POST /sessions/{id}/export` (zip).

**WebSocket v1** (`transport/ws/v1/`): upgrade at `/api/v1/ws`, auth via `Authorization: Bearer` **or** `Sec-WebSocket-Protocol: kimi-code.bearer.<token>` (`bearerProtocol.ts`). A `WsConnectionV1` registers as a global target; inbound is limited to `{subscribe,unsubscribe,task.watch,task.unwatch,task.stop,task.background}` and a **missing `request_id` closes with 1008**. Server sends `{type:'ping'}` every 10s and drops the socket after 20s silence (1001). Outbound is batched (16ms / 64 frames) with 1 MiB backpressure. Frames:
- control: `response{request_id,code,msg?,task?}`, `ping`/`pong`
- global (sent to every connection): `session`(change created|updated|archived|restored|deleted), `workspace`, `config`, `invalidated{models|plugins}`, `event.host.changed`, `event.capability.changed`
- subscription (carry `session_id`+`agent_id`): `turns`, `turns.removed`, `turns.failed`, `turn.started|ended|updated`, `item.started|ended|updated|removed`, `item.delta`, `notice`, `task.list`, `task`, `task.output`, `agent`, `context`, `goal`, `todo`, `interaction`.

**Subscribe flow**: send `{type:'subscribe',request_id,session_id,agent_ids?:['main']}`, receive `response{code:0}` first, then a `turns` page (latest 10 turns), `task.list` + `agent`/`context`/`goal`/`todo` snapshots, pending `interaction` frames, then live deltas. Older turns come from `GET …/agents/{agentId}/turns?before_ordinal&page_size`.

**Middleware/security** (`src/middleware/`): bearer auth (bypasses OPTIONS, `GET /healthz`, and non-`/api` paths); origin/CORS (same-host, loopback, or `KIMI_CODE_CORS_ORIGINS`; echoes `Access-Control-Allow-*`); host check (`KIMI_CODE_ALLOWED_HOSTS`); in-memory per-IP auth ban (10/60s, non-loopback only); security headers only on non-loopback; `defineRoute` does zod validation in `preHandler` and emits a unified `oneOf` response schema for OpenAPI.

---

## 4. The client transport (`app-core/src/api/`)

`createKimiWebApi({origin, identity, tracer, credentialStore})` returns a `HostRouter` proxy that fans session/workspace/file calls to per-SSH-host `DaemonKimiWebApi` clients (`/api/v1/hosts/{id}/proxy`) and everything else to the local one.

- **`DaemonHttpClient`** (`daemon/http.ts`, 905 lines): `get/getBlob/post/postForm/postZip/put/patch/delete`. URL = `${origin}/api/v1${path}`. Adds `Authorization: Bearer`, `X-Request-Id` (homemade ULID), and identity headers `X-Kimi-Client-Id|Name|Version|Ui-Mode`. 30s default timeout (export 5min, fork 5min). Unwraps the envelope; a non-zero `code` (or HTTP error) throws `DaemonApiError`; 401/40101 calls `credentialStore.markAuthRequired()`. Errors: `DaemonApiError`, `DaemonNetworkError`, `FileTooLargeError`, plus code predicates.
- **`DaemonEventSocket`** (`daemon/ws.ts`, 570 lines): one WS to `/api/v1/ws` (auth via `kimi-code.bearer.<token>` subprotocol). Tracks conversation subscriptions per session, task-output watches, pending subscribes and pending task commands keyed by client-generated `c_<n>` request ids. Reconnect with exponential backoff (cap 30s) and **stale-socket detection** (reconnect if no traffic for 25s, checked every 5s). Subscribe retries with backoff (8 fast attempts then 30s slow), permanent failures `{40001,40401,40930}` not retried. Frame dispatch is by `type` string (see §3).
- **`connectEvents(handlers)`** (`daemon/client.ts:2025`) binds the socket to a `KimiEventHandlers` surface: `onEvent(AppEvent)` (mapped global events), `onInteraction`, `onInteractionsReset`, `onConnectionChange`, `onError`, `onConversation(sessionId,agentId,ConversationFrame)`, `onTaskList`/`onTask`/`onTaskOutput`, `onAgentState`/`onAgentUsage`/`onAgentGoal`/`onAgentTodos`. Returns `KimiEventConnection` (subscribe/unsubscribe/watchTaskOutput/stopTask/backgroundTask/health/reconnect/close).
- **`mappers.ts`** (`toAppEvent`, `toAppInteractionEvent`, `toAppSession`, …) converts wire → app types. **`eventReducer.ts`** folds `AppEvent` into a small `KimiClientState` (sessions, approvals/questions by session, goals, config, warnings).
- **`conversation/`** — the turn model: `types.ts` (`ConversationTurn`{header+items}, `ConversationItem` = user_message|assistant_message|reasoning|tool_call|notification|system, `ConversationEventFrame`, `CONVERSATION_FRAME_TYPES`), `reducer.ts` (`applyConversationFrame`, `mergeLatestPage`, `prependOlderPage`, `undoableOpener`, `turnResult`).
- **Credential store** (`app-core/src/lib/serverAuth.ts`): token from `#token=` URL fragment (then stripped) or `localStorage['kimi-web.server-credential']` (7-day TTL, JSON `{version,credential,expiresAt}`, with legacy migration). `markAuthRequired()` clears + notifies.

---

## 5. The client state layer (`app-client`)

`app-client` is the framework-agnostic brain: pinia stores + one mega-composable + event plumbing + a panel framework + contracts + DOM composables + pure `lib/` helpers. Host injects only an `api` + translator via `setKimiClientDeps` (and a `PanelApi` via injection).

**Stores** (`src/stores/`, all setup-style, all bound to one `clientPinia`): `sessions` (flat canonical pool + pins), `sessionList` (1243 lines; flat/done/grouped paging, tombstones, title-gen), `sessionRuntime` (transient per-session write coordination), `sessionViews` (523; unread, row memos, grouping, time clock), `workspaces` (1061; list + per-workspace pagination + fs browse + trust), `models` (catalog, providers, skills, per-host), `auth` (managed provider), `connection` (WS lifecycle + session-event counters + work baseline), `hosts` (SSH catalog), `approvals`, `permissions` (353; manual|auto|yolo resolution with sticky/draft/daemon-default folds), `mode` (thinking + plan/swarm/tower/goal per session), `files` (tree, git, diff, mentions), `notifications`, `warnings` (toast queue + operation-failure), `tasks`, `agentStates`, `goal`, `config`, `prompt` (the optimistic queue), `sessionInfo`, `pinnedOrder`, `sessionRating`, `modelSwitchConfirm`.

**`useKimiWebClient.ts`** (3595 lines) is the composition root: a `reactive(ExtendedState)` facade whose fields are accessors over the stores; module-level singletons (conversation pools, read scopes, projector, task clock, side chat, model provider, selection, route, prompt pipeline, session actions, boot, admin); ~50 computed fields + ~80 methods returned to the UI. It wires every `setXHooks` once and routes failures through `warningsStore().pushOperationFailure`.

**Key client flows**:
- Boot (`client/boot.ts`): staged `auth → server → config → sessions → session`, with generation/abort guards and `[boot] stage.step` tracing.
- Connect (`connectEventsIfNeeded`): opens the socket once, maps handlers into stores; on reconnect reloads workspaces + reconciles session work.
- Conversations (`composables/useConversations.ts`): `createConversationPool` — a reactive shallow `Map` of `{sessionId,agentId}` entries with `version` refs, LRU parking (`maxParked` 3 main / 6 aux), `activate/prefetch/deactivate`, `handleFrame` (applies `applyConversationFrame`, rAF-coalesced), `loadOlder` (REST `getAgentTurns` before_ordinal), `whenLoaded`.
- Prompt pipeline (`client/usePromptPipeline.ts`, 926 lines): optimistic user message → `submitPrompt` (or `steerPrompt`), rollback on failure, queue flush, compaction handling, steer chaining.
- Panels (`panel/` + `composables/usePanelTabs.ts`, 1469 lines): a `PanelTabType` registry (`file|files|diff|turn-diff|compaction|agent|btw|term|browser|inspector|context`) with per-type `policy` (`singleton|keyed|always`) + `keyOf`; localStorage persistence (`kimi-web.panel-tabs.v1:`) with payload whitelisting and quota fallback; `panelApiKey` is the seam the host provides so deep UI can open panels without importing `usePanelTabs`.

---

## 6. The renderer UI (`apps/desktop/src/renderer`)

**Entry**: `index.html` (calls `public/boot.js` synchronously pre-paint to set `data-color-scheme`, `data-font-scale`, and user font vars → no FOUC) → `main.ts` (trace config, `useFontPrefs`, `setKimiClientDeps`, provides `KimiI18nKey`/`IconResolverKey`/`FontPreviewBrandKey`, toast plugin, platform classes, mount) → `App.vue`.

**`App.vue` (3051 lines)** is the grid shell. Regions: `CustomTitleBar` (Win/Linux) · `Sidebar` + `ResizeHandle` · `ConversationPane` · `SessionAdminView` (v-show alternate main view) · `PanelTabs` (right detail panel) · toggle buttons · `SelectionActionBubble` · terminal panel + drop zone · `ModelPicker`/`ModelSwitchConfirmDialog` · `SettingsDialog` · `StatusPanel`/workspace dialogs · `GlobalLoading` · confirm/pasted-text hosts · mobile sheets · `OnboardingWizard` · screenshot/login/media/context-menu/forced-upgrade overlays. Grid: `grid-template-columns: auto 0 minmax(0,1fr) auto`.

**Component inventory** (69 `.vue`, by region):
- root: `Sidebar`, `UserMenu`, `UpdateIndicator`, `DebugMenu`, `ServerAuthDialog`, `ForcedUpgradeDialog`.
- `chat/`: `ConversationPane` (1527), `ChatDock` (960), `ChatHeader` (542), `ApprovalCard` (972), `TranscriptSearch` (461), `SessionInfo*`, `ChatPane`(pkg), `Composer`(pkg), `WorkPill`, `TodoCard`, `GoalPanel`, `PlanPanel`, `TasksPane`, `SubagentGrid`, `QuestionCard`.
- `panel/`: `PanelTabs` (665), `PanelTabBar` (802), `PanelLauncher`, `panelComponents.ts`, `panelAdapters.ts`.
- `settings/`: `SettingsDialog` (1843), `ShortcutsPanel`, `BrowserSettingsTab`, `ProvidersPanel`, `PluginsPanel`, `HostsPanel`, `RemoteControlPanel`, `FontSettings*`, `PlanUsageCard`, `DockIconPicker`, `LanguageSwitcher`.
- `browser/` (10), `browser-overlay/` (8), `terminal/` (5), `remote-control/` (3), `onboarding/` (3), `mobile/` (2), `dialogs/` (3), `window/` (1).
- standalone windows: `screenshot/` (editor, 1133-line overlay), `pin/`, `capture-host/`, `inspector/` (context panel), plus `browser-control.html`/`browser-overlay.html`.

**Design system**: hand-rolled CSS tokens in `@moonshot-ai/app-ui/src/style.css` (1799 lines) + `markdown-tokens.css`. `renderer/style.css` imports it and adds reset + shell + scrollbars + logo animations + safe-area vars. There is **no Tailwind** (a comment: "Minimal reset (replaces Tailwind preflight)"). Token families: semantic colours (`--color-bg/surface/text/line/accent/sidebar-bg/success|warning|danger…`) with light `:root`, dark under `html[data-color-scheme="dark"]` and `@media (prefers-color-scheme: dark)` for `system`; typography (`--font-ui/mono/terminal/transcript`, type scale `--ui-b2`/`--md-b1`, `--ui-shift`); spacing `--space-*`; radii `--radius-*`; z-index ladder `--z-*`; motion `--ease-*`/`--duration-*`; shadows `--shadow-*`; layout (`--p-content-max`, `--panel-default-w`, …). Theming is driven by `data-color-scheme`/`data-font-scale` on `<html>` + platform classes (`macos-desktop`/`windows-desktop`/`custom-titlebar`/`vibrancy`) + `prefers-reduced-motion`.

**i18n** (`app-i18n`): `createKimiI18n({legacy:false, fallbackLocale:'en'})`, detection via `localStorage['kimi-locale']` else `navigator.language`; ~45 namespaces in `locales/{en,zh}.ts`; `KimiI18nKey` + `useKimiI18n()`.

**Keymap** (`lib/keymap.ts`, 462): a `SHORTCUT_ACTIONS` table (`id, scope, labelKey, defaultBinding, extraBindings?`), binding parse/serialize/match (Apple mod vs ctrl, AltGr guard), override persistence, reserved-binding lists, `effectiveBinding`/`findConflict`.

---

## 7. Reusable UI packages (what to mine)

- **`app-ui`** (6.4k, 44 primitives, 41 exported): `Button/IconButton/Input/Textarea/Select/Checkbox/Switch/Menu/MenuItem/Dialog/Sheet/Toast/Tooltip/Tabs/SegmentedControl/Pill/Badge/Banner/Card/Avatar/Spinner/ProgressBar/Skeleton/StatusDot/ScrollArea/Field/Kbd/Link/EmptyState/Favicon/ContextRing/TopBar/PanelHeader/MetricBadge/RadioCardGroup/NumberInput/ActionCard/AuthStateIcon` (+ internal `TooltipBubble`); composables `dialogStack/menuStack/menuNavigation/pointerMovement/useImeComposition/viewportDismiss`; `lib/selectMenu` (popover flip/clamp math); `IconResolverKey`+`SIZE_PX {sm:14,md:16,lg:20}`. `style.css` is **~611 custom properties** across a legacy-alias plane and a v2 semantic plane, with **three dark selectors** (`html[data-color-scheme="dark"]` for the legacy + semantic planes, and `@media (prefers-color-scheme: dark) html[data-color-scheme="system"]`), driven by `data-color-scheme` + `data-font-scale`. Notable: `--color-*` semantic ramp, `--space-*` 4px grid, `--radius-*` + concentric-derivation tokens, `--z-*` ladder, `--ease-*`/`--duration-*`, `--p-*` layout/geometry, `--p-hairline 0.5px` bumped to `1px` on low-DPI, `--corner-shape-composer: superellipse(1.5)`. This is the design-system substrate — the cleanest thing to reuse wholesale.
- **`app-markdown`** (11.6k): `Markdown.vue` (1795 lines) built on **`markstream-vue@2.0.19`** (pnpm-patched upstream bundle to fix tooltip flicker) + **`katex`** (worker) + **`stream-diffs/pierre`** (Shiki-backed code/diff `<diffs-container>` web component with shadowRoot) + `yaml` frontmatter; on-demand `mermaid`. Layers a large DOM post-processor coordinated by one `nextTick`-coalesced pass driven by Mutation/ResizeObservers: frontmatter, file-path link detection (`lib/filePathLinks.ts`, a 25-extension sticky regex), mention-link rewriting into `.mention-pill`, wide tables + table-cell selection with 4 copy formats (tsv/md/csv/json), code wrap/line-numbers, custom scrollbars + `@property`-driven edge fades (`lib/codeScrollbars.ts`), per-block scroll/window state persistence (`HistoryStateKey`), CJK punctuation/ordered-list polish, and singleton raw-DOM tooltips. Also `markdown-tokens.css` (169) — a self-contained `light-dark()` token ramp (uses `@property` for the animatable edge masks) with a contrast test (`markdownColors.test.ts`). Performance plan disables code-block rendering past 120k chars.
- **`app-composer`** (7.1k): a **ProseMirror**-based rich composer. `model/schema.ts` defines `doc/paragraph/text` plus five **atom inline nodes** `browser_reference|mention|attachment|quote|pasted_text` (each with `toDOM`/`leafText`); **`wireCodec.ts` makes the wire format Markdown inline links** — mentions as `[label](path)` (skill = `kimi-code://skill/<name>`, session = `kimi-code://session/<wsId>/<id>`), attachments = `kimi-code-composer://attachments/<attId>`, quotes/pasted-text/browser-refs = further `kimi-code-composer://` schemes; `inlineLinks.ts` parses them with **micromark**; `documentCodec.ts` (`textToDoc`/`docToText`), `positionMapping.ts` (PM pos ↔ text offset), `snapshot.ts` (validated durable snapshot v1, `mergeComposerSnapshots`). `runtime/createEditor.ts` (852) builds `EditorView` with four custom node views, a placeholder/work-mode-pill chrome overlay, clipboard/drop handling, and returns a ~40-method `ComposerEditorApi`. `features/` = attachment (custom PM `Step` + immer-backed inventory), mention, quote, pasted-text, browser-reference. `transcript/` = read-only renderers (`ComposerText.vue`) + a 1219-line raw-DOM mention-tooltip host. Public API: `createComposerEditor`, `runComposerMenuEdit`.
- **`app-components`** (53.7k, 170 `.vue` + 53 `.ts`): the product view layer. `chatTurnRendering.ts` (414) turns an event-sourced `ChatTurn[]` into `AssistantRenderBlock[]` with fold/visible splitting (`assistantRenderBlocks`, `splitAssistantFold`, `turnToMarkdown`); `chat/ChatPane.vue` renders the turn stream via `TurnFold`+`BlockList`, `TranscriptList`/`VirtualList` (windowed), `ThinkingBlock`, `ActivityRun`, `ToolCall`, `NotificationCard`, `DiffView`/`TurnDiffPanel` (web-worker diff), `QuestionCard`, `ConversationToc`, `MediaRail`/`MediaLightbox`, `SideChatPanel`, `AgentPanel`, `SelectionActionBubble`. `chat/tool-calls/toolRegistry.ts` dispatches normalized tool names → per-tool Vue components (browser/bash/read/edit/grep/glob/web_fetch/todo/task/swarm/ask/plan/goal/wait/cron/notify/skill/…), with `@toon-format/toon` for the browser-tool protocol. Also: `composer/Composer.vue` (5203 lines! the product composer over `app-composer`), `settings/*` (providers, ModelPicker, plugins, hosts, fonts, `SettingsSubpage`), `sidebar/*` (SessionListPanel, WorkspaceGroup, SessionRow, PinnedSessionList), `dialogs/*`, `admin/*`, `panel/InspectorPane`, `files` (`FileTree*`, `FilesPanel`, `FilePreview`, `HighlightedCode`), plus `ResizeHandle`, `AppToasts`, `ErrorBoundary`, `GlobalLoading`, `HostNotice`, `KimiCodeWordmark`, `KimiMascot` (`@rive-app/canvas`). Defines injection keys `BrowserLiveViewKey`, `BrowserFaviconSourceKey`, `BrowserToolContextKey`, `BrowserReceiptReaderKey`, `CronToolContextKey`, `ComposerBrowserReferenceHostKey`, `ComposerNativeMenuHostKey`, `SettingsSubpageHostKey`, `FontPreviewBrandKey`.
- **`vite-preset`** (98 lines): `kimiRendererViteConfig({root, iconsDir, defines})` — the shared build config (§2): `@vitejs/plugin-vue`, `unplugin-icons` (custom `kimi` collection via `FileSystemIconLoader(iconsDir)` + a `~icons/*?raw` virtual loader), `.riv`/`rive.wasm` assets, `target es2022`, `worker.format='es'`, and injected `__KIMI_BUILD_TIME__`/`__KIMI_COMMIT_SHA__`/`__KIMI_BRANCH__`.
- **`app-i18n`** (6.8k): thin `vue-i18n` wrapper — `createKimiI18n({legacy:false, fallbackLocale:'en'})`, locale from `localStorage['kimi-locale']` else `navigator.language` (`zh*`→`zh` else `en`); `KimiI18nKey` injection + `useKimiI18n()` (injection first, global `useI18n()` fallback, identity last); ~42 namespaced locale modules; a separate `./browser` bundle for the Electron main process; brace interpolation + pipe pluralization with `{'|'}` literal escaping.


---

## 8. The engine boundary (`agent-core-v2`)

DI×Scope architecture that OmniCode's `packages/engine` mirrors: `_base/di` (fiber/scope/serviceCollection/cascade), `app/*` (bootstrap, sessionManager, config, plugin, capability, telemetry, environment…), `session/*` (agentLifecycle, sessionContext, mcp, title, usage, workdir…), `agent/*` (loop, toolRegistry, toolExecutor, permissionGate/Policy/Rules, profile, task, interaction, hook, undo…), `wire/*` (`wire.jsonl` event-sourcing + migration), `features/*` (btw, cron, fileHistory, goal, notify, plan, promptPrediction, reminder, sessionInit, skill, swarm, todo, tokenCounting, tower, usage), `remote/*` (SSH/host environments). Feature registration is import-time via a module-level registry (`features/featureRegistry.ts`), exactly like OmniCode.

**Server-side conversation bridge** (`kap-server/src/services/conversation/`): `conversationFeed.ts` (629) subscribes to engine events (`TurnPrompt`, `ContextAppendMessage`, `TurnStep*`, `TurnEnded`, `Interaction*`, `SubagentSpawned`, `TaskStarted`, `FullCompaction*`) and folds them into wire turns/items via `conversationFold.ts` (966); `conversationService.ts` manages per-session feeds; `taskNotifications.ts` builds notification items. This is the server-side reducer that produces the `turns`/`item.*` frames the client consumes.

---

## 9. How OmniCode differs — and why the wire must be OmniCode's own

OmniCode `packages/server` shares the envelope, the `transport/ws/v1/` layout, `webAssets.ts`, `error-codes.ts`, and the `defineRoute` pattern with kimi's `kap-server`. **But the streaming protocol diverged to v2**:

| Concern | kimi-code (studied) | OmniCode (target) |
|---|---|---|
| WS handshake | none (just `subscribe`) | `server_hello` → `client_hello` (+`id`, subscriptions, cursors, agent_filter) → `ack` |
| Subscribe | `subscribe{session_id,agent_ids}` | `subscribe{session_ids,cursors,agent_filter}` **and** `subscribe_v2{session_id,transcript:grade,transcript_since}` |
| Client msg shape | flat, `request_id` | `{type, id, payload}` |
| Server stream | conversation `turns`/`item.*` | `transcript.reset` + `transcript.ops` (operation stream) + seq/epoch journal |
| Catch-up | re-subscribe | `cursors{seq,epoch}` + `resync_required{buffer_overflow|session_recreated|epoch_changed}` + REST `/transcript/ops` catch-up |
| Terminal | desktop-only (native PTY via IPC) | first-class WS channels `terminal_attach/detach/input/resize/close` + `terminal_output/exit` |
| Extra REST | — | `/sessions/{id}/transcript[/ops|/plan|/user-messages]`, `/messages`, `/snapshot`, `/runtime`, `/status`, `/children`, `/goal`, `/terminals`, `/memory`, `/connectors`, `/gui/store`, `/connections` |
| Transcript grades | n/a | `off|turn|block|delta` (`packages/transcript`) |

**OmniCode's own reducible model** (what a new web client should render) is `packages/transcript`: `TranscriptOperation` = `reset | turn.upsert | step.upsert | frame.upsert | append | marker.upsert | taskref.upsert | task.upsert | interaction.upsert | attachment.upsert | todo.upsert | prompt.upsert | meta.merge | items.remove`; frames = `text | thinking | tool | notice`; turns carry `origin` (`user|cron|task|hook|compaction|side|other`) + `state`; a `ViewRegistry` maps `frame.view ?? frame.name` → a renderer. `packages/client-contract` owns the transpont-agnostic `Klient`/`GlobalFacade`/`SessionFacade`/`AgentFacade` shape and the zod contract tables; `packages/API/docs/wire-contract.md` is the generated method/event index.

**Flat event names** the server streams (84 literals in `events-zod.ts`) and the in-repo **TUI** consumes (`apps/omnicode-cli/src/tui/controllers/session-event-handler.ts`) are the canonical client checklist: `turn.started|step.started|step.completed|step.interrupted|step.retrying|turn.ended`, `assistant.delta`, `thinking.delta`, `tool.call.started|tool.call.delta|tool.result|tool.progress|tool.list.updated`, `shell.started|shell.output|shell.completed`, `subagent.spawned|started|completed|failed|cancelled|suspended`, `task.started|task.terminated`, `background.task.started|terminated`, `compaction.started|completed|blocked|cancelled`, `goal.updated`, `skill.activated`, `plugin_command.activated`, `cron.fired`, `hook.result`, `mcp.server.status`, `warning`, `error`, `agent.status.updated`, `session.meta.updated`, `interaction.resolved`, `memory.saved`.

---

## 10. Blueprint: an independent OmniCode web app

**Guiding decisions** (consistent with standing owner scope — see `frontend-scope-discipline`): build a *new* app in one directory; do not fork kimi wholesale; adapt kimi's **UI patterns** but implement the **OmniCode wire** natively (no compat shim needed if the client speaks v2 from the start).

### 10.1 Recommended shape

```
apps/<new-web>/                      # Vite + Vue 3 (mirrors kimi's renderer build)
  index.html  (+ boot.js pre-paint)
  src/
    main.ts                          # provide i18n/icon/toast, mount
    shell/                           # App.vue-equivalent: grid regions
    features/                        # sidebar, chat, panels, settings, dialogs...
    ui/                              # design-system primitives (port of app-ui)
    markdown/                        # markstream-vue + katex wrapper
    composer/                        # ProseMirror composer (port of app-composer)
    state/                           # pinia stores (port of the app-client store set)
    wire/                            # NEW: OmniCode REST+WS-v2 client (envelope + transcript ops)
    i18n/
```

### 10.2 Wire client (the part to write fresh)

1. **REST**: `baseOrigin` from `window.location.origin` (same-origin serving) or `?oc_origin=`/env (dev). Every response is the envelope `{code,msg,data,request_id}`; `code!==0` throws. Bearer token from `#token=` fragment → 7-day localStorage (copy kimi's `serverAuth.ts` logic verbatim).
2. **WS**: connect `/api/v1/ws`, subprotocol `omnicode.bearer.<token>` (verify the exact prefix in `packages/server/src/transport/ws/bearerProtocol.ts`). Handshake: send `client_hello{id,subscriptions?,cursors?,agent_filter?}`, await `ack`; then `subscribe`/`subscribe_v2`. Implement `ping`↔`pong` (nonce), the seq/epoch cursor, and `resync_required` → refetch via REST.
3. **Transcript reducer**: implement `applyOperation` from `packages/transcript/src/ops/apply.ts` (or import the package) and fold `transcript.reset`/`transcript.ops` into a local `AgentTranscript`. Prefer grade `block` or `delta` for a live chat.
4. **Interactions**: read pending via `/sessions/{id}/approvals|questions` or the `interaction`/`interaction.resolved` frames; respond via `POST /sessions/{id}/approvals/{id}` / `/questions/{id}` with `approvalResponseSchema` / `questionAnswerSchema`.
5. **Prompting**: `POST /sessions/{id}/prompts` with `content:[{type:'text',text} | image…]` + optional `agent_id/model/thinking/permission_mode/plan_mode/swarm_mode/skills/prompt_id`; dedupe by `prompt_id`; `GET …/prompts` for `{active,queued}`; abort `POST …/prompts/{id}:abort`; steer `…/prompts::steer`.

### 10.3 Reuse vs rebuild

| Layer | Recommendation |
|---|---|
| Design tokens + primitives | **Port `app-ui`** (or vendor) — framework-neutral, no wire coupling. |
| Markdown | **Port `app-markdown`** (markstream-vue + katex). |
| Composer | **Port `app-composer`** (ProseMirror); keep pills (`mention/attachment/quote/browser-reference`) and `wireCodec`. |
| Store architecture | **Model on `app-client`**: canonical session pool + views + per-session runtime + a `rawState` facade + `setXHooks`. Rebuild against v2 events/transcript instead of kimi's `turns`. |
| Panels | **Port the panel framework** (`PanelTabType` registry + `usePanelTabs` + `panelApiKey`); it is transport-agnostic. |
| Chat rendering | **Model on `app-components/chat/*`** (`ConversationPane`/`ChatDock`/`ApprovalCard`), but drive it from transcript frames. |
| Wire client | **Write fresh** against OmniCode protocol (§9/§10.2). |

### 10.4 Build & serve

- Vite config with `unplugin-icons` (bring your own icon set), `@vitejs/plugin-vue`, `target es2022`, dev proxy `/api/v1` (ws) to the daemon.
- Pre-paint `boot.js` for theme/font to avoid FOUC (kimi's is a good template).
- Output to a `dist-web` dir; the OmniCode CLI already builds+copies a web app via `apps/omnicode-cli/scripts/build-web-asset.mjs` (`pnpm --filter @hilbras/omnicode-web run build` → CLI `dist-web`) and `packages/server/src/routes/webAssets.ts` serves it when `webAssetsDir` is set. Point that filter/script at the new app directory.
- Auth: same-origin serving means the daemon injects/holds the token; cross-origin needs the token in the fragment/localStorage and the daemon's CORS origin list to include your dev origin.

### 10.5 Minimal first slice (vertical)

1. Boot + token + `GET /meta` + `GET /sessions` + `GET /workspaces` → render a session list.
2. `client_hello` → `subscribe_v2(grade:'block')` → apply `transcript.reset` + `transcript.ops` → render transcript (text/thinking/tool frames via a `ViewRegistry`).
3. Composer → `POST /prompts` → live `assistant.delta`/`tool.*` frames → turn boundaries via `turn.started/ended`.
4. Approvals/questions cards wired to `/approvals`/`/questions`.
5. Then: panels (diff/files), settings (config/models/providers), search, file tree, terminal channels.

### 10.6 Risks / watch-items

- **Protocol drift** is the #1 risk: verify exact field names against `packages/server/src/protocol/*` and `packages/client-contract/src/contract/*` before coding each call (the 2026-11-22 study found several import-level mismatches).
- **Transcript grade semantics**: `turn` redacts step arrays to `[]`; use `block`/`delta` for live UI.
- **Cold (on-disk) sessions** may not stream over WS from the daemon; be ready to seed from REST `/sessions/{id}/transcript` (mirrors the OmniCode compat fix noted in memory).
- **One daemon per `OMNICODE_HOME`** — duplicate daemons surface as session-lease `40901`/`50001` errors.
- **Terminal channels** are v2 WS features; a web terminal needs `terminal_attach/input/resize` + `terminal_output/exit` (kimi solved this natively in the desktop, not web — do not copy kimi's web-stub approach).

---

## 11. File/line index (highest-value references, upstream)

- Transport: `packages/app-core/src/api/{createKimiWebApi,index,config}.ts`, `api/daemon/{client,http,ws,wire,mappers,eventReducer,backgroundRequests,sliceEquality}.ts`, `conversation/{types,reducer}.ts`, `lib/serverAuth.ts`, `api/hostRouting.ts`.
- Server: `packages/kap-server/src/{index,start,error-handler,requestLogging}.ts`, `protocol/{envelope,error-codes,pagination,events-zod,ws-control,ws-agent,ws-task,conversation,rest-*.ts}`, `transport/ws/v1/*`, `services/conversation/*`, `middleware/*`, `routes/*`.
- Client state: `packages/app-client/src/client/{useKimiWebClient,usePromptPipeline,boot,sessionActions,sessionSelection,useSideChat,deps,types}.ts`, `stores/*`, `composables/{useConversations,usePanelTabs,useMentionMenu,usePlugins,...}.ts`, `panel/*`, `contracts.ts`, `lib/*`.
- Renderer: `apps/desktop/src/renderer/{main.ts,App.vue,style.css,index.html}`, `components/**`, `composables/**`, `lib/{keymap,nativeBrowser,...}.ts`, `i18n/index.ts`, `api/*`.
- UI packages: `packages/app-ui/src/{style.css,index.ts}`, `app-markdown/src/Markdown.vue`, `app-composer/src/{public.ts,model/schema.ts,model/documentCodec.ts}`, `app-components/src/*`, `vite-preset/src/index.ts`.
- Build/serve: `apps/desktop/vite.web.config.ts`, `apps/kimi-code/scripts/{sync-web-dist,check-web-assets}.mjs`, `apps/desktop/package.json`.
- Engine: `packages/agent-core-v2/src/{index.ts,app,agent,session,wire,features}`.
