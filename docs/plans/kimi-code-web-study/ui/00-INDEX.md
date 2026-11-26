# UI / frontend exhaustive study — index

Every section, button, animation, token, and interaction of the kimi-code web UI, studied at source level (`file:line`), to rebuild it "like it".

**Subject:** `/mnt/sda3/work/projects.old/cli/kimi-code/` · **Rule:** source only (`.vue/.ts/.css/.html/.json`), no docs.
**Total:** ~5,200 lines across 8 surface reports + this index.

| File | Lines | Surface |
|---|---|---|
| `01-shell-sidebar-sessions.md` | 490 | app shell grid + state classes, CustomTitleBar menubar, Sidebar (logo blink, actions, status tabs, folder-drop, footer), session list/rows/groups/pinned/workspace menus, UserMenu/UpdateIndicator/DebugMenu/ServerAuthDialog/ForcedUpgradeDialog, mobile sheets, SearchSessionsDialog |
| `02-chat-transcript-tools.md` | 834 | ConversationPane, ChatPane (daemonTurnId grouping, fold, per-block dispatch, user bubble), `chatTurnRendering`, block/activity components, DiffView/TurnDiffPanel(+worker), media, ConversationToc, TranscriptSearch, the full tool-call registry + all 20+ renderers, SessionInfo/Home/Toggles |
| `03-composer.md` | 595 | Composer.vue (every control/emit/disabled/icon/handler), app-composer chrome runtime (placeholder + work-mode pill, imperative DOM), slash/mention menus, attachment rail/upload, input history, ContextComposition, PastedTextDialog, keymap/running-send |
| `04-chat-dock-approvals-tasks.md` | 646 | ChatDock (work pills, dock metrics, pill collapse, Teleports), dock sub-components, ApprovalCard (every block kind + shortcuts + 220ms animate), QuestionCard, receipts, task/status/goal/cron rendering, Bash/Agent panels |
| `05-panels-files.md` | 437 | panel registry/policy/persistence, usePanelTabs, PanelTabs/TabBar/Launcher chrome + gestures, file tree/preview/staleness, diff/turn-diff/compaction/agent/side-chat/inspector/context panels, desktop browser+terminal shells |
| `06-settings-shortcuts.md` | 613 | SettingsDialog + every tab, the full `SHORTCUT_ACTIONS` keymap, Providers/Model/Plugins/Hosts/Browser/Fonts/Remote-control panels, settings dialogs, animation + shortcut appendices |
| `07-dialogs-overlays-onboarding.md` | 413 | Dialog/Sheet/Menu/Tooltip/Toast primitives + stacks/focus/transitions, confirm + workspace dialogs, LoginDialog + OAuth flow, Model pickers, Onboarding + Mascot, every overlay (screenshot/loupe/pin/browser-overlay/lightbox/status/loading/error/toast/menus) |
| `08-tokens-animations-icons-i18n.md` | 1190 | every CSS custom property (app-ui + markdown + desktop overlay), theming mechanism (3 scheme states/scale/platform/low-DPI), all 66 `@keyframes` + duration/easing table, logo eye-blink + glyph animations, icon collections, fonts/typography, i18n namespaces/counts, favicon pipeline |

## Rebuild cheat-sheet (locations)

- **Design tokens live in `packages/app-ui/src/style.css`** (398 props) + `markdown-tokens.css` (134) + `apps/desktop/src/renderer/style.css` (shell overlay). Not Tailwind.
- **Shell** = `apps/desktop/src/renderer/App.vue` + `style.css`; grid `auto 0 minmax(0,1fr) auto`.
- **Most UI components live in `packages/app-components/`**, not `apps/desktop` (only desktop-specific shells are in the app).
- **Composer engine** = `packages/app-composer/` (ProseMirror); product composer = `app-components/src/composer/Composer.vue`.
- **Chat rendering pipeline** = `app-components/src/chatTurnRendering.ts` + `chat/ChatPane.vue` + `chat/tool-calls/toolRegistry.ts`.
- **Panel framework** = `packages/app-client/src/panel/` + `composables/usePanelTabs.ts`.
- **Theming mechanism** = `data-color-scheme` / `data-font-scale` on `<html>` + boot.js + platform classes.

## Important caveats found during the study

- Web build stubs out: terminal panel tabs, browser panel tab, terminal font preview, remote-control QR (see top-level report 01). Any rebuild that wants a web terminal must implement the server's v2 terminal WS channels (see report 06 §9), not copy kimi's desktop-only path.
- The composer's work-mode pill, placeholder overlay and caret anchor are **imperatively-created DOM**, not Vue — the CSS lives outside the component.
- No voice/mic control exists in the composer.
- `ShortcutsPanel`/`ProvidersPanel` depend on unmount-on-hide (`v-if`) because they own document listeners / refetch-on-mount.
- Git-status tints are in the diff store/panel, not the file tree.
- `controls the wire`: OmniCode speaks protocol v2 (transcript ops), so this UI study informs **layout/components/motion/tokens**, while the data layer must target OmniCode's server (report 06).
