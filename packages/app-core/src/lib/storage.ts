// packages/app-core/src/lib/storage.ts
// Thin, safe wrapper over localStorage: raw read/write/remove plus JSON
// helpers, each guarded with try/catch. No validation, clamping, or enum
// checks here — those stay at call sites. Read helpers return null when the
// key is missing or storage is unavailable, so callers decide their own
// fallback. Centralizes the persisted key strings so each key has a single
// source of truth.

import type { WorkspaceSortMode } from './workspaceOrder';
import { workspaceRootKey } from './rootKey';

export const STORAGE_KEYS = {
  // useOmnicodeWebClient
  permission: 'omnicode-web.permission',
  activeWorkspace: 'omnicode-active-workspace',
  // The ARMED plan intent (unsent toggle, cashed on the next send) — versioned
  // away from planMode, whose pre-intent values mirrored the daemon FACT and
  // must never be loaded as an intent (a stale true would cash planMode:true
  // into the next plain message).
  planArmed: 'omnicode-web.plan-armed',
  swarmMode: 'omnicode-web.swarm-mode',
  goalMode: 'omnicode-web.goal-mode',
  fontScale: 'omnicode-web.font-scale',
  starredModels: 'omnicode-web.starred-models',
  unread: 'omnicode-web.unread',
  onboarded: 'omnicode-web.onboarded',
  colorScheme: 'omnicode-web.color-scheme',
  hiddenWorkspaces: 'omnicode-web.hidden-workspaces',
  collapsedWorkspaces: 'omnicode-web.collapsed-workspaces',
  workspaceOrder: 'omnicode-web.workspace-order',
  workspaceSort: 'omnicode-web.workspace-sort',
  workspaceRecencyFloor: 'omnicode-web.workspace-recency-floor',
  pinnedSessions: 'omnicode-web.pinned-sessions',
  pinnedCollapsed: 'omnicode-web.pinned-collapsed',
  workspaceNameOverrides: 'omnicode-web.workspace-name-overrides',
  notifyEnabled: 'omnicode-web.notify-enabled',
  notifySound: 'omnicode-web.notify-sound',
  inputHistory: 'omnicode-web.input-history',
  // cross-file
  locale: 'omnicode-locale',
  clientId: 'omnicode-web.client-id',
  debug: 'omnicode-web.debug',
  openInDefaultTarget: 'omnicode-web.open-in.default-target',
  // Web's OpenInMenu still uses the pre-rename key. Both entries stay (the
  // persisted key strings are a protocol — never rename or clean up).
  openInLastTarget: 'omnicode-web.open-in.last-target',
  sidebarCollapsed: 'omnicode-web.sidebar-collapsed',
  sidebarWidth: 'omnicode-web.sidebar-width',
  sidebarViewMode: 'omnicode-web.sidebar-view-mode',
  // Mobile switcher sheet's own flat/grouped display preference (defaults to
  // 'flat'; the desktop sidebar's sidebarViewMode defaults to 'grouped' —
  // the two ends never share a value).
  mobileSwitcherViewMode: 'omnicode-web.mobile-switcher-view-mode',
  // Draggable height cap of the sidebar's pinned section (PinnedSessionList,
  // useResizable raw px) — UI-only, same family as sidebarWidth.
  sidebarPinnedHeight: 'omnicode-web.sidebar-pinned-height',
  // Desktop-only custom keyboard shortcuts (docs/native-todos.md): action id →
  // canonical binding (null = unassigned; absent = default). lib/keymap.ts.
  shortcutOverrides: 'omnicode-web.shortcut-overrides',
  // Desktop-only Dock icon preference: 'light' | 'dark' | 'auto' (default).
  // lib/dockIconChoice.ts.
  dockIconChoice: 'omnicode-web.dock-icon-choice',
  // Desktop auto-update: version the user chose to skip (renderer-local).
  updateSkippedVersion: 'omnicode-web.update-skipped-version',
  // Omnicode Canary: canary version the user chose to skip (renderer-local).
  canarySkippedVersion: 'omnicode-web.canary-skipped-version',
  // deprecated cleanups (kept so the removals still fire for old users)
  // planMode mirrored the daemon FACT pre-intent; the armed intent now lives
  // in planArmed and the fact re-folds from /status — never load the old map.
  planMode: 'omnicode-web.plan-mode',
  codeFont: 'omnicode-web.code-font',
  contentAlign: 'omnicode-web.content-align',
  theme: 'omnicode-web.theme',
  thinking: 'omnicode-web.thinking',
  accent: 'omnicode-web.accent',
  notifyOnComplete: 'omnicode-web.notify-on-complete',
  notifyOnQuestion: 'omnicode-web.notify-on-question',
  notifyOnApproval: 'omnicode-web.notify-on-approval',
  soundOnComplete: 'omnicode-web.sound-on-complete',
  // Permission mode lifecycle: explicit choice, sticky timestamp, and the
  // daemon default last folded from /status (stores/permissions.ts).
  permissionExplicit: 'omnicode-web.permission-explicit',
  permissionStickyAt: 'omnicode-web.permission-sticky-at',
  permissionDaemonDefault: 'omnicode-web.permission-daemon-default',
  permissionBySession: 'omnicode-web.permission-by-session',
  towerMode: 'omnicode-web.tower-mode',
  // Font preferences (family/size per target) — lib/fontMetadata + useFontPrefs.
  fontPrefs: 'omnicode-web.fonts',
  // Sidebar session-list state.
  manualUnread: 'omnicode-web.manual-unread',
  hiddenWorkspaceIds: 'omnicode-web.hidden-workspace-ids',
  pinnedWorkspaces: 'omnicode-web.pinned-workspaces',
  pinnedOrder: 'omnicode-web.pinned-order',
  sessionsSectionCollapsed: 'omnicode-web.sessions-section-collapsed',
  pinnedSessionDisplayMode: 'omnicode-web.pinned-session-display-mode',
  workspaceNameOverridesById: 'omnicode-web.workspace-name-overrides-by-id',
  // Conversation view preferences.
  diffViewMode: 'omnicode-web.diff-view-mode',
  sessionInfoPanel: 'omnicode-web.session-info-panel',
  contextInspector: 'omnicode-web.context-inspector',
  browserTabTitle: 'omnicode-web.browser-tab-title',
  sessionMentions: 'omnicode-web.session-mentions',
} as const;

/** The scope token every no-session ("landing page") draft key shares —
 *  also the live-delivery registry key for the empty-session composer's
 *  upload outcomes (see registerLiveComposerEditor in app-composer). */
export const NEW_SESSION_SCOPE = '__new__';

/** Per-session composer draft key. */
export function draftStorageKey(sid: string | undefined): string {
  return `omnicode-web.draft.${sid && sid.length > 0 ? sid : NEW_SESSION_SCOPE}`;
}

/** Per-session composer attachment-draft key (metadata only — the file bytes
    stay on the daemon; see useAttachmentUpload). Mirrors draftStorageKey's
    `__new__` scope for the no-session composer. */
export function attachmentDraftStorageKey(sid: string | undefined): string {
  return `omnicode-web.attachment-draft.${sid && sid.length > 0 ? sid : NEW_SESSION_SCOPE}`;
}

/** Per-session composer draft ATTACHMENT-ENTRY key (the desktop attachment
 *  pill sidecar — a JSON array of registry entries; web never writes it). */
export function draftAttachmentsStorageKey(sid: string | undefined): string {
  return `omnicode-web.draft-atts.${sid && sid.length > 0 ? sid : NEW_SESSION_SCOPE}`;
}

export function safeGetString(key: string): string | null {
  try {
    return globalThis.localStorage.getItem(key);
  } catch {
    return null;
  }
}

export function safeSetString(key: string, value: string): void {
  try {
    globalThis.localStorage.setItem(key, value);
  } catch {
    // storage unavailable (private mode, quota, etc.) — ignore
  }
}

export function safeRemove(key: string): void {
  try {
    globalThis.localStorage.removeItem(key);
  } catch {
    // ignore
  }
}

export function safeGetJson<T>(key: string): T | null {
  const raw = safeGetString(key);
  if (raw === null) return null;
  try {
    return JSON.parse(raw) as T;
  } catch {
    return null;
  }
}

export function safeSetJson(key: string, value: unknown): void {
  try {
    globalThis.localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // ignore
  }
}

/**
 * Per-session unread flags: a session id is "unread" when its value is `true`.
 * Persisted as a compact map of only the `true` entries (cleared sessions are
 * dropped). Backed by a single localStorage key so the sidebar's unread dots
 * survive a page refresh — there is no server-side read cursor.
 */
export function loadUnread(): Record<string, boolean> {
  const raw = safeGetString(STORAGE_KEYS.unread);
  if (!raw) return {};
  try {
    const parsed = JSON.parse(raw) as unknown;
    if (!parsed || typeof parsed !== 'object') return {};
    const out: Record<string, boolean> = {};
    for (const [id, value] of Object.entries(parsed as Record<string, unknown>)) {
      if (value === true) out[id] = true;
    }
    return out;
  } catch {
    return {};
  }
}

/**
 * Apply a partial set of unread changes on top of the latest stored value.
 * Passing only the changed entries (rather than a full in-memory map) is what
 * keeps a clear that landed from another tab from being overwritten by this
 * tab's stale state. A `true` entry marks the session unread; a `false` entry
 * deletes the key (clearing the unread dot).
 */
export function saveUnread(changes: Record<string, boolean>): void {
  const current = loadUnread();
  const merged: Record<string, boolean> = { ...current };
  for (const [id, value] of Object.entries(changes)) {
    if (value) merged[id] = true;
    else delete merged[id];
  }
  safeSetString(STORAGE_KEYS.unread, JSON.stringify(merged));
}

/**
 * Collapsed workspace ids in the sidebar. Persisted as a JSON array of ids so
 * the fold state of each workspace group survives a page refresh. There is no
 * server-side source of truth for this UI-only state.
 */
export function loadCollapsedWorkspaces(): string[] {
  const parsed = safeGetJson<unknown>(STORAGE_KEYS.collapsedWorkspaces);
  if (!Array.isArray(parsed)) return [];
  return parsed.filter((id): id is string => typeof id === 'string');
}

export function saveCollapsedWorkspaces(ids: Iterable<string>): void {
  safeSetJson(STORAGE_KEYS.collapsedWorkspaces, Array.from(ids));
}

/**
 * Fold state of the sidebar's pinned section (PinnedSessionList). UI-only,
 * no server-side source of truth — same rationale as collapsedWorkspaces.
 */
export function loadPinnedCollapsed(): boolean {
  return safeGetJson<boolean>(STORAGE_KEYS.pinnedCollapsed) === true;
}

export function savePinnedCollapsed(collapsed: boolean): void {
  safeSetJson(STORAGE_KEYS.pinnedCollapsed, collapsed);
}

export type SidebarViewMode = 'flat' | 'grouped';

/**
 * Sidebar session-list display: 'grouped' (by workspace — the default) or
 * 'flat' (all sessions across workspaces, newest first). Since the status
 * tabs (open/done/workspaces) became the sidebar's top level, this is the
 * display switch INSIDE the open/done tabs, not a parallel view. UI-only, no
 * server-side source of truth — same rationale as collapsedWorkspaces.
 */
export function loadSidebarViewMode(): SidebarViewMode {
  return safeGetString(STORAGE_KEYS.sidebarViewMode) === 'flat' ? 'flat' : 'grouped';
}

export function saveSidebarViewMode(mode: SidebarViewMode): void {
  safeSetString(STORAGE_KEYS.sidebarViewMode, mode);
}

/**
 * Mobile switcher sheet's session-list display: 'flat' (all sessions across
 * workspaces, newest first — the default) or 'grouped' (by workspace).
 * Deliberately separate from the desktop sidebar's sidebarViewMode: the two
 * ends have different defaults and an explicit choice on one end must not
 * silently flip the other. UI-only, no server-side source of truth.
 */
export function loadMobileSwitcherViewMode(): SidebarViewMode {
  return safeGetString(STORAGE_KEYS.mobileSwitcherViewMode) === 'grouped' ? 'grouped' : 'flat';
}

export function saveMobileSwitcherViewMode(mode: SidebarViewMode): void {
  safeSetString(STORAGE_KEYS.mobileSwitcherViewMode, mode);
}

/**
 * Display order of workspace ids in the sidebar. Persisted as a JSON array so
 * the user can drag workspaces into a custom order that survives a page
 * refresh. There is no server-side source of truth for this UI-only ordering;
 * workspaces absent from the list are treated as "not yet placed" and inserted
 * by the caller (newest first).
 */
export function loadWorkspaceOrder(): string[] {
  const parsed = safeGetJson<unknown>(STORAGE_KEYS.workspaceOrder);
  if (!Array.isArray(parsed)) return [];
  return parsed.filter((id): id is string => typeof id === 'string');
}

export function saveWorkspaceOrder(ids: Iterable<string>): void {
  safeSetJson(STORAGE_KEYS.workspaceOrder, Array.from(ids));
}

/**
 * Sidebar workspace sort mode: 'manual' (the user's dragged order — the
 * default) or 'recent' (groups follow their latest session activity). UI-only,
 * no server-side source of truth — same rationale as workspaceOrder. The key
 * string predates the mode's 2026-07 removal; reviving it restores the old
 * preference for anyone who still has it stored.
 */
export function loadWorkspaceSort(): WorkspaceSortMode {
  return safeGetString(STORAGE_KEYS.workspaceSort) === 'recent' ? 'recent' : 'manual';
}

export function saveWorkspaceSort(mode: WorkspaceSortMode): void {
  safeSetString(STORAGE_KEYS.workspaceSort, mode);
}

/**
 * Per-workspace recency floor (id → epoch ms) backing the 'recent' sort mode.
 * Monotonic — only ever advances while a workspace lives — so archiving or
 * deleting a group's anchor session does not reshuffle the sidebar; another
 * group still overtakes it on real new activity. Persisted so the ordering
 * survives a refresh; entries are dropped when the workspace is removed.
 */
export function loadWorkspaceRecencyFloor(): Record<string, number> {
  const parsed = safeGetJson<unknown>(STORAGE_KEYS.workspaceRecencyFloor);
  if (!parsed || typeof parsed !== 'object') return {};
  const out: Record<string, number> = {};
  for (const [id, at] of Object.entries(parsed as Record<string, unknown>)) {
    if (typeof at === 'number' && Number.isFinite(at)) out[id] = at;
  }
  return out;
}

export function saveWorkspaceRecencyFloor(floor: Record<string, number>): void {
  safeSetJson(STORAGE_KEYS.workspaceRecencyFloor, floor);
}

/**
 * Pinned session ids in the user's manual order. Persisted as a JSON array so
 * the pinned sidebar section and its drag order survive a page refresh. There
 * is no server-side source of truth for pinning (per-device by design); ids
 * whose sessions are archived or deleted are dropped by the client.
 */
export function loadPinnedSessions(): string[] {
  const parsed = safeGetJson<unknown>(STORAGE_KEYS.pinnedSessions);
  if (!Array.isArray(parsed)) return [];
  return parsed.filter((id): id is string => typeof id === 'string');
}

export function savePinnedSessions(ids: Iterable<string>): void {
  safeSetJson(STORAGE_KEYS.pinnedSessions, Array.from(ids));
}

/**
 * Local display-name overrides for workspaces the daemon cannot rename — today
 * that is derived workspaces (a cwd with sessions that was never explicitly
 * registered), which `PATCH /workspaces/:id` rejects with 404. Keyed by
 * workspace root (stable across the derived → registered transition) and
 * applied on top of the daemon list so the rename survives a refresh. Cleared
 * once the daemon accepts a rename for that root.
 */
export function loadWorkspaceNameOverrides(): Record<string, string> {
  const parsed = safeGetJson<unknown>(STORAGE_KEYS.workspaceNameOverrides);
  if (!parsed || typeof parsed !== 'object') return {};
  const out: Record<string, string> = {};
  for (const [root, name] of Object.entries(parsed as Record<string, unknown>)) {
    if (typeof name === 'string') out[root] = name;
  }
  return out;
}

export function saveWorkspaceNameOverrides(overrides: Record<string, string>): void {
  safeSetJson(STORAGE_KEYS.workspaceNameOverrides, overrides);
}

// ---------------------------------------------------------------------------
// Composer draft scope
// ---------------------------------------------------------------------------

/** Scope token for a composer draft: the session id, or the shared no-session
 *  scope for the landing page. */
export function composerSessionScope(sid: string | undefined): string {
  return sid && sid.length > 0 ? sid : NEW_SESSION_SCOPE;
}

/** Per-session composer snapshot key (rich editor document; see app-composer). */
export function draftSnapshotStorageKey(sid: string | undefined): string {
  return `omnicode-web.draft-snapshot.${composerSessionScope(sid)}`;
}

// ---------------------------------------------------------------------------
// Sidebar section + view preferences
// ---------------------------------------------------------------------------

export function loadSessionsSectionCollapsed(): boolean {
  return safeGetJson<boolean>(STORAGE_KEYS.sessionsSectionCollapsed) === true;
}

export function saveSessionsSectionCollapsed(collapsed: boolean): void {
  safeSetJson(STORAGE_KEYS.sessionsSectionCollapsed, collapsed);
}

export type PinnedSessionDisplayMode = 'compact' | 'workspace';

export function loadPinnedSessionDisplayMode(): PinnedSessionDisplayMode {
  return safeGetString(STORAGE_KEYS.pinnedSessionDisplayMode) === 'workspace' ? 'workspace' : 'compact';
}

export function savePinnedSessionDisplayMode(mode: PinnedSessionDisplayMode): void {
  safeSetString(STORAGE_KEYS.pinnedSessionDisplayMode, mode);
}

export type DiffViewMode = 'list' | 'tree';

export function loadDiffViewMode(): DiffViewMode {
  return safeGetString(STORAGE_KEYS.diffViewMode) === 'tree' ? 'tree' : 'list';
}

export function saveDiffViewMode(mode: DiffViewMode): void {
  safeSetString(STORAGE_KEYS.diffViewMode, mode);
}

export function loadSessionInfoPanelEnabled(): boolean {
  return safeGetJson<boolean>(STORAGE_KEYS.sessionInfoPanel) !== false;
}

export function saveSessionInfoPanelEnabled(enabled: boolean): void {
  safeSetJson(STORAGE_KEYS.sessionInfoPanel, enabled);
}

// ---------------------------------------------------------------------------
// Browser tab title composition
// ---------------------------------------------------------------------------

export type BrowserTabTitleToken = 'workspace' | 'session';

export interface BrowserTabTitleSegment {
  id: BrowserTabTitleToken;
  enabled: boolean;
}

export type BrowserTabTitleMode =
  | 'workspace-session'
  | 'session-workspace'
  | 'workspace'
  | 'session'
  | 'none';

export const DEFAULT_BROWSER_TAB_TITLE_SEGMENTS: readonly BrowserTabTitleSegment[] = [
  { id: 'workspace', enabled: true },
  { id: 'session', enabled: true },
];

function normalizeBrowserTabTitleSegments(parsed: unknown): BrowserTabTitleSegment[] {
  if (!Array.isArray(parsed)) return DEFAULT_BROWSER_TAB_TITLE_SEGMENTS.map((s) => ({ ...s }));
  const seen = new Set<BrowserTabTitleToken>();
  const out: BrowserTabTitleSegment[] = [];
  for (const item of parsed) {
    if (!item || typeof item !== 'object') continue;
    const id = (item as { id?: unknown }).id;
    const enabled = (item as { enabled?: unknown }).enabled;
    if ((id === 'workspace' || id === 'session') && !seen.has(id) && typeof enabled === 'boolean') {
      seen.add(id);
      out.push({ id, enabled });
    }
  }
  for (const def of DEFAULT_BROWSER_TAB_TITLE_SEGMENTS) {
    if (!seen.has(def.id)) out.push({ ...def });
  }
  return out;
}

export function parseBrowserTabTitleSegments(raw: string | null): BrowserTabTitleSegment[] {
  if (!raw) return DEFAULT_BROWSER_TAB_TITLE_SEGMENTS.map((s) => ({ ...s }));
  try {
    return normalizeBrowserTabTitleSegments(JSON.parse(raw));
  } catch {
    return DEFAULT_BROWSER_TAB_TITLE_SEGMENTS.map((s) => ({ ...s }));
  }
}

export function loadBrowserTabTitleSegments(): BrowserTabTitleSegment[] {
  return normalizeBrowserTabTitleSegments(safeGetJson<unknown>(STORAGE_KEYS.browserTabTitle));
}

export function saveBrowserTabTitleSegments(segments: readonly BrowserTabTitleSegment[]): void {
  safeSetJson(STORAGE_KEYS.browserTabTitle, normalizeBrowserTabTitleSegments(segments));
}

export function formatBrowserTabTitleMode(
  segments: readonly BrowserTabTitleSegment[],
): BrowserTabTitleMode {
  const enabled = segments.filter((s) => s.enabled).map((s) => s.id);
  if (enabled.length === 2) {
    return enabled[0] === 'session' ? 'session-workspace' : 'workspace-session';
  }
  if (enabled.length === 1) {
    return enabled[0] === 'session' ? 'session' : 'workspace';
  }
  return 'none';
}

// ---------------------------------------------------------------------------
// Workspace selection / pinning (id-keyed; complements the root-keyed
// `workspaceNameOverrides` above)
// ---------------------------------------------------------------------------

export function loadActiveWorkspace(): string | null {
  return safeGetString(STORAGE_KEYS.activeWorkspace);
}

export function saveActiveWorkspace(id: string): void {
  safeSetString(STORAGE_KEYS.activeWorkspace, id);
}

export function loadHiddenWorkspaceIds(): string[] {
  const parsed = safeGetJson<unknown>(STORAGE_KEYS.hiddenWorkspaceIds);
  if (!Array.isArray(parsed)) return [];
  return parsed.filter((id): id is string => typeof id === 'string');
}

export function saveHiddenWorkspaceIds(ids: readonly string[]): void {
  safeSetJson(STORAGE_KEYS.hiddenWorkspaceIds, ids);
}

export function loadPinnedWorkspaces(): string[] {
  const parsed = safeGetJson<unknown>(STORAGE_KEYS.pinnedWorkspaces);
  if (!Array.isArray(parsed)) return [];
  return parsed.filter((id): id is string => typeof id === 'string');
}

export function savePinnedWorkspaces(ids: Iterable<string>): void {
  safeSetJson(STORAGE_KEYS.pinnedWorkspaces, Array.from(ids));
}

export function loadPinnedOrder(): string[] {
  const parsed = safeGetJson<unknown>(STORAGE_KEYS.pinnedOrder);
  if (!Array.isArray(parsed)) return [];
  return parsed.filter(
    (key): key is string =>
      typeof key === 'string' && (key.startsWith('ws:') || key.startsWith('session:')),
  );
}

export function savePinnedOrder(keys: Iterable<string>): void {
  safeSetJson(STORAGE_KEYS.pinnedOrder, Array.from(keys));
}

export function loadWorkspaceNameOverridesById(): Record<string, string> {
  const parsed = safeGetJson<unknown>(STORAGE_KEYS.workspaceNameOverridesById);
  if (!parsed || typeof parsed !== 'object') return {};
  const out: Record<string, string> = {};
  for (const [id, name] of Object.entries(parsed as Record<string, unknown>)) {
    if (typeof name === 'string') out[id] = name;
  }
  return out;
}

export function saveWorkspaceNameOverridesById(overrides: Record<string, string>): void {
  safeSetJson(STORAGE_KEYS.workspaceNameOverridesById, overrides);
}

export interface WorkspaceLocalOverridesMigration {
  hiddenWorkspaceIds: string[];
  nameOverrides: Record<string, string>;
}

/** Fold the legacy root-keyed hidden/name overrides onto workspace ids once the
    daemon has listed the workspaces, so a rename or hide survives the switch to
    id-keyed storage. Returns null when there was nothing legacy to migrate. */
export function migrateWorkspaceLocalOverrides(
  workspaces: readonly { id: string; root: string }[],
): WorkspaceLocalOverridesMigration | null {
  const legacyHidden = safeGetJson<unknown>(STORAGE_KEYS.hiddenWorkspaces);
  const legacyOverrides = safeGetJson<unknown>(STORAGE_KEYS.workspaceNameOverrides);
  if (legacyHidden === null && legacyOverrides === null) return null;
  const idByRootKey = new Map<string, string>();
  for (const w of workspaces) {
    const key = workspaceRootKey(w.root);
    if (!idByRootKey.has(key)) idByRootKey.set(key, w.id);
  }
  let hidden = loadHiddenWorkspaceIds();
  if (legacyHidden !== null) {
    if (Array.isArray(legacyHidden)) {
      const mapped = legacyHidden
        .filter((root): root is string => typeof root === 'string')
        .map((root) => idByRootKey.get(workspaceRootKey(root)))
        .filter((id): id is string => id !== undefined);
      if (mapped.length > 0) hidden = [...new Set([...hidden, ...mapped])];
    }
    safeRemove(STORAGE_KEYS.hiddenWorkspaces);
    saveHiddenWorkspaceIds(hidden);
  }
  let overrides = loadWorkspaceNameOverridesById();
  if (legacyOverrides !== null) {
    if (typeof legacyOverrides === 'object' && !Array.isArray(legacyOverrides)) {
      let changed = false;
      const next = { ...overrides };
      for (const [root, name] of Object.entries(legacyOverrides as Record<string, unknown>)) {
        if (typeof name !== 'string') continue;
        const id = idByRootKey.get(workspaceRootKey(root));
        if (id === undefined) continue;
        next[id] = name;
        changed = true;
      }
      if (changed) overrides = next;
    }
    safeRemove(STORAGE_KEYS.workspaceNameOverrides);
    saveWorkspaceNameOverridesById(overrides);
  }
  return { hiddenWorkspaceIds: hidden, nameOverrides: overrides };
}
