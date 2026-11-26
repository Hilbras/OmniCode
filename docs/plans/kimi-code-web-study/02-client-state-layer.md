# 02 — Client state layer (`@moonshot-ai/app-client`)

**Author:** subagent (client-state pass) · **Root:** `packages/app-client/`
Framework-agnostic Vue/pinia client layer: pinia stores, one mega-composable, event-stream plumbing, panel framework, contracts, DOM composables, pure `lib/`. The host injects only an API object (`deps.ts`) + a translator, plus a `PanelApi` via injection.

Deps: `app-composer`, `app-core`, `app-i18n`, `app-ui`, `pinia@4.0.3`, `uuid@14`, `photoswipe`. Peer `vue ^3.5`.

---

## 1. Exports (package.json)

| Subpath | Contents |
|---|---|
| `.` | `./composables` + `./contracts` only |
| `./client` | runtime kernel barrel (`useKimiWebClient`, `setKimiClientDeps`, sentinels `SESSIONS_EXPAND_BATCH=5`, `FLAT_SESSIONS_PAGE_SIZE=50`, `SESSIONS_INITIAL_PAGE_SIZE=5`, toast API) |
| `./composables` | all 40 composables |
| `./contracts` | injection keys + product-tracker + composer keymap singletons |
| `./icons` | SVG icon registry (1002 lines; 109 `~icons/kimi/*` + `~icons/ri|tabler/*`; `IconName`, `SIZE_PX {sm:14,md:16,lg:20}`, `getIcon`, `iconSvg`) |
| `./lib` | pure helpers |
| `./panel` | panel framework |
| `./stores` | all pinia stores (deliberately NOT on the root barrel) |
| `./testing` | `workspaceRig` test harness |
| `./trace` | debug trace singleton |

---

## 2. Pinia stores (`src/stores/`, setup-style, one `clientPinia`)

IDs: `kimi.sessions`, `kimi.sessionList`, `kimi.sessionRuntime`, `kimi.sessionViews`, `kimi.workspaces`, `kimi.models`, `kimi.auth`, `kimi.connection`, `kimi.hosts`, `kimi.approvals`, `kimi.permissions`, `kimi.mode`, `kimi.files`, `kimi.notifications`, `kimi.warnings`, `kimi.tasks`, `kimi.agentStates`, `kimi.goal`, `kimi.config`, `kimi.prompt`, `kimi.sessionInfo`, `kimi.pinnedOrder`, `kimi.sessionRating`, `kimi.modelSwitchConfirm`.

Highlights:
- **`sessions`** — canonical flat pool (`sessions`, `activeSessionId`, `pinnedSessionIds`) + `upsertSessionSorted`, pin/unpin, drives `pinnedOrder`.
- **`sessionList`** (1243) — flat/done/grouped paging, tombstone/archive/delete bookkeeping, title-gen (max 3 attempts), abort controllers; `setSessionListHooks`.
- **`sessionRuntime`** — per-session transient write coordination (`pendingModel`, `subagentCardSerials`, `profileWriteChainBySid`, `lastTurnReasonChangeBySession`, `forkInFlightBySession`).
- **`sessionViews`** (523) — sidebar view: unread state, `attentionBySession`/`attentionByWorkspace`, row lists (`workspaceGroups`, `pinnedSessions`, `flatSessionsAll`), `activeSessionTitle`, 30s time clock.
- **`workspaces`** (1061) — workspace list + per-workspace session pagination + fs browse + trust + pins/order/sort.
- **`models`** — catalog/providers/skills per session+workspace, starred models, per-host catalogs; `resolveSendModel`.
- **`auth`** — managed provider status/user/membership; `checkAuth` deduped with epochs → `'proceed'|'retry'|'server-auth-required'`.
- **`connection`** — WS lifecycle (module-level `eventConn` shallowRef), `connectionGeneration`, per-session event counters, session-work baseline with exponential backoff (cap 30s).
- **`hosts`** — SSH/multi-host catalog; `applySnapshot` (diff → hooks), account/login flows.
- **`approvals`** — approvals/questions by session, pending actions, `respondApproval`/`respondQuestion` (code 40902 = already resolved).
- **`permissions`** (353) — the subtle one: `manual|auto|yolo` resolution over explicit/sticky/daemon-default layers, draft generation, submit-prep in-flight, teardown generations.
- **`mode`** — thinking level + plan/swarm/tower/goal per session (mutual exclusivity) + draft modes.
- **`files`** — file tree, git status, diff, mentions; `setFilesHooks`.
- **`notifications`** — browser Notification presence/tags/routing.
- **`warnings`** — toast/notice queue + `pushOperationFailure` (rich error detail + trace).
- **`tasks`/`agentStates`/`goal`** — per-session task lists, agent runtime state/usage/todos, goal objective mode.
- **`config`** — server config/meta, serialized `configWriteQueue`.
- **`prompt`** — optimistic queue, in-flight, steer chains, compaction flags, first-prompt start.
- **`sessionInfo`** — folder git state + context summary per session.
- **`pinnedOrder`** — one unified order over pinned workspaces+sessions.
- **`sessionRating`** — post-turn rating prompt state machine.
- **`modelSwitchConfirm`** — model-switch confirmation gate + compaction wait.

**Dependency shape:** store→store edges are one-directional (sessions ← pinnedOrder; workspaces → sessions/pinnedOrder/files/hosts/prompt/warnings; sessionList → config/hosts/sessions/sessionRating/connection/permissions/sessionViews/workspaces; sessionViews → sessions/workspaces/approvals/hosts/pinnedOrder/prompt). Every store that needs to call back into the runtime exposes `setXHooks`, all wired once by `useKimiWebClient`, always routing failures through `warningsStore().pushOperationFailure`.

---

## 3. Client runtime (`src/client/`)

- **`deps.ts`** — the host-injection seam. `KimiClientDeps {api, t, traceClientEvent?, traceKeyEvent?, sessionExportTraceToJsonl?, onSessionDestroyed?, onSessionDeleted?, onSessionForked?, onWorkspaceDestroyed?, consumeSessionIntent?, onPluginsShelfEvent?}`. Stored in `globalThis.__kimiAppClientDeps`; `getKimiWebApi()` is a lazy `Proxy`. Also `getDeviceApi(hostId)`, `notifySessionDestroyed/Deleted/Forked`, `notifyWorkspaceDestroyed`, `registerArchivedSettingsOpener`, `SessionCreatedSource` union.
- **`useKimiWebClient.ts`** (3595) — the composition root. A `reactive(ExtendedState)` facade whose fields are get/set accessors over the stores; module-level singletons (conversation pools main `maxParked:3` / aux `6`, read scopes, projector, task clock, side chat, model provider, selection, route, prompt pipeline, session actions, boot, admin); ~50 computed + ~80 methods returned. `connectEventsIfNeeded()` opens the WS and routes every handler into stores; `createOnEventHandler` handles `hostsChanged/sessionArchived/sessionRestored/workspace*/pluginsChanged/capabilityChanged`, then `processEvent` → `reduceAppEvent` + store diffs + notifications. `setActiveSessionId`/`forgetSession` tear down ~30 slices. All hooks wired here.
- **`boot.ts`** (326) — staged boot `auth → server → config → sessions → session`, `traceBootStep` (10s pending warn), generation/abort guards; returns `{initialized, bootStage, bootRetries, load, cancel}`.
- **`usePromptPipeline.ts`** (927) — send/steer/queue engine: optimistic message → `submitPrompt`/`steerPrompt`, rollback on failure, `submitWithNetworkRetry` (500/1500ms on network error), `retryWhileOccupied` (takeover on 2nd), queue flush, compaction retry, steer chains. Codes `40402/40410`.
- **`sessionActions.ts`** — export (zip), compact (`'sent'|'queued'|'duplicate'|'compacting'`), fork, undo, reload.
- **`sessionSelection.ts`** — `refreshSessionSidecars`, `fetchSessionIntoList`, `backfillPinnedSession`, `selectSession` (guards + prefetch + URL + scope + perf timing). Code `40401`.
- **`sessionRoute.ts`** — URL routing for chat/session-admin; `writeSessionUrl`, popstate.
- **`sendFailure.ts`/`submitRetry.ts`/`sessionOccupancy.ts`** — failure notices, network retry, occupied/stale handling with confirm dialogs + takeover.
- **`turnFileHistory.ts`** — LRU-cached turn diff/content fetchers (500 entries / 32MB content budget) with abort-aware memoized promises.
- **`useTaskOutputStream.ts`/`useTaskClock.ts`** — task output chunk buffer (rAF-coalesced) + 1Hz task tick.
- **`useSideChat.ts`** (679) — "btw" side-chat agents (targets, drafts, pending closes persisted to localStorage).
- **`useSessionAdmin.ts`** (373) — admin query/filter/selection/paginate + batch archive/restore (chunk 5000).
- **`observationScope.ts`** — current + offscreen AbortControllers; `sessionReadScope`/`workspaceReadScope`.

---

## 4. Composables (`src/composables/`, 40)

**Layout:** `useIsMobile` (640px), `useViewportWidth`, `useSidebarLayout` (220/270/480; persisted), `useResizable`, `usePanelScroll`/`useTranscriptScroll` (binds a scroller to app-core `createScrollController`/LayoutModel; dock-fade + follow threshold), `usePanelSlide`, `useOverlayScrollbar`, `usePointerDragSession` (FLIP), `usePanelTabDrag` (248), `useWrapReorderDrag` (140), `usePanelTabs` (1469 — see §5).
**Composer:** `useComposerDraft` (persisted per session), `useInputHistory` (100/1MB), `useSlashMenu`, `useMentionMenu` (661; files/@/browser/skills/sessions ranking), `useComposerAutoFocus`, `useAttachmentUpload` (351; drag/paste/picker/screenshot), `usePasteImageAutoMention`, `useRunningSendMode`, `useActivityRunFolding`, `useTurnFolding`.
**Transcript:** `useTranscriptScroll`, `useTurnFolding`, `useActivityRunFolding`, `useSelectionQuoteBubble`.
**Dialogs/flows:** `useConfirmDialog` (global single slot), `useAppDialogs` (292; global modal refs + orchestration), `useOAuthLoginFlow` (287; device-code machine), `useWorkspaceTrust`, `useWorkspaceFolderPicker`, `useMcpAuthorization` (449), `useNotification`, `usePlugins` (889; plugins shelf view model).
**Media/preview:** `useFilePreview` (446; text/binary/media loaders).
**Titles/desktop:** `useBrowserTabTitle`, `useDocumentTitle`, `usePageTitle` (canvas favicon), `useCanaryChannel`, `useUpdateStatus`, `useEscInterrupt` (double-Esc), `useFontMetadata`, `useTerminalFonts`.
**Conversation backbone:** `useConversations.createConversationPool` — reactive shallow Map of `{sid,agentId}` entries with `version` refs, rAF-coalesced `handleFrame`, LRU parking, `activate/prefetch/deactivate/release`, `loadOlder` (REST before_ordinal), `whenLoaded`.

---

## 5. Panel framework (`src/panel/` + `composables/usePanelTabs.ts`)

- **`panelRegistry.ts`** — `PanelTabType = file|files|diff|turn-diff|compaction|agent|btw|term|browser|inspector|context`; `PanelTabPolicy = singleton|keyed|always`; `PanelTabDef {type, policy, keyOf?, title, icon, i18nKey, restorable, expandable?}`; `panelLauncherOrder`.
- **`panelApi.ts`** — `PanelApi` + `panelApiKey` injection: `openFile/openAgent/openContext/openTurnDiff/openCompaction/openDiff/openBtw/openTerm/isVisible/isExpanded/activeTabType/activeTabPurePreview/pfcHost/togglePanel`. The seam the host provides so deep UI can open panels.
- **`panelPersistence.ts`** (229) — localStorage snapshots `kimi-web.panel-tabs.v1:`; global 1MB / 100-snapshot / 64KB inline limits; per-type payload whitelisting; destroy hooks for session/btw/workspace.
- **`panelCloseTargets.ts`, `sideChatCloseGuard.ts`, `draftContextKey.ts`**.
- **`usePanelTabs.ts`** (1469) — the generic open/close/key/persist model + per-type openers + browser-tab lifecycle.

**How panels plug in:** panel types + policies in `panelRegistry`; `usePanelTabs` implements the generic logic; the host renders tab content and provides `PanelApi`. `file/diff/turn-diff/compaction/agent` are keyed/singleton; `term/browser/btw` are `always`.

---

## 6. Contracts (`src/contracts.ts`, 153) — injection keys

`LatestNotifyToolCallIdKey`, `NotifyUserEnabledKey`, `PinScrollKey`, `ResolveAgentTaskIdKey`, `ResolveAgentModelKey`, `ResolveAgentTaskStateKey`, `ResolveDetachableTaskKey`, `ResolveSwarmMembersKey`, `ModelDisplayKey`, `FetchTurnFileChangesKey`, `FetchTurnFileContentKey`, `SubagentEffortKey`, `OpenInServiceKey`, `SessionRatingKey`, `SelectionContextMenuKey`, `RevealInFolderKey`, `InsertPathMentionKey`, `OpenWithDefaultAppKey` — plus the **product tracker singleton** (`setProductTracker`/`track`) and the **composer keymap singleton** (`defaultComposerKeymapResolver`, `setComposerKeymapResolver`, `resolveComposerBinding`). (`TranscriptScrollKey`/`PanelApi` live in app-core/panel respectively.)

---

## 7. `lib/` (pure helpers)

composer attachments/draft/snapshot/submit decision; `quoteSelection` (shadow-DOM aware); `sessionReferences` (XML `<referenced_sessions>`); `browserReferenceSubmission` (XML framing); conflict/readiness; `chatGate` (`resolveChatModel`/`computeGateVerdict`; auth codes 40110–40113); `modelQuickSwitch`; `perfTracking` (longtask PerformanceObserver + session-open timing); `trace` (670-line ring-buffered, redacted debug trace → JSONL + session export); `panelTabDrag`/`wrapReorder` (pure geometry); `dockMetrics`/`dockPills`; `appViewportVars`; `mediaPreview` (PhotoSwipe) + `videoThumbnail`; `openFileAttachment`; `draftRestore`; `commandPrompt`; `imeComposition`; `oauthAutoOpen`/`oauthAuthWake`; `browserScreenshotRecovery`.

---

## 8. `icons/` + `testing/`

`icons/icons.ts` (1002): 109 `~icons/kimi/*` (+ Remix/Tabler), `IconName` (~150 literals), `IconEntry {component, svg}`, `getIcon`, `iconSvg`.
`testing/workspaceRig.ts`: `createWorkspaceRig(rawState, deps)` — drives selection/route/prompt/actions/boot with fake deps for tests.

---

## Cross-cutting observations

1. **Single-importer discipline:** `stores` off the root barrel; `client/index.ts` is the real kernel barrel; `contracts.ts` the only key source.
2. **`rawState` is a store facade** — accessor fields keep the ~3500-line computed layer decoupled from store internals.
3. **Hook pattern** — `setXHooks` per store, wired once, failures funnel to `pushOperationFailure`.
4. **Abort/generation discipline everywhere** — after every `await`, a generation/abort check.
5. **Optimistic UI** — prompts keyed by `kimiWeb.promptId`, pruned as turns echo back.
6. **Two transports** — REST via injected `KimiWebApi`; WS via `KimiEventConnection` applied through `createConversationPool` + dedicated stores.
