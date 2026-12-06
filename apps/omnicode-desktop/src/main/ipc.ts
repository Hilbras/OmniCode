import { inspect } from 'node:util';

import { PROVIDER_BODY_LIMIT, isRedirectStatus, parseProviderUrl, sanitizeProviderHeaders } from './providerFetchPolicy';
import { redactLogText } from './logRedaction';

import {
  Menu,
  app,
  clipboard,
  dialog,
  ipcMain,
  nativeTheme,
  shell,
  type BrowserWindow,
  type IpcMainEvent,
  type IpcMainInvokeEvent,
  type OpenDialogOptions,
  type SaveDialogOptions,
} from 'electron';

import type {
  ColorScheme,
  DesktopLocale,
  LinuxNativeTitleBarResult,
  ProviderModelsFetchResult,
  SaveDialogResult,
  UpdateCheckResult,
  WindowsMenuId,
} from '../shared/desktop';
import { IPC } from '../shared/ipcChannels';
import { getDesktopState, updateDesktopState } from './appState';
import { popupWindowsMenu, setMenuLocale, setMenuShortcuts, setMenuSuspended } from './menu';
import { startupMark, startupMemory } from './startupLog';
import { parseMenuShortcutBindings } from './menuAccelerator';
import {
  getPreventSleepState,
  setPreventLidSleep,
  setPreventSystemSleep,
} from './sleep';
import {
  getUpdateAutoDownload,
  getUpdateStatus,
  requestUpdateCheck,
  requestUpdateDownload,
  requestUpdateInstall,
  setUpdateAutoDownload,
} from './update/updater';
import { applyTitleBarOverlay } from './window';

export interface IpcDeps {
  getWindow(): BrowserWindow | null;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object';
}

function asString(value: unknown): string | undefined {
  return typeof value === 'string' ? value : undefined;
}

function asFiniteNumber(value: unknown): number | undefined {
  return typeof value === 'number' && Number.isFinite(value) ? value : undefined;
}

function isTrusted(event: IpcMainInvokeEvent | IpcMainEvent, deps: IpcDeps): boolean {
  const win = deps.getWindow();
  return win !== null && !win.isDestroyed() && event.sender === win.webContents;
}

function isColorScheme(value: unknown): value is ColorScheme {
  return value === 'light' || value === 'dark' || value === 'system';
}

function isLocale(value: unknown): value is DesktopLocale {
  return value === 'en' || value === 'zh';
}

function isMenuId(value: unknown): value is WindowsMenuId {
  return value === 'file' || value === 'edit' || value === 'view' || value === 'help';
}

function dialogFilters(value: unknown): OpenDialogOptions['filters'] {
  if (!Array.isArray(value)) return undefined;
  const filters: NonNullable<OpenDialogOptions['filters']> = [];
  for (const entry of value) {
    if (!isRecord(entry)) continue;
    const name = asString(entry['name']);
    const extensions = Array.isArray(entry['extensions'])
      ? entry['extensions'].filter((item): item is string => typeof item === 'string')
      : [];
    if (name !== undefined && extensions.length > 0) filters.push({ name, extensions });
  }
  return filters.length === 0 ? undefined : filters;
}

type DialogProperty = NonNullable<OpenDialogOptions['properties']>[number];

const DIALOG_PROPERTIES: ReadonlySet<string> = new Set<DialogProperty>([
  'openFile',
  'openDirectory',
  'multiSelections',
  'showHiddenFiles',
  'createDirectory',
  'promptToCreate',
  'noResolveAliases',
  'treatPackageAsDirectory',
  'dontAddToRecent',
]);

function dialogProperties(value: unknown): OpenDialogOptions['properties'] {
  if (!Array.isArray(value)) return undefined;
  const properties = value.filter(
    (item): item is DialogProperty => typeof item === 'string' && DIALOG_PROPERTIES.has(item),
  );
  return properties.length === 0 ? undefined : properties;
}

function toOpenDialogOptions(input: unknown): OpenDialogOptions {
  if (!isRecord(input)) return {};
  return {
    ...(asString(input['title']) === undefined ? {} : { title: asString(input['title']) }),
    ...(asString(input['defaultPath']) === undefined
      ? {}
      : { defaultPath: asString(input['defaultPath']) }),
    ...(asString(input['buttonLabel']) === undefined
      ? {}
      : { buttonLabel: asString(input['buttonLabel']) }),
    ...(asString(input['message']) === undefined ? {} : { message: asString(input['message']) }),
    ...(dialogFilters(input['filters']) === undefined
      ? {}
      : { filters: dialogFilters(input['filters']) }),
    ...(dialogProperties(input['properties']) === undefined
      ? {}
      : { properties: dialogProperties(input['properties']) }),
  };
}

function toSaveDialogOptions(input: unknown): SaveDialogOptions {
  if (!isRecord(input)) return {};
  return {
    ...(asString(input['title']) === undefined ? {} : { title: asString(input['title']) }),
    ...(asString(input['defaultPath']) === undefined
      ? {}
      : { defaultPath: asString(input['defaultPath']) }),
    ...(asString(input['buttonLabel']) === undefined
      ? {}
      : { buttonLabel: asString(input['buttonLabel']) }),
    ...(asString(input['message']) === undefined ? {} : { message: asString(input['message']) }),
    ...(asString(input['nameFieldLabel']) === undefined
      ? {}
      : { nameFieldLabel: asString(input['nameFieldLabel']) }),
    ...(typeof input['showsTagField'] === 'boolean'
      ? { showsTagField: input['showsTagField'] }
      : {}),
    ...(dialogFilters(input['filters']) === undefined
      ? {}
      : { filters: dialogFilters(input['filters']) }),
  };
}

function isExternalUrl(url: string): boolean {
  try {
    const parsed = new URL(url);
    return (
      parsed.protocol === 'https:' || parsed.protocol === 'http:' || parsed.protocol === 'mailto:'
    );
  } catch {
    return false;
  }
}

async function fetchProviderModels(input: unknown): Promise<ProviderModelsFetchResult> {
  if (!isRecord(input)) return null;
  const rawUrl = asString(input['url']);
  if (rawUrl === undefined) return null;
  const target = parseProviderUrl(rawUrl);
  if (target === null) return null;
  const headers = sanitizeProviderHeaders(input['headers']);
  const timeoutMs = asFiniteNumber(input['timeoutMs']);
  const boundedTimeout =
    timeoutMs === undefined ? 15_000 : Math.min(Math.max(Math.round(timeoutMs), 1_000), 60_000);
  const signal = AbortSignal.timeout(boundedTimeout);
  try {
    let current = target;
    let response = await fetch(current.href, { method: 'GET', headers, redirect: 'manual', signal });
    if (isRedirectStatus(response.status)) {
      const location = response.headers.get('location');
      if (location === null) return { ok: false, kind: 'network' };
      let next: URL;
      try {
        next = new URL(location, current);
      } catch {
        return { ok: false, kind: 'network' };
      }
      if (next.origin !== current.origin || parseProviderUrl(next.href) === null) {
        return { ok: false, kind: 'network' };
      }
      current = next;
      response = await fetch(current.href, { method: 'GET', headers, redirect: 'manual', signal });
      if (isRedirectStatus(response.status)) return { ok: false, kind: 'network' };
    }
    const declared = Number(response.headers.get('content-length') ?? Number.NaN);
    if (Number.isFinite(declared) && declared > PROVIDER_BODY_LIMIT) {
      return { ok: false, kind: 'network' };
    }
    const body = await response.text();
    if (body.length > PROVIDER_BODY_LIMIT) return { ok: false, kind: 'network' };
    return { ok: true, status: response.status, body };
  } catch (error) {
    const name = error instanceof Error ? error.name : '';
    return { ok: false, kind: name === 'TimeoutError' || name === 'AbortError' ? 'timeout' : 'network' };
  }
}

export function registerIpcHandlers(deps: IpcDeps): void {
  const win = (): BrowserWindow | null => deps.getWindow();

  ipcMain.handle(IPC.menuPopup, (event, payload: unknown) => {
    if (!isTrusted(event, deps) || !isRecord(payload) || !isMenuId(payload['id'])) {
      return { opened: false };
    }
    const x = asFiniteNumber(payload['x']);
    const y = asFiniteNumber(payload['y']);
    if (x === undefined || y === undefined) return { opened: false };
    return popupWindowsMenu({ id: payload['id'], x, y });
  });

  ipcMain.on(IPC.setTheme, (event, scheme: unknown) => {
    if (!isTrusted(event, deps) || !isColorScheme(scheme)) return;
    nativeTheme.themeSource = scheme;
    const window = win();
    if (window !== null) applyTitleBarOverlay(window);
  });

  ipcMain.on(IPC.setLocale, (event, next: unknown) => {
    if (!isTrusted(event, deps) || !isLocale(next)) return;
    updateDesktopState({ locale: next });
    setMenuLocale(next);
  });

  ipcMain.on(IPC.setMenuSuspended, (event, suspended: unknown) => {
    if (!isTrusted(event, deps) || typeof suspended !== 'boolean') return;
    setMenuSuspended(suspended);
  });

  ipcMain.on(IPC.setMenuShortcuts, (event, bindings: unknown) => {
    if (!isTrusted(event, deps)) return;
    const parsed = parseMenuShortcutBindings(bindings);
    if (parsed === null) return;
    setMenuShortcuts(parsed);
  });

  ipcMain.handle(IPC.openExternal, async (event, url: unknown) => {
    if (!isTrusted(event, deps)) return false;
    if (typeof url !== 'string' || !isExternalUrl(url)) return false;
    await shell.openExternal(url);
    return true;
  });

  ipcMain.handle(IPC.clipboardWrite, (event, text: unknown) => {
    if (!isTrusted(event, deps) || typeof text !== 'string') return false;
    clipboard.writeText(text);
    return true;
  });

  ipcMain.handle(IPC.showOpenDialog, async (event, options: unknown) => {
    if (!isTrusted(event, deps)) return { canceled: true, filePaths: [] };
    const window = win();
    const result =
      window === null
        ? await dialog.showOpenDialog(toOpenDialogOptions(options))
        : await dialog.showOpenDialog(window, toOpenDialogOptions(options));
    return { canceled: result.canceled, filePaths: [...result.filePaths] };
  });

  ipcMain.handle(IPC.showSaveDialog, async (event, options: unknown) => {
    const result: SaveDialogResult = { canceled: true };
    if (!isTrusted(event, deps)) return result;
    const window = win();
    const picked =
      window === null
        ? await dialog.showSaveDialog(toSaveDialogOptions(options))
        : await dialog.showSaveDialog(window, toSaveDialogOptions(options));
    return picked.canceled || picked.filePath === undefined
      ? { canceled: true }
      : { canceled: false, filePath: picked.filePath };
  });

  ipcMain.on(IPC.setOnboarded, (event) => {
    if (!isTrusted(event, deps)) return;
    updateDesktopState({ onboarded: true });
  });

  ipcMain.handle(IPC.getOnboarded, (event) => {
    if (!isTrusted(event, deps)) return false;
    return getDesktopState().onboarded;
  });

  ipcMain.handle(IPC.isFullscreen, (event) => {
    const window = win();
    return isTrusted(event, deps) && window !== null && window.isFullScreen();
  });

  ipcMain.on(IPC.showWindow, (event) => {
    if (!isTrusted(event, deps)) return;
    win()?.show();
  });

  ipcMain.on(IPC.hideWindow, (event) => {
    if (!isTrusted(event, deps)) return;
    win()?.hide();
  });

  ipcMain.on(IPC.showSelectionContextMenu, (event, selection: unknown) => {
    if (!isTrusted(event, deps)) return;
    const window = win();
    if (window === null) return;
    const text = typeof selection === 'string' ? selection : '';
    const menu = Menu.buildFromTemplate([
      {
        label: 'Copy',
        click: () => {
          if (text !== '') clipboard.writeText(text);
          else window.webContents.copy();
        },
      },
      { role: 'selectAll' },
    ]);
    menu.popup({ window });
  });

  ipcMain.on(IPC.log, (event, level: unknown, message: unknown, detail: unknown) => {
    if (!isTrusted(event, deps)) return;
    if (typeof message !== 'string') return;
    const inspected =
      detail === undefined
        ? ''
        : ` ${inspect(detail, { depth: 2, breakLength: 120 }).slice(0, 2000)}`;
    const line = redactLogText(`[renderer] ${message}${inspected}`);
    const stream = level === 'error' || level === 'warn' ? process.stderr : process.stdout;
    stream?.write?.(`${line}\n`);
  });

  ipcMain.on(IPC.track, () => {});

  ipcMain.on(IPC.startupMilestone, (event, milestone: unknown, stage: unknown) => {
    if (!isTrusted(event, deps)) return;
    const name = asString(milestone);
    if (name === undefined) return;
    startupMark(`renderer-${name}`, asString(stage));
    if (name === 'ui-ready') {
      startupMemory('ui-ready');
      setTimeout(() => startupMemory('idle-60s'), 60_000).unref();
    }
  });

  ipcMain.handle(IPC.isScreenshotSupported, () => false);

  ipcMain.handle(IPC.captureScreenshot, () => {
    throw new Error('Screenshot capture is not available in this build');
  });

  ipcMain.handle(IPC.getUpdateStatus, (event) =>
    isTrusted(event, deps) ? getUpdateStatus() : { state: 'idle' },
  );

  ipcMain.handle(IPC.checkForUpdates, (event): Promise<UpdateCheckResult> =>
    isTrusted(event, deps)
      ? requestUpdateCheck()
      : Promise.resolve({ outcome: 'unsupported' }),
  );

  ipcMain.handle(IPC.downloadUpdate, (event) => {
    if (!isTrusted(event, deps)) return;
    requestUpdateDownload();
  });

  ipcMain.handle(IPC.installUpdate, async (event) => {
    if (!isTrusted(event, deps)) return;
    await requestUpdateInstall();
  });

  ipcMain.handle(IPC.getUpdateAutoDownload, (event) =>
    isTrusted(event, deps) ? getUpdateAutoDownload() : false,
  );

  ipcMain.handle(IPC.setUpdateAutoDownload, (event, enabled: unknown) => {
    if (!isTrusted(event, deps) || typeof enabled !== 'boolean') return;
    setUpdateAutoDownload(enabled);
  });

  ipcMain.handle(IPC.getVibrancy, () => getDesktopState().vibrancy);

  ipcMain.handle(IPC.setVibrancy, (event, enabled: unknown) => {
    if (!isTrusted(event, deps) || typeof enabled !== 'boolean') return;
    updateDesktopState({ vibrancy: enabled });
    const window = win();
    if (window !== null && process.platform === 'darwin') {
      try {
        window.setVibrancy(enabled ? 'menu' : null);
      } catch {}
    }
  });

  ipcMain.handle(IPC.setLinuxNativeTitleBar, (event, enabled: unknown) => {
    const unavailable: LinuxNativeTitleBarResult = { status: 'unavailable' };
    if (!isTrusted(event, deps) || typeof enabled !== 'boolean') return unavailable;
    if (process.platform !== 'linux') return unavailable;
    updateDesktopState({ nativeTitleBar: enabled });
    setImmediate(() => {
      app.relaunch();
      app.quit();
    });
    return { status: 'relaunching' } satisfies LinuxNativeTitleBarResult;
  });

  ipcMain.handle(IPC.getPreventSleepState, () => getPreventSleepState());

  ipcMain.handle(IPC.setPreventSystemSleep, (event, mode: unknown) => {
    if (!isTrusted(event, deps)) return getPreventSleepState();
    return setPreventSystemSleep(mode);
  });

  ipcMain.handle(IPC.setPreventLidSleep, (event, enabled: unknown) => {
    if (!isTrusted(event, deps)) return getPreventSleepState();
    return setPreventLidSleep(enabled);
  });

  ipcMain.handle(IPC.fetchProviderModels, (event, request: unknown) =>
    isTrusted(event, deps) ? fetchProviderModels(request) : null,
  );

  ipcMain.on(IPC.quitConfirmResponse, () => {});

  ipcMain.on(IPC.setTrayAttention, (event, attention: unknown) => {
    if (!isTrusted(event, deps) || !isRecord(attention)) return;
    const approvals = asFiniteNumber(attention['approvals']) ?? 0;
    const questions = asFiniteNumber(attention['questions']) ?? 0;
    const unread = asFiniteNumber(attention['unread']) ?? 0;
    const total = Math.max(0, Math.round(approvals + questions + unread));
    try {
      app.setBadgeCount(total);
    } catch {}
  });
}
