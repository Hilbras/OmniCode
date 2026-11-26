// Files domain store (P12).
//
// Truth source for the ~/diff line-by-line view state (selected path, parsed
// rows, async full-text highlighting, empty-file flag) and the per-session git
// status. The actions below moved verbatim from client/useWorkspaceState.ts
// (loadFileDiff / clearFileDiff / loadGitStatus / readFileContent) — their
// only cross-domain reads are the active session id (sessions store) and the
// session-pool pullRequest mirror (sessions store's updateSession action).

import { ref } from 'vue';
import { defineStore } from 'pinia';
import { isDaemonApiError } from '@hilbras/app-core/api';
import type { AppSession, FsEntry, ReadRequestOptions } from '@hilbras/app-core/api';
import { logWarn, pathRelativeTo, resolveLocalPath } from '@hilbras/app-core/lib';
import { parseDiff, type DiffViewLine } from '@hilbras/app-core/client';
import { buildFullDiffTexts, type DiffFullTexts } from '@hilbras/app-core/client';
import type { FileItem, FilePreviewRequest } from '@hilbras/app-core/client';
import { getOmnicodeWebApi } from '../client/deps';
import type { GitStatusEntry } from '../client/types';
import { track } from '../contracts';
import { sessionsStore } from './sessions';
import { clientPinia } from './pinia';

const FS_PATH_NOT_FOUND_CODE = 40409;
const FILE_SEARCH_LIMIT = 20;

/** Workspace root a file-tree listing reads from when the caller is not a
 *  session (a draft/registered workspace has no session fs: siblings). */
export interface FileTreeWorkspaceScope {
  workspaceId?: string;
  root: string;
}

/** Per-key file-tree state: children by store path, in-flight flag, expanded
 *  flag, and the last listing failure. Paths are workspace-relative, the same
 *  shape the session fs:list returns. */
export interface FileTreeSessionState {
  children: Record<string, FsEntry[]>;
  loading: Record<string, boolean>;
  expanded: Record<string, boolean>;
  failed: Record<string, boolean>;
}

function emptyFileTreeSessionState(): FileTreeSessionState {
  return {
    children: Object.create(null) as Record<string, FsEntry[]>,
    loading: Object.create(null) as Record<string, boolean>,
    expanded: Object.create(null) as Record<string, boolean>,
    failed: Object.create(null) as Record<string, boolean>,
  };
}

export interface FileSearchOptions {
  signal?: AbortSignal;
  /** Absolute root to search; the daemon's fs:suggest takes bare roots, so
   *  this works without a registered workspace. */
  root?: string;
}

export type FileSearch = (query: string, options?: FileSearchOptions) => Promise<FileItem[]>;

/** Narrow the fs:git_status PR payload to the session-pool shape. The daemon
 *  normalizes `state` to open/closed/merged (anything else fails its parse and
 *  comes back as null), so an unrecognized value means a newer daemon — treat
 *  it as no-PR rather than render a chip with unknown styling. */
function toSessionPullRequest(
  pr: { number: number; state: string; url: string } | null,
): AppSession['pullRequest'] {
  if (!pr) return null;
  if (pr.state !== 'open' && pr.state !== 'closed' && pr.state !== 'merged') return null;
  return { number: pr.number, state: pr.state, url: pr.url };
}

function samePullRequest(a: AppSession['pullRequest'], b: AppSession['pullRequest']): boolean {
  const aMissing = a === null || a === undefined;
  const bMissing = b === null || b === undefined;
  if (aMissing || bMissing) return aMissing && bMissing;
  return a.number === b.number && a.state === b.state && a.url === b.url;
}

export const useFilesStore = defineStore('omnicode.files', () => {
  // ~/diff line-by-line view: the file the user tapped + its parsed unified diff.
  // Loaded on demand via loadFileDiff(); cleared when the file list is shown.
  const selectedDiffPath = ref<string | null>(null);
  const fileDiffLines = ref<DiffViewLine[]>([]);
  const fileDiffLoading = ref(false);
  // Full old/new texts behind the open diff (full-file syntax highlighting);
  // null until the async two-sided read completes.
  const fileDiffTexts = ref<DiffFullTexts | null>(null);
  // True when the diff is empty because the file is a 0-byte new file (vs. "no
  // changes"): drives the dedicated empty-file state in the diff view.
  const fileDiffEmptyFile = ref(false);

  const gitStatusBySession = ref<Record<string, GitStatusEntry>>({});

  /**
   * Read file content for the active session.
   * Returns the file metadata + content (including path), or null on error or
   * no active session. A genuinely-absent path (fs.path_not_found) is RETHROWN
   * instead of nulled — the file preview maps it to a dedicated not-found
   * state, which a shared "read failed" can't express.
   */
  async function readFileContent(path: string): Promise<{
    path: string;
    content: string;
    encoding: 'utf-8' | 'base64';
    mime: string;
    languageId?: string;
    isBinary: boolean;
    size: number;
    lineCount?: number;
  } | null> {
    const sid = sessionsStore().activeSessionId;
    if (!sid) return null;
    try {
      const api = getOmnicodeWebApi();
      const result = await api.readFile(sid, { path });
      return {
        path: result.path,
        content: result.content,
        encoding: result.encoding,
        mime: result.mime,
        languageId: result.languageId,
        isBinary: result.isBinary,
        size: result.size,
        lineCount: result.lineCount,
      };
    } catch (err) {
      logWarn('[omnicode] readFileContent failed for', path, err);
      if (isDaemonApiError(err) && err.code === FS_PATH_NOT_FOUND_CODE) throw err;
      return null;
    }
  }

  async function loadFileDiff(path: string): Promise<void> {
    const sid = sessionsStore().activeSessionId;
    if (!sid) return;
    selectedDiffPath.value = path;
    fileDiffLines.value = [];
    fileDiffTexts.value = null;
    fileDiffEmptyFile.value = false;
    fileDiffLoading.value = true;
    try {
      const api = getOmnicodeWebApi();
      const result = await api.getFileDiff(sid, path);
      // Guard against a stale response when the user tapped another file or
      // switched sessions — later awaits re-check the same pair.
      if (selectedDiffPath.value !== path || sessionsStore().activeSessionId !== sid) return;
      const rows = parseDiff(result.diff);
      fileDiffLines.value = rows;
      if (rows.length === 0) {
        // An empty (0-byte) new file has no line diff — git has nothing to
        // add — and the generic "no line changes" state would wrongly read
        // as "nothing changed". Read the file to tell the two apart.
        const file = await readFileContent(path).catch(() => null);
        if (selectedDiffPath.value !== path || sessionsStore().activeSessionId !== sid) return;
        fileDiffEmptyFile.value = file !== null && file.size === 0;
        return;
      }
      // The rows are renderable now — don't keep the spinner up for the
      // optional full-file highlighting, which fills in asynchronously and
      // falls back to fragment mode when unavailable.
      fileDiffLoading.value = false;
      const texts = await buildFullDiffTexts(rows, {
        truncated: result.truncated,
        readNewText: async () => {
          const file = await readFileContent(path).catch(() => null);
          if (!file || file.isBinary || file.encoding !== 'utf-8') return null;
          return file.content;
        },
      });
      // The file read is a second await — re-check staleness before committing.
      if (selectedDiffPath.value !== path || sessionsStore().activeSessionId !== sid) return;
      fileDiffTexts.value = texts;
    } catch (err) {
      // A single file's diff failing (a new/untracked/binary/deleted file the
      // daemon can't diff) is LOCAL to this pane, not a session-level fault — the
      // DiffView already shows a graceful "no diff" state when the lines are
      // empty. Surfacing it as a global "omnicode server api" error toast on a routine
      // file click is disproportionate, so log it for the trace export instead.
      if (selectedDiffPath.value === path) fileDiffLines.value = [];
      logWarn('[loadFileDiff] diff unavailable for', path, err);
    } finally {
      if (selectedDiffPath.value === path) fileDiffLoading.value = false;
    }
  }

  /** Close the ~/diff line-by-line view and return to the changed-file list. */
  function clearFileDiff(): void {
    selectedDiffPath.value = null;
    fileDiffLines.value = [];
    fileDiffTexts.value = null;
    fileDiffEmptyFile.value = false;
    fileDiffLoading.value = false;
  }

  /** Load git status for a session — defensive, never throws */
  async function loadGitStatus(sessionId: string, options?: ReadRequestOptions): Promise<void> {
    if (options?.signal?.aborted) return;
    try {
      const api = getOmnicodeWebApi();
      const result = await api.getGitStatus(sessionId);
      if (options?.signal?.aborted) return;
      // Per-key write (not a record replacement) — the applyRecordDiff
      // discipline for record slices (spec §5).
      gitStatusBySession.value[sessionId] = result;
      // The sidebar row's PR chip reads session.pullRequest, which otherwise
      // only the v2 list's git domain seeds (WS events never carry it) —
      // mirror the fresh value into the pool so the row updates together
      // with the header. Guarded by a field compare: loadGitStatus runs on
      // every session select, so an unchanged PR must not churn the pool.
      const pr = toSessionPullRequest(result.pullRequest);
      sessionsStore().updateSession(sessionId, (s) =>
        samePullRequest(s.pullRequest, pr) ? s : { ...s, pullRequest: pr },
      );
    } catch {
      // Stale/old sessions may 404 — leave undefined, no crash
    }
  }

  /** Drop a session's git status (forgetSession teardown). */
  function clearSessionGitStatus(sid: string): void {
    delete gitStatusBySession.value[sid];
  }

  // File tree: per-key listing state (a session id, or `workspace:<cwd>` when
  // no session exists yet). The tree reads lazily per directory; refresh keeps
  // the expanded set and re-reads it.
  const fileTreeBySession = ref<Record<string, FileTreeSessionState>>({});
  const fileTreeSeqs = new Map<string, number>();
  const fileTreeRootByWorkspace = ref<Record<string, string>>({});

  function fileTreeState(treeKey: string): FileTreeSessionState {
    let state = fileTreeBySession.value[treeKey];
    if (state === undefined) {
      state = emptyFileTreeSessionState();
      fileTreeBySession.value[treeKey] = state;
    }
    return state;
  }

  /** The remembered root for a workspace when it is still one of `roots`,
   *  else the first root, else the working directory. */
  function resolveFileTreeRoot(
    workspaceId: string | null,
    roots: readonly string[],
    cwd: string,
  ): string {
    const remembered = workspaceId === null ? undefined : fileTreeRootByWorkspace.value[workspaceId];
    return remembered !== undefined && roots.includes(remembered) ? remembered : (roots[0] ?? cwd);
  }

  function selectFileTreeRoot(
    workspaceId: string | null,
    roots: readonly string[],
    root: string,
    cwd: string,
  ): void {
    if (workspaceId === null || root === resolveFileTreeRoot(workspaceId, roots, cwd)) return;
    if (!roots.includes(root)) return;
    fileTreeRootByWorkspace.value = { ...fileTreeRootByWorkspace.value, [workspaceId]: root };
    track('file_tree_root_switched', {});
  }

  /** List one directory for the tree. A session reads through its fs:list
   *  (relative paths); a session-less workspace reads through the daemon's
   *  folder browser and maps the absolute entries back to root-relative
   *  store paths. */
  async function listFileTreeEntries(
    treeKey: string,
    path: string,
    workspace: FileTreeWorkspaceScope | undefined,
  ): Promise<FsEntry[]> {
    const api = getOmnicodeWebApi();
    if (workspace === undefined) {
      const result = await api.listDirectory(treeKey, { path });
      return result.items;
    }
    const result = await api.browseFs(resolveLocalPath(workspace.root, path));
    if (result.path === '') throw new Error('workspace browse failed');
    return result.entries.map((entry) => ({
      path: pathRelativeTo(entry.path, workspace.root) ?? entry.path,
      name: entry.name,
      kind: entry.isDir ? 'directory' : 'file',
      modifiedAt: '',
    }));
  }

  async function loadFileTreeChildren(
    treeKey: string,
    path: string,
    workspace?: FileTreeWorkspaceScope,
  ): Promise<void> {
    const state = fileTreeState(treeKey);
    if (state.loading[path] === true) return;
    const seqKey = `${treeKey}:${path}`;
    const seq = (fileTreeSeqs.get(seqKey) ?? 0) + 1;
    fileTreeSeqs.set(seqKey, seq);
    state.loading[path] = true;
    state.failed[path] = false;
    try {
      const items = await listFileTreeEntries(treeKey, path, workspace);
      const current = fileTreeBySession.value[treeKey];
      if (fileTreeSeqs.get(seqKey) !== seq || current === undefined) return;
      current.children[path] = items;
    } catch (err) {
      const current = fileTreeBySession.value[treeKey];
      if (fileTreeSeqs.get(seqKey) !== seq || current === undefined) return;
      logWarn('[omnicode] loadFileTreeChildren failed for', path, err);
      current.failed[path] = true;
    } finally {
      const current = fileTreeBySession.value[treeKey];
      if (fileTreeSeqs.get(seqKey) === seq && current !== undefined) {
        current.loading[path] = false;
      }
    }
  }

  async function toggleFileTreeDir(
    treeKey: string,
    path: string,
    workspace?: FileTreeWorkspaceScope,
  ): Promise<void> {
    const state = fileTreeState(treeKey);
    if (state.expanded[path] === true) {
      delete state.expanded[path];
      return;
    }
    state.expanded[path] = true;
    if (state.children[path] === undefined) {
      await loadFileTreeChildren(treeKey, path, workspace);
    }
  }

  /** Re-read the root and every expanded directory; drop cached children of
   *  collapsed directories so a later open sees fresh entries. */
  async function refreshFileTree(
    treeKey: string,
    workspace?: FileTreeWorkspaceScope,
  ): Promise<void> {
    const state = fileTreeBySession.value[treeKey];
    const paths = new Set<string>(['.']);
    if (state !== undefined) {
      for (const [path, on] of Object.entries(state.expanded)) {
        if (on) paths.add(path);
      }
      for (const path of Object.keys(state.children)) {
        if (!paths.has(path)) delete state.children[path];
      }
    }
    await Promise.all(
      [...paths].map((path) => loadFileTreeChildren(treeKey, path, workspace)),
    );
  }

  // The file the FilesPanel last previewed per tree key, so reopening a
  // session restores the panel instead of dropping back to the empty state.
  const filePreviewTargetBySession = ref<Record<string, FilePreviewRequest | null>>({});

  function clearSessionFileTree(treeKey: string): void {
    delete fileTreeBySession.value[treeKey];
    for (const key of fileTreeSeqs.keys()) {
      if (key.startsWith(`${treeKey}:`)) fileTreeSeqs.delete(key);
    }
    delete filePreviewTargetBySession.value[treeKey];
  }

  function filePreviewTargetOf(treeKey: string): FilePreviewRequest | null {
    return filePreviewTargetBySession.value[treeKey] ?? null;
  }

  function setFilePreviewTarget(treeKey: string, target: FilePreviewRequest | null): void {
    filePreviewTargetBySession.value[treeKey] = target;
  }

  // Sticky capability flag: a daemon predating fs:suggest answers with a bare
  // 404 — fall back to fs:search and stop probing.
  let suggestUnavailable = false;

  /** Search files for the tree's search box. `root` searches that bare root
   *  (no session/workspace registration required); otherwise the active
   *  session's workspace (or its cwd, which the daemon accepts as a root) is
   *  searched through fs:suggest with an fs:search fallback. */
  const searchFiles: FileSearch = async (query, options) => {
    if (options?.signal?.aborted) return [];
    const session = sessionsStore().sessions.find(
      (s) => s.id === sessionsStore().activeSessionId,
    );
    const root = options?.root;
    const ref = root ?? (session === undefined ? undefined : (session.workspaceId ?? session.cwd));
    if (ref === undefined) return [];
    try {
      const api = getOmnicodeWebApi();
      if (root !== undefined) {
        const result = await api.suggestFilesAtRoots(
          [root],
          { query, limit: FILE_SEARCH_LIMIT },
          { signal: options?.signal },
        );
        return result.items.map((item) => ({
          path: item.path,
          name: item.name,
          kind: item.kind,
          matchPositions: item.matchPositions,
        }));
      }
      if (!suggestUnavailable) {
        try {
          const result = await api.suggestFiles(ref, { query, limit: FILE_SEARCH_LIMIT });
          return result.items.map((item) => ({
            path: item.path,
            name: item.name,
            kind: item.kind,
            matchPositions: item.matchPositions,
          }));
        } catch (err) {
          if (!isDaemonApiError(err) || err.code !== 404) throw err;
          suggestUnavailable = true;
        }
      }
      const result = await api.searchFiles(ref, { query, limit: FILE_SEARCH_LIMIT });
      return result.items.map((item) => ({
        path: item.path,
        name: item.name,
        kind: item.kind,
        matchPositions: item.matchPositions,
      }));
    } catch {
      return [];
    }
  };

  /** Re-probe fs:suggest after a daemon restart (the probe is sticky). */
  function resetFilesSearch(): void {
    suggestUnavailable = false;
  }

  return {
    selectedDiffPath,
    fileDiffLines,
    fileDiffLoading,
    fileDiffTexts,
    fileDiffEmptyFile,
    gitStatusBySession,
    fileTreeBySession,
    fileTreeRootByWorkspace,
    readFileContent,
    loadFileDiff,
    clearFileDiff,
    loadGitStatus,
    clearSessionGitStatus,
    resolveFileTreeRoot,
    selectFileTreeRoot,
    loadFileTreeChildren,
    toggleFileTreeDir,
    refreshFileTree,
    clearSessionFileTree,
    filePreviewTargetOf,
    setFilePreviewTarget,
    searchFiles,
    resetFilesSearch,
  };
});

/** Module-level-safe accessor: resolves the store against the package-held
 *  pinia instance, so import-time singleton code (the client composables) can
 *  call it before any app has installed the pinia plugin. */
export function filesStore() {
  return useFilesStore(clientPinia);
}
