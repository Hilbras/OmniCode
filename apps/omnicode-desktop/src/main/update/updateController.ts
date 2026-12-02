import type { UpdateCheckResult, UpdateStatus } from '../../shared/desktop';
import { updateChannelFromVersion, type UpdateChannelName } from './releaseChannel';
import { isUpdateRolloutEligible, type UpdateRolloutInfo } from './updateRollout';
import type { UpdateFeed } from './updateFeed';

export interface UpdateInfoLike {
  readonly version: string;
  readonly releaseDate?: string;
  readonly releaseNotes?: unknown;
  readonly publishedAt?: unknown;
  readonly rollout?: unknown;
}

export interface DownloadProgressLike {
  readonly percent: number;
  readonly transferred?: number;
  readonly total?: number;
  readonly bytesPerSecond?: number;
}

export interface UpdaterLike {
  autoDownload: boolean;
  autoInstallOnAppQuit: boolean;
  allowPrerelease?: boolean;
  allowDowngrade?: boolean;
  channel?: string;
  isUserWithinRollout?(info: UpdateRolloutInfo): boolean | Promise<boolean>;
  isUpdateSupported?(info: UpdateInfoLike): boolean | Promise<boolean>;
  setFeedURL?(options: unknown): void;
  checkForUpdates(): Promise<unknown>;
  downloadUpdate(): Promise<unknown>;
  quitAndInstall?(isSilent?: boolean, isForceRunAfter?: boolean): void;
  on(event: 'update-available', listener: (info: UpdateInfoLike) => void): void;
  on(event: 'update-not-available', listener: () => void): void;
  on(event: 'download-progress', listener: (progress: DownloadProgressLike) => void): void;
  on(event: 'update-downloaded', listener: (info: UpdateInfoLike) => void): void;
  on(event: 'error', listener: (error: Error) => void): void;
  off(event: 'update-available', listener: (info: UpdateInfoLike) => void): void;
  off(event: 'update-not-available', listener: () => void): void;
  off(event: 'download-progress', listener: (progress: DownloadProgressLike) => void): void;
  off(event: 'update-downloaded', listener: (info: UpdateInfoLike) => void): void;
  off(event: 'error', listener: (error: Error) => void): void;
}

export interface UpdateController {
  getStatus(): UpdateStatus;
  check(): Promise<UpdateCheckResult>;
  download(): void;
  install(): Promise<void>;
  setAutoDownload(enabled: boolean): void;
  stop(): void;
}

export interface StartAutoUpdaterDeps {
  readonly updater: UpdaterLike;
  readonly send: (status: UpdateStatus) => void;
  readonly isPackaged: boolean;
  readonly version: string;
  readonly channel: UpdateChannelName;
  readonly feed?: UpdateFeed | undefined;
  readonly autoDownload?: boolean;
  readonly initialDelayMs?: number;
  readonly intervalMs?: number;
  readonly deviceId: () => string | Promise<string>;
  readonly now?: () => Date;
  readonly fetchNotes?: (version: string) => Promise<{ en?: string; zh?: string }>;
  readonly installConfirmed?: () => Promise<boolean>;
  readonly onLog?: (level: 'info' | 'warn' | 'error', message: string, error?: unknown) => void;
}

export const UPDATE_CHECK_TIMED_OUT = 'update check timed out';

const CHANNEL_MANIFEST_PATTERN = /\b(?:latest|canary)(?:-[a-z0-9]+)?\.ya?ml\b/i;

export function isMissingChannelManifestError(error: unknown): boolean {
  const message = error instanceof Error ? error.message : String(error);
  return /\b404\b/.test(message) && CHANNEL_MANIFEST_PATTERN.test(message);
}

const INITIAL_DELAY_MS = 10_000;
const CHECK_INTERVAL_MS = 4 * 60 * 60 * 1000;
const CANARY_CHECK_INTERVAL_MS = 30 * 60 * 1000;
const MANUAL_CHECK_TIMEOUT_MS = 30_000;
const CHECK_CHAIN_TIMEOUT_MS = 60_000;

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object';
}

function delay<T>(ms: number, value: T): Promise<T> {
  return new Promise((resolve) => {
    const timer = setTimeout(() => {
      resolve(value);
    }, ms);
    (timer as { unref?: () => void }).unref?.();
  });
}

export function notesFromUpdateInfo(value: unknown): { en?: string } | undefined {
  if (typeof value === 'string') {
    const text = value.trim();
    return text === '' ? undefined : { en: text };
  }
  if (!Array.isArray(value)) return undefined;
  const notes = value
    .map((entry) => (isRecord(entry) && typeof entry['note'] === 'string' ? entry['note'] : ''))
    .filter((entry) => entry.trim() !== '');
  return notes.length === 0 ? undefined : { en: notes.join('\n\n') };
}

export function startAutoUpdater(deps: StartAutoUpdaterDeps): UpdateController | null {
  if (!deps.isPackaged) return null;
  const { updater, send } = deps;
  const log = deps.onLog ?? (() => {});
  const now = deps.now ?? (() => new Date());

  let current: UpdateStatus = { state: 'idle' };
  const setStatus = (next: UpdateStatus): void => {
    const previous = current.state;
    const keepNotes =
      next.version !== undefined && next.version === current.version
        ? current.releaseNotes
        : undefined;
    current = { ...next, releaseNotes: next.releaseNotes ?? keepNotes };
    send(current);
    if (current.state !== previous) {
      log('info', `state ${previous} -> ${current.state}${current.version === undefined ? '' : ` (${current.version})`}`);
    }
  };

  updater.autoDownload = deps.autoDownload ?? false;
  updater.autoInstallOnAppQuit = true;
  if (deps.channel === 'canary') updater.allowPrerelease = true;
  if (updater.channel !== undefined) updater.channel = deps.channel;
  // electron-updater flips allowDowngrade when `channel` is assigned.
  updater.allowDowngrade = false;
  if (deps.feed !== undefined && updater.setFeedURL !== undefined) {
    updater.setFeedURL({ provider: 'generic', url: deps.feed.url, channel: deps.feed.channel });
  }

  const originalUpdateSupported = updater.isUpdateSupported?.bind(updater);
  if (originalUpdateSupported !== undefined) {
    updater.isUpdateSupported = (info) =>
      updateChannelFromVersion(info.version) === deps.channel && originalUpdateSupported(info);
  }

  let bypassRollout = false;
  let manuallyApprovedVersion: string | null = null;
  updater.isUserWithinRollout = (info) => {
    if (bypassRollout || info.version === manuallyApprovedVersion) return true;
    const test = (deviceId: string): boolean => {
      const eligible = isUpdateRolloutEligible(info, deviceId, now());
      if (!eligible) log('info', `update held by rollout: ${info.version}`);
      return eligible;
    };
    const deviceId = deps.deviceId();
    return typeof deviceId === 'string' ? test(deviceId) : deviceId.then(test);
  };

  let notesRequestedFor: string | null = null;
  const requestNotes = (version: string): void => {
    if (deps.fetchNotes === undefined || notesRequestedFor === version) return;
    notesRequestedFor = version;
    void deps
      .fetchNotes(version)
      .then((notes) => {
        if (notes.en === undefined && notes.zh === undefined) {
          notesRequestedFor = null;
          return;
        }
        if (current.version === version) setStatus({ ...current, releaseNotes: notes });
      })
      .catch(() => {
        notesRequestedFor = null;
      });
  };

  let automaticDownloadInFlight = false;
  updater.on('update-available', (info) => {
    if (
      (current.state === 'downloading' || current.state === 'downloaded') &&
      current.version === info.version
    ) {
      return;
    }
    if (manuallyApprovedVersion !== null && manuallyApprovedVersion !== info.version) {
      manuallyApprovedVersion = null;
    }
    automaticDownloadInFlight = updater.autoDownload;
    if (bypassRollout) manuallyApprovedVersion = info.version;
    setStatus({
      state: 'available',
      version: info.version,
      releaseDate: info.releaseDate,
      releaseNotes: notesFromUpdateInfo(info.releaseNotes),
    });
    log('info', `update available: ${info.version}`);
    requestNotes(info.version);
  });
  updater.on('update-not-available', () => {
    automaticDownloadInFlight = false;
    if (current.state === 'available' || current.state === 'error') setStatus({ state: 'idle' });
  });
  updater.on('download-progress', (progress) => {
    setStatus({
      state: 'downloading',
      version: current.version,
      releaseDate: current.releaseDate,
      releaseNotes: current.releaseNotes,
      percent: Math.max(0, Math.min(100, Math.round(progress.percent))),
      ...(progress.transferred === undefined ? {} : { transferred: progress.transferred }),
      ...(progress.total === undefined ? {} : { total: progress.total }),
      ...(progress.bytesPerSecond === undefined ? {} : { bytesPerSecond: progress.bytesPerSecond }),
    });
  });
  updater.on('update-downloaded', (info) => {
    automaticDownloadInFlight = false;
    if (manuallyApprovedVersion === info.version) manuallyApprovedVersion = null;
    setStatus({
      state: 'downloaded',
      version: info.version,
      releaseDate: info.releaseDate,
      releaseNotes: notesFromUpdateInfo(info.releaseNotes),
    });
    log('info', `update downloaded: ${info.version}`);
    requestNotes(info.version);
  });
  updater.on('error', (error) => {
    automaticDownloadInFlight = false;
    if (current.state === 'downloading') {
      setStatus({
        state: 'error',
        version: current.version,
        releaseDate: current.releaseDate,
        releaseNotes: current.releaseNotes,
        message: error.message,
      });
      log('error', 'update download failed', error);
    } else if (isMissingChannelManifestError(error)) {
      log('warn', `no ${deps.channel} update feed published yet`);
    } else {
      log('warn', `background update check failed: ${error.message}`);
    }
  });

  let stopped = false;
  let checkChain: Promise<unknown> = Promise.resolve();
  let pendingAttempt: Promise<unknown> | null = null;

  const runCheckSerialized = (bypass = false, onStart?: () => boolean): Promise<unknown> => {
    const result = checkChain.then(async () => {
      if (pendingAttempt !== null) {
        const settled = await Promise.race([
          pendingAttempt.then(
            () => true,
            () => true,
          ),
          delay(CHECK_CHAIN_TIMEOUT_MS, false),
        ]);
        if (!settled) {
          log('warn', 'previous update check still hung — skipping this round');
          return undefined;
        }
        await delay(0, undefined);
      }
      if (onStart?.() === false) return undefined;
      bypassRollout = bypass;
      log('info', 'checking for updates');
      const attempt = updater.checkForUpdates().then((value) => {
        if (value === null) log('info', 'updater is not active for this installation');
        const downloadPromise = (value as { downloadPromise?: Promise<unknown> } | null)
          ?.downloadPromise;
        void downloadPromise?.catch(() => {});
        return value;
      });
      pendingAttempt = attempt;
      const release = (): void => {
        if (pendingAttempt === attempt) {
          pendingAttempt = null;
          bypassRollout = false;
        }
      };
      void attempt.then(release, release);
      return Promise.race([attempt, delay(CHECK_CHAIN_TIMEOUT_MS, undefined)]);
    });
    checkChain = result.catch(() => {});
    return result;
  };

  const scheduledCheck = (): void => {
    if (stopped) return;
    void runCheckSerialized().catch(() => {});
  };
  const initialTimer = setTimeout(
    scheduledCheck,
    deps.initialDelayMs ?? INITIAL_DELAY_MS,
  );
  const intervalTimer = setInterval(
    scheduledCheck,
    deps.intervalMs ?? (deps.channel === 'canary' ? CANARY_CHECK_INTERVAL_MS : CHECK_INTERVAL_MS),
  );
  (initialTimer as { unref?: () => void }).unref?.();
  (intervalTimer as { unref?: () => void }).unref?.();

  const checkNow = (): Promise<UpdateCheckResult> =>
    new Promise((resolve) => {
      let settled = false;
      const finish = (result: UpdateCheckResult): void => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        updater.off('update-available', onAvailable);
        updater.off('update-not-available', onNotAvailable);
        updater.off('update-downloaded', onDownloaded);
        updater.off('error', onError);
        // oxlint-disable-next-line promise/no-multiple-resolved -- finish() is guarded by settled
        resolve(result);
      };
      const onAvailable = (info: UpdateInfoLike): void => {
        finish({ outcome: 'available', version: info.version });
      };
      const onNotAvailable = (): void => {
        finish({ outcome: 'latest' });
      };
      const onDownloaded = (info: UpdateInfoLike): void => {
        finish({ outcome: 'available', version: info.version });
      };
      const onError = (error: Error): void => {
        if (isMissingChannelManifestError(error)) {
          finish({ outcome: 'latest' });
          return;
        }
        finish({ outcome: 'error', message: error.message });
      };
      const attachAndRun = (): void => {
        updater.on('update-available', onAvailable);
        updater.on('update-not-available', onNotAvailable);
        updater.on('update-downloaded', onDownloaded);
        updater.on('error', onError);
      };
      const timer = setTimeout(() => {
        finish({ outcome: 'error', message: UPDATE_CHECK_TIMED_OUT });
      }, MANUAL_CHECK_TIMEOUT_MS);
      (timer as { unref?: () => void }).unref?.();
      void runCheckSerialized(true, () => {
        if (settled) return false;
        attachAndRun();
        return true;
      })
        .then((value) => {
          if (value === null) finish({ outcome: 'unsupported' });
        })
        .catch((error: unknown) => {
          if (isMissingChannelManifestError(error)) {
            finish({ outcome: 'latest' });
            return;
          }
          finish({
            outcome: 'error',
            message: error instanceof Error ? error.message : String(error),
          });
        });
    });

  const download = (): void => {
    if (current.state !== 'available' && current.state !== 'error') return;
    const automatic = automaticDownloadInFlight && current.state === 'available';
    setStatus({
      state: 'downloading',
      version: current.version,
      releaseDate: current.releaseDate,
      releaseNotes: current.releaseNotes,
      percent: 0,
    });
    if (automatic) return;
    log('info', `update download started: ${current.version ?? 'unknown'}`);
    void updater.downloadUpdate().catch(() => {});
  };

  let installPending = false;
  return {
    getStatus: () => current,
    check: checkNow,
    download,
    install: async () => {
      if (current.state !== 'downloaded' || installPending) return;
      installPending = true;
      try {
        const confirmed = deps.installConfirmed === undefined ? true : await deps.installConfirmed();
        if (!confirmed) return;
        log('info', `installing update ${current.version ?? 'unknown'}`);
        updater.quitAndInstall?.(true, true);
      } finally {
        installPending = false;
      }
    },
    setAutoDownload: (enabled) => {
      updater.autoDownload = enabled;
    },
    stop: () => {
      stopped = true;
      clearTimeout(initialTimer);
      clearInterval(intervalTimer);
    },
  };
}
