# 05 — Reusable UI packages

**Author:** subagent (UI-packages pass) · **Root:** `packages/`
All `private`, `type: module`, consumed as raw TS (`exports` → `./src/*.ts`), no consumer build step. Stack: Vue 3.5.35, `vue-i18n@^11.4.5`, Vite 6.3.3, Vitest 4.1.4, TS 6.0.2.
Layering: `app-i18n` ← `app-ui` ← `{app-markdown, app-composer}` ← `app-components`. `app-components` additionally consumes `app-client` (client/composables/contracts/stores/panel/lib/icons/trace) + `app-core`.

---

## 1. `vite-preset`

`src/index.ts` (91) + `icons.d.ts`/`worker.d.ts`. `kimiRendererViteConfig({root, iconsDir, defines?, target?='es2022'})` → `UserConfig`:
- `plugins: [vue(), rawIconPlugin(icons), Icons({compiler:'vue3', customCollections:{kimi: FileSystemIconLoader(iconsDir)}})]`.
- `define`: `__KIMI_BUILD_TIME__` (ISO), `__KIMI_COMMIT_SHA__` (`git rev-parse HEAD`), `__KIMI_BRANCH__` (`GITHUB_REF_NAME` else `git symbolic-ref`), then caller `defines`.
- `assetsInclude: ['**/*.riv','**/rive.wasm','**/rive_fallback.wasm']`; `build.target=target`; `worker.format='es'`; no `resolve.alias`.
- `rawIconPlugin` (`enforce:'pre'`, id `kimi-raw-icons`) rewrites `~icons/*?raw`/`virtual:icons/*?raw` → a virtual id that unplugin-icons `load`s as `export default "<svg>"`.
Consumers: the desktop renderer (spreads `...preset`, repoints root, multi-entry `rollupOptions.input`, extra defines) and each package's vitest config.

---

## 2. `app-ui` (design system)

42 `.vue` in `src/components/ui/` (41 exported; `TooltipBubble.vue` internal). **Not Tailwind** — pure CSS custom properties + data attributes; imports `markstream-vue/index.px.css` (not the tailwind variant). Deps `app-core`, `app-i18n`; peer `vue`.

**`IconResolverKey`** = `InjectionKey<(name)=>Component|undefined>`; `SIZE_PX {sm:14,md:16,lg:20}`; `Icon.vue` injects + renders `<component class="kw-icon">`.

**Primitives (props):** `ActionCard(disabled; select)` · `AuthStateIcon(kind success|expired|error)` · `Avatar(size)` · `Badge(variant,size,dot)` · `Banner(variant info|warning|danger)` · `Button(variant primary|secondary|ghost|danger|text, size xs|sm|md|lg, disabled, loading, type, icon, trailingIcon, keys)` · `Card(elevated,size)` · `Checkbox`/`Switch`/`RadioCardGroup`/`SegmentedControl(options{value,label,icon?,swatch?})`/`Tabs` · `CommandBar(command)` · `ContextRing(weight,pct,indeterminate,origin)` (pure SVG ring) · `Dialog(open,title,closeOnOverlay,closeOnEsc,size,panelClass,panelStyle,height,padded,hideClose,level,initialFocus,focusOnOpen)` (uses `dialogStack`) · `Divider` · `EmptyState` · `Favicon` · `Field` · `Icon` · `IconButton(size,disabled,pressed,label,tooltip,keys,type)` · `Input(size,type,placeholder,disabled,readonly,error,embedded; focus/select/el)` · `Kbd(keys,variant,literal)` · `Link` · `Menu(role)`/`MenuItem` · `MetricBadge` · `NumberInput` · `PanelHeader` · `Pill(clickable,active,disabled,ariaPressed)` · `ProgressBar` · `ScrollArea(orientation,hideDelay,overscroll; viewport/updateMetrics)` · `Select(options{value,label,disabled?,group?,icon?,trailingIcon?,description?},placeholder,size,disabled,error)` · `Sheet(open,title)` · `Skeleton` · `Spinner` · `StatusDot(status)` · `Textarea` · `Toast` · `Tooltip(text,keys,placement,maxWidth,maxLines)` → `TooltipBubble` · `TopBar(frost)`.

**`toastTypes.ts`:** `ToastVariant`, `ToastPosition`, `ToastAction {label,onClick}`, `ToastOptions {layout, variant?, title?, message?, details?, copyLink?, actions?, body?, duration?, position?, mode:'stack'|'replace', running?, dismissLabel?}`.

**Composables:** `dialogStack` (`openDialogCount`, `pushDialog/removeDialog/topDialogId`), `menuStack` (`openMenuCount`, `anyMenuOpen`, register surfaces), `menuNavigation` (arrow/Home/End/Tab cycling), `pointerMovement` (re-export), `useImeComposition` (keyCode 229 + 100ms composition window), `viewportDismiss`; `lib/selectMenu` (popover flip/clamp math).

**`style.css` (1799)** — the design-token system. ~611 `--*:` declarations:
- **Legacy alias plane:** `--dim/--muted/--faint`, `--line/--line2`, `--canvas`, `--sh/--shc`, `--panel/--panel2/--bg`, `--blue(#1783ff)/--blue2/--soft/--bd/--logo/--bluebg/--blueln`, `--ok/--warn/--star/--err`, `--mono/--sans`, type-scale aliases (`--ui-font-size`→`--ui-b2`, `--content-font-size`→`--md-b1`, `--code-font-size`).
- **Semantic v2 (light):** `--color-bg #ffffff`, `--color-surface #f5f5f5`, `-raised/-overlay/-sunken`, `--color-inline-code-bg`, `--color-well`, media-alpha checkerboard, text ramp `--color-text rgba(0,0,0,.9)`/`-strong`/`-muted(.6)`/`-faint(.45)`/`-on-accent`, `--color-line rgba(0,0,0,.2)`/`-strong`/`--color-subtle(.05)`, scrims, selection, `--color-hover(.03)`, `--color-sidebar-bg #f9fbfc`, `--color-user-bubble-bg`, accent block (`--color-accent #1783ff`/-hover/-soft/-bd), WCAG-tuned status ramp (`--color-success #0e7a38`/-soft/-bd, `--color-warning #a9610a`, `--color-orange #bc4c00`, `--color-danger #c0392b`), diff bands, `--color-done #8250df`, context-role colors, syntax colors, `--color-info/attention/search-match`.
- **Spacing:** `--space-05..--space-8` (2/4/6/8/12/16/20/24/32).
- **Radius:** `--radius-xs(4)..-2xl(20)`, `--radius-composer(32)`, `-full(999)`, concentric-derivation tokens (`--radius-menu-item`, `-select-option`, `-dropdown-row`), `--corner-shape-composer: superellipse(1.5)`, frost `--color-menu-bg-frost`/`--p-menu-backdrop`.
- **z-index:** `--z-base(0)…--z-sticky(100)/dropdown(200)/overlay(300)/modal(400)/modal-dropdown(500)/toast(600)/tooltip(650)/max(9999)`.
- **Shadows:** `--shadow-xs..xl`, `--shadow-menu/input/send`, `--color-menu-bg`.
- **Motion:** `--ease-out cubic-bezier(.16,1,.3,1)`/`--ease-in-out`, `--duration-fast(120)/base(160)/slow(260)`, `--duration-hover-intent(250)/tooltip(300)/spin(700)/flash(1200)`, panel enter/leave.
- **Fonts:** `--font-ui-system` (cross-platform + CJK), `--font-ui/--font-mono/--font-terminal/--font-transcript` (each overridable by boot.js), kbd geometry.
- **Type scale:** `--ui-shift = calc(--base-font − 14px)`; `--ui-t0/t1/t2/b1/b2/c1/c2`; `--md-h1/2/3`, `--md-b1/2/3`; weights; `.text-*` utility classes lock line-height.
- **Focus/selection:** `--p-focus-ring-w`, `--p-focus-ring(-strong)`, `--p-selection`, `--color-code-selection`.
- **Icons/geometry:** `--p-ic-sm/md/lg/dock/empty-ico`, `--p-ring-stroke`, `--p-hairline 0.5px` (→1px on low-DPI).
- **Layout:** `--p-sidebar-w(264)`, `--p-content-max(760)`, `--p-content-wide(920)`, `--p-bubble-max`, `--p-bp-sm(640)/md(980)`, menu heights.
- **Theming:** `:root` light; dark applied by `html[data-color-scheme="dark"]` (legacy + semantic planes) and `@media (prefers-color-scheme: dark) html[data-color-scheme="system"]`; `data-color-scheme` pins `color-scheme` so UA scrollbars match; `data-font-scale small|medium|large|xlarge` → `--base-font 12/14/16/18px`; low-DPI nudges text alpha + hairline; context-role `[data-context-role]` → `--context-color`; `::highlight(kimi-transcript-search*)` registries; inline pill CSS (`.mention-pill`/`.attachment-pill`/`.quote-pill`) + mention-tip hover-card CSS.
**`markdown-tokens.css` (169):** `@property --markdown-edge-*` animatable masks; self-contained `light-dark()` markdown ramp (type sizes, code bg `light-dark(#fff,#292929)`, syntax colors, spacing, code-block geometry, table geometry, image radius); `html[data-font-scale]` sets `--markdown-font-scale`. `markdownColors.test.ts` asserts ≥4.5:1 contrast.

---

## 3. `app-i18n`

Dep `vue-i18n@^11.4.5`; peer `vue`. Exports `.` + `./browser`.
`createKimiI18n({locale?})` → `createI18n({legacy:false, fallbackLocale:'en', messages, warnHtmlMessage:false})`; `detect()` = `localStorage['kimi-locale']` else `navigator.language.startsWith('zh')?'zh':'en'`.
`KimiI18nKey` + `KimiI18nApi {t, locale?}` + `useKimiI18n()` (injected → vue-i18n `useI18n()` → identity).
`browser.ts` exports a standalone `{browserEn, browserZh}` bundle for the Electron main process.
**Locales:** `en.ts` imports 42 namespaced modules (common, app, sidebar, admin, workspace, conversation, status, composer, login, devices, account, providers, model, sessions, approval, question, tasks, thinking, diff, fileTree, filePreview, mediaPreview, mention, warnings, commands, tools, layout, mobile, theme, onboarding, settings, header, sideChat, selection, shortcuts, terminal, panel, browser, browserReference, serverAuth, remoteControl, inspector); `zh.ts` mirrors. `export default {…} as const`.
**Interpolation:** `{param}` incl. inline markup `<kbd>{mod}</kbd>`. **Pluralization:** pipe form `'{n} line | {n} lines'`. **Literal pipe:** `"{'|'}"` idiom (pinned by test).

---

## 4. `app-markdown`

Deps: `app-client`, `app-composer`, `app-core`, `app-i18n`, `app-ui`, `katex@^0.17.0`, `markstream-vue@2.0.19`, `stream-diffs@0.0.2`, `yaml@^2.9.0`. Exports `.`, `./codeScrollbars.css`, `./lib/codeScrollbars`, `./lib/filePathLinks`, `./lib/tableWide`.

**Stack:** `markstream-vue` `MarkdownRender` (+`setCustomComponents`/`enableKatex`/`enableMermaid`/`languageMap`/`getMarkdown`); code highlighting via `stream-diffs/pierre` (`registerCustomTheme`) which wraps **Shiki** → a `<diffs-container>` web component with a shadowRoot; custom themes `markdown-design`/`-dark` map `tokenColors` → `var(--markdown-syntax-*)`; **KaTeX** via `enableKatex()` + a worker; **Mermaid** on-demand via `enableMermaid()` + a worker.

**`Markdown.vue` (1795):** module-scope `setCustomComponents('kimi-markdown', {image: MarkdownImage})` once. Props `text`, `openFile?`, `resolveFilePath?`, `resolveImage?`, `resolveMentionPath?`, `streaming=false`, `stateKey?`. Renders `<Frontmatter>` then `segments = splitDiffFences(rewriteImageSrcs(markdownBody))` — `md` → `<MarkdownRender mode="chat" :final="!streaming" …>`; `diff` → a hand-built `.diff-wrap` with `.diff-line` add/del/hunk/ctx; code-preview fences → Teleported code/preview toggle.
Setup logic: frontmatter parse (YAML, ≤65536); performance plan (`markdownRenderPlan`: code-as-pre past 120k chars / 60k code / 32 fences / one 30k fence); images (`resolveImage` fallback to injected `ResolveImageKey`, `HistoryImageCacheKey`, placeholder data-URI, intrinsic size memory); file-path links (`findFilePathLinks`, 25-extension sticky regex + `COMMON_FILENAMES`, `#L<n>`/`:n`); mention-link rewriting (`classifyMentionHref` → `.mention-pill`); wide tables (`ensureTableWideToggle` + `positionTableActions`); table cell selection (4 formats tsv/md/csv/json); code wrap/line-numbers (`ensureCodeBlockToggles` + `CODE_BLOCK_UNSAFE_CSS` sticky gutter); scroll state restore (per-block wrap/nums, table wide, `<details>`, scroll offsets → `HistoryStateKey`); Mutation/ResizeObserver → `scheduleFileLinkProcessing` (one `nextTick` pass); local-HTML/file link routing + streaming link guard; CJK punctuation + ordered-list marker width; custom scrollbars; singleton raw-DOM tooltips. Scoped styles consume `--markdown-*` and define `markstream-vue` `--ms-*` overrides.
**`lib/`:** clipboard, codeFences, codePreview, **codeScrollbars** (`createCodeScrollbars` → edge-fade masks + overlay bars + pointer/wheel/track drag), codeSelection, codeTheme, codeTooltip, codeWrap, **filePathLinks**, frontmatter(+Metadata), historyImages, imageSizes, imageSources, **inlineMath** (638; hand-written `$…$` matcher avoiding currency false positives, micromark inline rule), linkTooltip, linkUrl, listMarkerWidth, localHtmlLinks, markdownPerformance, markdownWorkers, streamingLinkGuard, tableSelection, tableSource, tableWide, taskListSpacing.
**Patch dependence:** `pnpm-workspace.yaml` patches `markstream-vue@2.0.19` (`patches/markstream-vue@2.0.19.patch`, 513KB, touches `dist/Tooltip.js`+`exports.js`) — a `fadeOutWait` fix so the singleton tooltip fades out (120ms) instead of flickering when the anchor jumps >120px.
**`index.ts`:** `Markdown`, table-selection helpers, `createHistoryImageCache`, `HistoryImageCacheKey`.

---

## 5. `app-composer` — rich-text composer engine

Deps: `app-core`, `immer@^11.1.0`, `micromark@^4.0.2`, ProseMirror (`model/state/view/transform/commands/history/keymap`), `uuid`. Peer `vue`. Exports `.`, `./model`, `./runtime`, `./features/{attachment,mention,quote,pasted-text,browser-reference}`, `./transcript`.

**Document model (`model/schema.ts`):** `composerSchema` = `doc`(block+) → `paragraph`(inline*) → `text` + five **atom inline nodes** (`inline/atom/selectable`, each with `toDOM`+`leafText`): `browser_reference{refId,label}`, `mention{kind file|folder|skill|session, name, path, rawDest?}`, `attachment{attId,name,kind file|folder|image|video,comment?}`, `quote{text,comment?,source?}`, `pasted_text{text}`.
**`wireCodec.ts` — the wire format is Markdown inline links:** mentions `[label](path)` (skill `kimi-code://skill/<name>?path=`, session `kimi-code://session/<wsId>/<id>`), attachments `kimi-code-composer://attachments/<attId>`, quote `…/quote/<text>?source=…?comment=…`, pasted-text `…/pasted-text/<text>`, browser-ref `…/browser-references/<refId>`; `classifyMentionHref`.
**`inlineLinks.ts` (490):** parses via **micromark** (many constructs disabled); `walkLinkCandidates`, `classifyLinkCandidate`, `scanEscapedBlockLinks`; `parseMention/Attachment/Quote/PastedTextLinks`, `splitInlineSegments`; submit rewrites (`rewriteAttachmentLinksForSubmit`, `stripAttachmentLinks`, `degradeForeignAttachmentLinks`, `submitNormalizedText`).
**Other model:** `documentCodec` (`textToDoc`/`docToText`), `positionMapping` (PM pos ↔ text offset), `transactions` (mention/attachment/quote insertions with guard spaces), `snapshot` (durable v1 `{version,doc,attachments,attachmentOrder,browserReferences?,browserCaptures?}` w/ strict limits 8MiB/100k nodes/1000 attachments; `createComposerSnapshot`, `mergeComposerSnapshots`), `clipboard`, `commandText`, `quoteBlocks`, `linkCodec`, `graphemes` (Intl.Segmenter).
**Runtime:** `contracts.ts` (`ComposerEditorOptions`, ~40-method `ComposerEditorApi`), `textField.ts` (`TextFieldLike`), `createEditor.ts` (852; builds `EditorView` with 4 custom node views + placeholder/work-mode-pill chrome overlay + clipboard/drop handling + `role="combobox"`; `dispatchTransaction`; registers into `editorRegistry`), `plugins.ts` (history, undo/redo keymap, trailing-pill caret anchor, slash-command decorations, attachment-inventory + error decorations + browser-reference plugins, clipboard serializer with custom `application/x-kimi-composer` MIME), `editorRegistry.ts` (`runComposerMenuEdit`, live-editor map), `editorStateCache.ts` (LRU 50), `composerPlaceholder.ts`, `workModePill.ts`.
**Features:** `attachment` (custom PM `Step` `AttachmentInventoryStep` + immer-backed inventory, registry plugin, clipboard MIME, adopt/drop entry, pill, target resolution), `mention` (icons/path/match/pill/selectionSync/skillActivation), `quote` (pill), `pasted-text` (pill + edit), `browser-reference` (inventory step, pill, name, time, tooltip).
**`transcript/`:** `ComposerText.vue` (read-only pill renderer), `snapshotBlocks`, `selectionClipboard`, `clipboardBridge`, **`mentionTooltip.ts` (1219)** — the raw-DOM hover-card host, `index.ts`.
**`public.ts`:** `createComposerEditor`, `runComposerMenuEdit`, `ComposerText`, `startMentionTooltip` + types.
`docs/wire-format.md` (308) documents the format.

---

## 6. `app-components`

170 `.vue` + 53 `.ts`. Deps: `@chenglou/pretext`, `@lobehub/icons-static-svg`, `@rive-app/canvas`, `@toon-format/toon`, `@xterm/xterm`+`addon-fit`, `uuid`, `vue-i18n`, the five siblings; peer `shiki`, `vue`. Dir counts: `chat` 51 (+`tool-calls` 38, `tool-calls/browser` 13, `dock` 7), `settings` 31, `composer` 12, `dialogs` 9, `admin` 9, `sidebar` 9, `panel` 5, `mobile` 1, `lib` 8, `composables` 6.

**`index.ts`** re-exports all components + non-component helpers (`chatTurnRendering`, `toolArgs`, `toolRegistry`, `useSessionAdminBatch`, `useAnchoredMenu`, `toolMeta`, `activitySummary`, `useDialogFocus`, `useFileStaleness`, `useSessionDrag` set, `useWorkspaceHoverCard/Rename`, `useWideTableToc`, file-context-menu helpers, browser receipt/live/reference helpers, batch-toast plan). `support.ts` = narrower barrel.

**`chatTurnRendering.ts` (414)** — pure transforms over `ChatTurn`/`TurnBlock`: `userTurnDisplayText`, `turnHasOutput`, `streamingTailIndex`, `turnInteractionParked`, `activityRunTailIndex`, `assistantRenderBlocks` (coalesces thinking+tools into `activity-run`, notifications into one block; card/progress tools standalone), `splitAssistantFold` (memoized fold/visible), `flattenAssistantFold`, `turnToMarkdown`, `turnFinalText`, `turnTocTitle`, `turnWorkMs`, `renderBlockKey`, `toolStackKey`, `normalizePathKey`.
**`chat/ChatPane.vue`** — renders the turn stream: groups assistant turns by `daemonTurnId`, `TurnFold` (folded prefix) + `BlockList` (visible), per-block `ThinkingBlock`/`Markdown`/`ActivityRun`/`ToolCall`/`NotificationCard`, `RequestDebugRow`s, `BrowserSources`, `TurnFilesSummary`, footer; user turns `.u-bub` with `MediaRail`/pills/`ComposerText`; history via `TranscriptList` (windowed) or `VirtualList`. Provides `BrowserToolContextKey`, `CronToolContextKey`, `LatestNotifyToolCallIdKey`, `NotifyUserEnabledKey`, `HistoryImageCacheKey`.
**`chat/` inventory:** layout containers (`HistoryRow`→`HistoryStateKey`, `BlockList`, `TranscriptList`, `VirtualList`, `WorkingIndicator`, `JumpToBottomPill`, `MessageTime`, `TurnFold`); blocks (`ThinkingBlock/Panel`, `ActivityRun`, `ActivityNotice`, `ToolCall`, `StatusGlyph`, `StatusPanel`, `DiffView`, `TurnDiffPanel` (+worker), `TurnFilesSummary`, `ConversationToc`, `BashTaskPanel`); panels (`AgentPanel/DetailPanel`, `SideChatPanel`, `QuestionCard`, `QuestionNotificationCard`, `NotificationCard`, `AskAnswerReceipt`, `AuthMedia`, `MediaRail`, `MediaThumb`, `MediaLightbox`, `SelectionActionBubble`, `TableSelectionContextMenu`, `SessionRatingRow`, `FileContextMenuHost`, `RequestDebugRow`, `OpenInMenu`, `WorkspaceTrustDialog`, `WorkspaceRecentSessions`, `CronNotice`, `GoalNotice`); dock (`GoalPanel`, `PlanPanel`, `TasksPane`, `SubagentGrid`, `TodoCard`, `WorkPill`, `WorkPanelHead`).
**`chat/tool-calls/toolRegistry.ts`** — `resolveToolRenderer(tool, {notifyUserEnabled})` → BrowserTool / MediaTool / AgentTool / SwarmTool / AskUserTool / PlanTool / GoalTool / WaitForTool / BackgroundTaskTool / CronTool / NotifyUserTool / SkillTool / SelectToolsTool / GenericTool (exact tool names in report text). Support: `toolArgs`, `askUserToolParse`, `selectToolsTool`, `goalToolOutput`, `browserToolPresentation` (`kimi.browser/1.0.0` protocol, `@toon-format/toon`), `browserToolView`, `browserActivity/Pages/Retries/Live/Receipts/Context`, `cronToolContext`; the `browser/*.vue` visual set.
**`composer/Composer.vue` (5203)** — the product composer over `app-composer`; props/emits in report text; owns draft/slash/mention/input-history/attachment-upload/paste-image hooks + native menu + browser-reference hosts + `@chenglou/pretext` measurement; exposes load-for-edit/insert-quote/insert-mention/add-files/restore-draft/focus/clear.
**`settings/`:** ProvidersPanel/ProviderForm/AddProviderPage/ManagedProviderView/ProviderModelTable/ProviderBrandIcon/ModelPicker/SecondaryModelPicker; Plugins (Panel/Row/Details/Status/Actions/Capabilities/Icon + `pluginErrorMessage`); HostsPanel/HostTestResult; Font (Page/Row/Preview/OptionPreview/UiPreview/TerminalFontPreview + `fontPreviewChrome`/`fontSettingsLabels`/`terminalPreviewScreen`); `SettingsSubpage` + `useSettingsSubpage`.
**`sidebar/`:** SessionListPanel, WorkspaceDirectory, WorkspaceHoverCard, WorkspaceMenu, SidebarSectionHeader, RcDeviceSwitcher, `useWorkspaceHoverCard`/`useWorkspaceRename`/`groupScopedProps`; top-level `SessionRow`, `PinnedSessionList`, `WorkspaceGroup`, `SessionEmojiPicker`, `WorkspaceIcon`.
**Files/preview:** `FileTree*`, `FilesPanel`, `FilePreview`/`FilePreviewPanel`, `HighlightedCode` (lazy Shiki), `HtmlOpenActions`, `HostNotice`, `GlobalLoading`, `ErrorBoundary`, `AppToasts`, `ResizeHandle`, `KimiCodeWordmark`, `KimiMascot`/`Peek` (Rive), `PinnedSessionList`.
**`admin/`:** SessionAdminView/Table/Menu/Pagination, FilterSelect, MultiSelectMenu, `useSessionAdminBatch`, `pageItems`, `formatAdminTime`.
**`panel/`:** InspectorPane, InspectorHttpDetail, InspectorJson, PanelContextMenu, PanelTabLabel. **`mobile/`:** MobileTopBar. **`lib/`:** toolMeta, activitySummary, openInTarget, displayPath, fileStaleness, css, resizeSteps. **`composables/`:** useAnchoredMenu, useDialogFocus, useFileStaleness, useFileTreePosition, useHostFailureText, useSessionDrag.
**Injection keys defined:** BrowserLiveViewKey, BrowserFaviconSourceKey, BrowserToolContextKey, BrowserReceiptReaderKey, CronToolContextKey, ComposerBrowserReferenceHostKey, ComposerNativeMenuHostKey, SettingsSubpageHostKey, FontPreviewBrandKey. **Consumed:** many from app-core/contracts + app-client/contracts + `panelApiKey` (in ~17 components).
