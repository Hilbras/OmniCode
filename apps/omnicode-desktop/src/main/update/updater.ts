import { app, net, type BrowserWindow } from 'electron';
import { autoUpdater } from 'electron-updater';

import { IPC } from '../../shared/ipcChannels';
import type { UpdateCheckResult, UpdateStatus } from '../../shared/desktop';
import { getDesktopState, updateDesktopState } from '../appState';
import { installParallelDownload } from './electronRangeTransport';
import { isPreviewVersion, updateChannelFromVersion } from './releaseChannel';
import { startAutoUpdater, type UpdateController, type UpdaterLike } from './updateController';
import { defaultUpdateFeedUrl, normalizeUpdateFeedUrl } from './updateFeed';

let controller: UpdateController | null = null;

function log(level: 'info' | 'warn' | 'error', message: string, error?: unknown): void {
  const detail =
    error instanceof Error
      ? `: ${error.message}`
      : error === undefined
        ? ''
        : `: ${typeof error}`;
  const line = `[updater] ${message}${detail}\n`;
  if (level === 'info') process.stdout?.write?.(line);
  else process.stderr?.write?.(line);
}

function updaterLogText(message: unknown): string {
  if (message instanceof Error) return message.message;
  return typeof message === 'string' ? message : String(message);
}

async function fetchChangelog(url: string): Promise<string | undefined> {
  try {
    const response = await net.fetch(url, { signal: AbortSignal.timeout(5_000) });
    if (!response.ok) return undefined;
    const text = (await response.text()).trim();
    return text === '' ? undefined : text;
  } catch {
    return undefined;
  }
}

export async function fetchReleaseNotes(
  baseUrl: string,
  version: string,
): Promise<{ en?: string; zh?: string }> {
  const base = baseUrl.endsWith('/') ? baseUrl : `${baseUrl}/`;
  const encoded = encodeURIComponent(version);
  const [en, zh] = await Promise.all([
    fetchChangelog(`${base}binaries/${encoded}/changelog.en.md`),
    fetchChangelog(`${base}binaries/${encoded}/changelog.zh.md`),
  ]);
  return {
    ...(en === undefined ? {} : { en }),
    ...(zh === undefined ? {} : { zh }),
  };
}

export function initAutoUpdater(getWindow: () => BrowserWindow | null): void {
  controller = null;
  if (!app.isPackaged) return;
  const version = app.getVersion();
  if (isPreviewVersion(version)) return;
  const channel = updateChannelFromVersion(version);
  if (channel === null) return;

  const feedUrl =
    normalizeUpdateFeedUrl(process.env['OMNICODE_DESKTOP_UPDATE_URL']) ??
    defaultUpdateFeedUrl(channel);
  const notesBase =
    normalizeUpdateFeedUrl(process.env['OMNICODE_DESKTOP_NOTES_BASE']) ?? feedUrl;
  const feed = { url: feedUrl, channel };

  autoUpdater.logger = {
    info: (message?: unknown) => {
      log('info', updaterLogText(message));
    },
    warn: (message?: unknown) => {
      log('warn', updaterLogText(message));
    },
    error: (message?: unknown) => {
      log('error', updaterLogText(message));
    },
    debug: () => {},
  };

  const parallelDownload = installParallelDownload(
    autoUpdater as unknown as Parameters<typeof installParallelDownload>[0],
    { log: (message) => { log('info', message); } },
  );
  log('info', parallelDownload ? 'parallel update download enabled' : 'parallel update download unavailable');

  controller = startAutoUpdater({
    updater: autoUpdater as UpdaterLike,
    send: (status: UpdateStatus) => {
      const window = getWindow();
      if (window === null || window.isDestroyed()) return;
      window.webContents.send(IPC.updateStatus, status);
    },
    isPackaged: true,
    version,
    channel,
    feed,
    autoDownload: getDesktopState().updateAutoDownload,
    deviceId: () => getDesktopState().deviceId,
    fetchNotes:
      notesBase === undefined
        ? undefined
        : (targetVersion) => fetchReleaseNotes(notesBase, targetVersion),
    onLog: log,
  });
  log('info', `auto-updater started on channel ${channel}`);
}

export function getUpdateStatus(): UpdateStatus {
  return controller?.getStatus() ?? { state: 'idle' };
}

export function requestUpdateCheck(): Promise<UpdateCheckResult> {
  return controller?.check() ?? Promise.resolve({ outcome: 'unsupported' });
}

export function requestUpdateDownload(): void {
  controller?.download();
}

export function requestUpdateInstall(): Promise<void> {
  return controller?.install() ?? Promise.resolve();
}

export function getUpdateAutoDownload(): boolean {
  return getDesktopState().updateAutoDownload;
}

export function setUpdateAutoDownload(enabled: boolean): void {
  updateDesktopState({ updateAutoDownload: enabled });
  controller?.setAutoDownload(enabled);
}

export function stopAutoUpdater(): void {
  controller?.stop();
  controller = null;
}
