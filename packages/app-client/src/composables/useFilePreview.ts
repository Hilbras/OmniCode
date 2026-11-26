// packages/app-client/src/composables/useFilePreview.ts
// File preview: download / path normalization / request-sequence guard. Claims
// the 'file' slot of the shared right-side detail layer. The translator is
// injected — see UseFilePreviewOptions.

import { computed, getCurrentScope, onScopeDispose, ref, watch, type Ref } from 'vue';
import { isDaemonApiError, isFileTooLargeError } from '@hilbras/app-core/api';
import type { Translator } from '@hilbras/app-core/contracts';
import {
  isAbsoluteLocalPath,
  normalizeRelativePath,
  pathRelativeTo,
  resolveLocalPath,
} from '@hilbras/app-core/lib';
import type { FileData, FilePreviewRequest } from '@hilbras/app-core/client';

/** The slice of the app's client composable this preview needs (structural —
    the app's useOmnicodeWebClient return satisfies it). */
export interface FilePreviewClient {
  status: Ref<{ cwd: string }>;
  getFileDownloadUrl(path: string): string | null;
  readHostFileContent(path: string): Promise<FileData>;
  readFileContent(path: string): Promise<FileData | null>;
  /** Byte read for media previews (the base64 fs:read path truncates). Optional
      so a client without it still previews text via readFileContent. */
  readWorkspaceFileBlob?(path: string): Promise<Blob | null>;
  openWorkspaceFile(path: string, line?: number): Promise<boolean>;
  revealWorkspaceFile(path: string): Promise<boolean>;
}

// Daemon FS_PATH_NOT_FOUND (see kap-server protocol/error-codes): the global
// fs:content reports a genuinely-absent absolute path with this code.
const FS_PATH_NOT_FOUND = 40409;

function isNotFoundError(err: unknown): boolean {
  return isDaemonApiError(err) && err.code === FS_PATH_NOT_FOUND;
}

/** Which occupant currently owns the shared right-side detail layer. */
export type DetailTarget = 'file' | 'diff' | 'turn-diff' | 'compaction' | 'agent' | 'btw';

const MEDIA_PREVIEW_MIME: Readonly<Record<string, string>> = {
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.gif': 'image/gif',
  '.webp': 'image/webp',
  '.bmp': 'image/bmp',
  '.ico': 'image/x-icon',
  '.avif': 'image/avif',
  '.pdf': 'application/pdf',
};

function mediaMimeForPath(path: string): string | undefined {
  const match = /\.[^./\\]+$/.exec(path);
  if (match === null) return undefined;
  return MEDIA_PREVIEW_MIME[match[0].toLowerCase()];
}

// Lexically normalize an absolute path — resolve "." and ".." segments without
// touching the filesystem (".." clamps at the root / drive). POSIX and
// Windows-drive paths stay absolute; UNC shares pass through untouched. Done
// before the in-workspace check so "src/../a.ts" (or "/repo/src/../a.ts")
// keeps the session read path instead of falling into the host-read branch.
function normalizeAbsolutePath(path: string): string {
  if (path.startsWith('\\\\')) return path;
  const drive = /^[a-zA-Z]:/.test(path) ? path.slice(0, 2) : '';
  const out: string[] = [];
  for (const part of path.slice(drive.length).split(/[\\/]+/)) {
    if (!part || part === '.') continue;
    if (part === '..') {
      out.pop();
      continue;
    }
    out.push(part);
  }
  return drive ? `${drive}/${out.join('/')}` : `/${out.join('/')}`;
}

export interface UseFilePreviewOptions {
  client: FilePreviewClient;
  /** The shared detail layer's current occupant. FilesPanel renders its own
      in-panel preview (no shared layer), so it omits this. */
  detailTarget?: Ref<DetailTarget | null>;
  /** Translator for the error strings (the app's vue-i18n `t`). */
  t: Translator;
  /** Tree root the preview is opened from. When it differs from the client's
      cwd, normalized paths are made root-relative and turned back into
      absolute paths before any client read. */
  root?: Ref<string | undefined>;
}

export function useFilePreview({ client, detailTarget, t, root }: UseFilePreviewOptions) {
  const previewTarget = ref<FilePreviewRequest | null>(null);
  const previewFile = ref<FileData | null>(null);
  const previewLoading = ref(false);
  const previewError = ref<string | null>(null);
  // Normalized workspace-relative path of the currently-open preview. Used for
  // the download URL so it matches the server's relative-path contract even when
  // the user opened the preview from an absolute path in the chat.
  const previewNormalizedPath = ref<string | null>(null);
  // Incremented after a fetch settles, so a staleness tracker can tell a
  // completed load from an in-flight one (and refresh from a fresh open).
  const previewLoadedSeq = ref(0);
  const previewLoadStartedSeq = ref(0);
  const previewRefreshing = ref(false);
  // The root the open preview was normalized against; root changes at open
  // time only, so a background tree-root switch cannot re-base an open file.
  const previewRoot = ref('');
  // Incremented on every openFilePreview call so a slower earlier request can't
  // overwrite the result of a later one (request-sequence guard).
  let previewRequestSeq = 0;

  // Media previews decode through a blob URL; revoke the previous one on every
  // replace and on scope teardown.
  const previewMediaUrl = ref<string | null>(null);
  let previewObjectUrl: string | null = null;

  function setMediaBlob(blob: Blob | null): void {
    if (previewObjectUrl !== null) {
      if (typeof URL.revokeObjectURL === 'function') URL.revokeObjectURL(previewObjectUrl);
      previewObjectUrl = null;
    }
    if (blob !== null && typeof URL.createObjectURL === 'function') {
      previewObjectUrl = URL.createObjectURL(blob);
    }
    previewMediaUrl.value = previewObjectUrl;
  }

  if (getCurrentScope() !== undefined) {
    onScopeDispose(() => {
      previewRequestSeq += 1;
      setMediaBlob(null);
    });
  }

  function trimTrailingSlash(path: string): string {
    return path.length > 1 ? path.replace(/\/+$/, '') : path;
  }

  function currentRoot(): string {
    return previewRoot.value || client.status.value.cwd;
  }

  // The path a client read/download/open call takes: root-relative paths are
  // re-anchored when the preview root is not the session cwd.
  function toClientPath(path: string): string {
    const cwd = client.status.value.cwd;
    const previewCwd = currentRoot();
    if (!previewCwd || previewCwd === cwd || isAbsoluteLocalPath(path)) return path;
    return `${trimTrailingSlash(previewCwd)}/${path}`;
  }

  const previewDownloadUrl = computed(() => {
    const path = previewNormalizedPath.value;
    return path ? client.getFileDownloadUrl(toClientPath(path)) : null;
  });
  // Open-in-editor / reveal go through the session-relative fs:open/:reveal, so
  // they only work for a file inside the workspace (previewNormalizedPath set);
  // hide them for a genuinely-external absolute path those endpoints can't serve.
  const previewExternalActions = computed(
    () => previewTarget.value !== null && previewNormalizedPath.value !== null,
  );
  // The path to show in the header: the target's absolute form, resolved
  // against the root the preview was opened from.
  const previewAbsolutePath = computed(() => {
    const target = previewTarget.value;
    if (!target) return null;
    const normalized = previewNormalizedPath.value;
    if (normalized === null) return target.path;
    const previewCwd = currentRoot();
    return previewCwd ? resolveLocalPath(previewCwd, normalized) : normalized;
  });

  // The workspace-relative form of an in-root absolute path, or null when the
  // file lives outside the active tree root (no servable download URL then).
  function workspaceRelativePath(absPath: string): string | null {
    const relative = pathRelativeTo(absPath, currentRoot());
    if (relative === null || relative.split(/[\\/]+/).includes('..')) return null;
    const rel = normalizeRelativePath(relative);
    return rel || null;
  }

  function normalizePreviewPath(inputPath: string): { path: string } | { error: string } {
    const raw = inputPath.trim();
    if (!raw) return { error: t('filePreview.errors.emptyPath') };
    if (/^[a-z][a-z0-9+.-]*:\/\//i.test(raw)) {
      return { error: t('filePreview.errors.unsupportedPath') };
    }
    if (raw.startsWith('~')) {
      return { error: t('filePreview.errors.outsideWorkspace') };
    }

    const cwd = trimTrailingSlash(currentRoot());
    if (raw.startsWith('/')) {
      if (!cwd || (raw !== cwd && !raw.startsWith(`${cwd}/`))) {
        return { error: t('filePreview.errors.outsideWorkspace') };
      }
      const relative = raw === cwd ? '' : raw.slice(cwd.length + 1);
      if (relative.split(/[\\/]+/).includes('..')) {
        return { error: t('filePreview.errors.outsideWorkspace') };
      }
      const path = normalizeRelativePath(relative);
      return path ? { path } : { error: t('filePreview.errors.isDirectory') };
    }

    if (raw.split(/[\\/]+/).includes('..')) {
      return { error: t('filePreview.errors.outsideWorkspace') };
    }

    const path = normalizeRelativePath(raw);
    return path ? { path } : { error: t('filePreview.errors.emptyPath') };
  }

  function settleLoadingState(preserve: boolean): void {
    if (preserve) previewRefreshing.value = false;
    else previewLoading.value = false;
  }

  // Best-effort blob for a client without readWorkspaceFileBlob: the base64
  // fs:read payload decoded into a typed Blob for the object URL.
  function fileDataToBlob(file: FileData): Blob {
    if (file.encoding !== 'base64') return new Blob([file.content], { type: file.mime });
    const binary = atob(file.content);
    const bytes = new Uint8Array(binary.length);
    for (let index = 0; index < binary.length; index += 1) {
      bytes[index] = binary.charCodeAt(index);
    }
    return new Blob([bytes], { type: file.mime });
  }

  async function openMediaPreview(
    path: string,
    mime: string,
    requestSeq: number,
    preserve: boolean,
  ): Promise<void> {
    try {
      let blob: Blob | null = null;
      const clientPath = toClientPath(path);
      if (client.readWorkspaceFileBlob !== undefined) {
        blob = await client.readWorkspaceFileBlob(clientPath);
      } else {
        const file = await client.readFileContent(clientPath);
        blob = file === null ? null : fileDataToBlob(file);
      }
      if (requestSeq !== previewRequestSeq) return;
      if (blob !== null) {
        setMediaBlob(blob);
        previewFile.value = {
          path,
          content: '',
          encoding: 'base64',
          mime,
          isBinary: true,
          size: blob.size,
        };
        previewLoadedSeq.value += 1;
      } else if (!preserve) {
        previewError.value = t('filePreview.errors.loadFailed');
      }
    } catch (err) {
      if (requestSeq !== previewRequestSeq) return;
      if (!preserve) {
        previewError.value = isNotFoundError(err)
          ? t('filePreview.errors.notFound')
          : t('filePreview.errors.loadFailed');
      }
    } finally {
      if (requestSeq === previewRequestSeq) settleLoadingState(preserve);
    }
  }

  async function openFilePreview(
    target: FilePreviewRequest,
    opts?: { preserveCurrent?: boolean },
  ): Promise<void> {
    // Clicking the link for the already-open file toggles the panel closed.
    // Inline content is part of the identity: a NEW plan written to the same
    // path is a different request, not a toggle of the old preview.
    const current = previewTarget.value;
    if (
      detailTarget?.value === 'file' &&
      current &&
      current.path === target.path &&
      current.line === target.line &&
      (current.content ?? '') === (target.content ?? '')
    ) {
      closeFilePreview();
      return;
    }
    const requestSeq = ++previewRequestSeq;
    const preserve = opts?.preserveCurrent === true && previewFile.value !== null;
    if (!preserve) previewRoot.value = root?.value ?? client.status.value.cwd;
    if (preserve) {
      previewRefreshing.value = true;
    } else {
      previewFile.value = null;
      previewError.value = null;
      previewLoading.value = true;
      previewRefreshing.value = false;
      setMediaBlob(null);
    }
    if (detailTarget) detailTarget.value = 'file';
    previewTarget.value = target;
    if (!preserve) previewNormalizedPath.value = null;

    // Inline content (e.g. the plan file, which lives outside the workspace
    // root and the daemon can't serve): render directly, no fetch. Keep
    // previewNormalizedPath null — a download URL built from it would point at
    // a path the daemon cannot serve.
    if (typeof target.content === 'string') {
      previewLoading.value = false;
      previewRefreshing.value = false;
      previewFile.value = {
        path: target.path,
        content: target.content,
        encoding: 'utf-8',
        mime: 'text/markdown',
        isBinary: false,
        size: target.content.length,
      };
      return;
    }

    previewLoadStartedSeq.value += 1;

    // A parent-relative path ("../shared/x.ts") has no absolute form yet —
    // resolve it against the root, normalized, so the absolute-path branch
    // below sorts it correctly: "src/../a.ts" stays in-root and keeps the
    // session read path; only a path that genuinely escapes ("../../x") lands
    // in the host-read branch.
    if (!isAbsoluteLocalPath(target.path) && target.path.split(/[\\/]+/).includes('..')) {
      const cwd = trimTrailingSlash(currentRoot());
      if (cwd) target = { ...target, path: normalizeAbsolutePath(`${cwd}/${target.path}`) };
    }

    // Absolute path. An in-root file relativizes and falls through to the
    // session path below (which also serves its download URL / open / reveal).
    // A genuinely-external file reads via the daemon's global fs:content —
    // previewing is a local read-only action, so it is not confined to the
    // workspace (workspace-level trust gating is handled separately).
    if (isAbsoluteLocalPath(target.path)) {
      target = { ...target, path: normalizeAbsolutePath(target.path) };
      previewTarget.value = target;
      const relPath = workspaceRelativePath(target.path);
      if (relPath !== null) {
        target = { ...target, path: relPath };
      } else {
        try {
          const result = await client.readHostFileContent(target.path);
          if (requestSeq !== previewRequestSeq) return;
          previewNormalizedPath.value = null;
          previewFile.value = {
            path: target.path,
            content: result.content,
            encoding: result.encoding,
            mime: result.mime,
            isBinary: result.isBinary,
            size: result.size,
          };
          previewLoadedSeq.value += 1;
        } catch (err) {
          if (requestSeq !== previewRequestSeq) return;
          if (!preserve) {
            previewError.value = isNotFoundError(err)
              ? t('filePreview.errors.notFound')
              : isFileTooLargeError(err)
                ? t('filePreview.errors.tooLarge')
                : err instanceof Error
                  ? err.message
                  : t('filePreview.errors.loadFailed');
          }
        } finally {
          if (requestSeq === previewRequestSeq) settleLoadingState(preserve);
        }
        return;
      }
    }

    const normalized = normalizePreviewPath(target.path);
    if ('error' in normalized) {
      previewLoading.value = false;
      previewRefreshing.value = false;
      previewError.value = normalized.error;
      return;
    }
    previewNormalizedPath.value = normalized.path;

    const mediaMime = mediaMimeForPath(normalized.path);
    if (mediaMime !== undefined) {
      await openMediaPreview(normalized.path, mediaMime, requestSeq, preserve);
      return;
    }

    try {
      const result = await client.readFileContent(toClientPath(normalized.path));
      // A newer openFilePreview started while this one was in flight — discard
      // the stale result so the right-side panel shows the latest file.
      if (requestSeq !== previewRequestSeq) return;
      if (result) {
        previewFile.value = { ...result, path: result.path || normalized.path };
        previewLoadedSeq.value += 1;
      } else if (!preserve) {
        // readFileContent swallows daemon failures into null — show the error
        // state instead of a misleading 0-byte "empty file" (the cause is
        // already logged in readFileContent).
        previewError.value = t('filePreview.errors.loadFailed');
      }
    } catch (err) {
      if (requestSeq !== previewRequestSeq) return;
      // readFileContent rethrows fs.path_not_found — the file was renamed or
      // deleted after the turn touched it, which is not a read failure.
      if (!preserve) {
        previewError.value = isNotFoundError(err)
          ? t('filePreview.errors.notFound')
          : err instanceof Error
            ? err.message
            : t('filePreview.errors.loadFailed');
      }
    } finally {
      if (requestSeq === previewRequestSeq) settleLoadingState(preserve);
    }
  }

  function resetFilePreview(): void {
    previewRequestSeq += 1;
    previewTarget.value = null;
    previewNormalizedPath.value = null;
    previewFile.value = null;
    previewError.value = null;
    previewLoading.value = false;
    previewRefreshing.value = false;
    setMediaBlob(null);
  }

  function closeFilePreview(): void {
    resetFilePreview();
    if (detailTarget?.value === 'file') detailTarget.value = null;
  }

  /** Re-read the open file — keeps the current content on screen while the
   *  refreshed bytes are in flight (a failed refresh keeps the old preview). */
  function refreshFilePreview(): void {
    const target = previewTarget.value;
    if (!target || previewRefreshing.value) return;
    void openFilePreview(target, { preserveCurrent: true });
  }

  // Close the preview when the user switches to another detail panel
  // (useDetailPanel only flips detailTarget and does not call closeFilePreview),
  // so an in-flight request can't populate a hidden panel.
  if (detailTarget) {
    watch(detailTarget, (target, oldTarget) => {
      if (oldTarget === 'file' && target !== 'file') resetFilePreview();
    });
  }

  function openPreviewInEditor(): void {
    const path = previewFile.value?.path ?? previewTarget.value?.path;
    if (!path) return;
    void client.openWorkspaceFile(toClientPath(path), previewTarget.value?.line);
  }

  function revealPreviewFile(): void {
    const path = previewFile.value?.path ?? previewTarget.value?.path;
    if (!path) return;
    void client.revealWorkspaceFile(toClientPath(path));
  }

  return {
    previewTarget,
    previewFile,
    previewLoading,
    previewError,
    previewNormalizedPath,
    previewLoadedSeq,
    previewLoadStartedSeq,
    previewRefreshing,
    previewDownloadUrl,
    previewExternalActions,
    previewAbsolutePath,
    previewMediaUrl,
    openFilePreview,
    closeFilePreview,
    refreshFilePreview,
    openPreviewInEditor,
    revealPreviewFile,
  };
}
