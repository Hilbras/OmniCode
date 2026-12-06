import { existsSync } from 'node:fs';
import { join } from 'node:path';

import { app, dialog, session} from 'electron';

import { getDesktopState } from './appState';
import { appIconPath, rendererDistDir } from './appPaths';
import { appIcon } from './icon';
import { LINUX_DESKTOP_NAME, installLinuxDesktopEntry } from './linuxDesktopEntry';
import { registerIpcHandlers } from './ipc';
import { installApplicationMenu } from './menu';
import { registerRendererProtocol, registerRendererScheme } from './protocolRegistration';
import { buildRendererUrl, normalizeRendererBase } from './rendererUrl';
import { startDesktopServer, type DesktopServerHandle } from './server';
import { stopSleepBlocker } from './sleep';
import { initAutoUpdater, stopAutoUpdater } from './update/updater';
import { startupMark } from './startupLog';
import { createTray, destroyTray } from './tray';
import { createMainWindow, loadRenderer } from './window';
import { IPC } from '../shared/ipcChannels';

app.setName('OmniCode');
if (process.platform === 'win32') app.setAppUserModelId('com.hilbras.omnicode.desktop');
if (process.platform === 'linux') app.setDesktopName(LINUX_DESKTOP_NAME);
app.setAboutPanelOptions({
  applicationName: 'OmniCode',
  applicationVersion: app.getVersion(),
  copyright: 'Hilbras',
  website: 'https://github.com/Hilbras/OmniCode',
  ...(process.platform === 'linux' || process.platform === 'win32'
    ? { iconPath: appIconPath() }
    : {}),
});

registerRendererScheme();

const DEEP_LINK_SCHEME = 'omnicode';

let mainWindow: Electron.BrowserWindow | null = null;
let server: DesktopServerHandle | null = null;
let quitting = false;
let pendingDeepLink: string | undefined;

function deepLinkFrom(argv: readonly string[]): string | undefined {
  return argv.find((arg) => arg.startsWith(`${DEEP_LINK_SCHEME}://`));
}

function revealWindow(): void {
  const window = mainWindow;
  if (window === null) return;
  if (window.isMinimized()) window.restore();
  window.show();
  window.focus();
}

function handleDeepLink(url: string): void {
  if (mainWindow === null) {
    pendingDeepLink = url;
    if (server !== null) void openMainWindow().catch(() => {});
    return;
  }
  revealWindow();
  if (/^omnicode:\/\/auth(?:[/?#]|$)/i.test(url)) {
    mainWindow.webContents.send(IPC.deepLinkAuth);
  }
}

function rendererDistRoot(): string | null {
  const root = rendererDistDir();
  return existsSync(join(root, 'index.html')) ? root : null;
}

function devRendererBase(): string | undefined {
  return normalizeRendererBase(process.env['OMNICODE_DESKTOP_RENDERER_URL']);
}

async function openMainWindow(): Promise<void> {
  if (server === null || mainWindow !== null) return;
  const window = createMainWindow();
  mainWindow = window;
  window.on('closed', () => {
    if (mainWindow === window) mainWindow = null;
  });
  window.on('enter-full-screen', () => {
    if (!window.isDestroyed()) window.webContents.send(IPC.fullscreenChanged, true);
  });
  window.on('leave-full-screen', () => {
    if (!window.isDestroyed()) window.webContents.send(IPC.fullscreenChanged, false);
  });
  const state = getDesktopState();
  const url = buildRendererUrl({
    origin: server.origin,
    token: server.token,
    platform: process.platform,
    base: devRendererBase(),
    onboarded: state.onboarded,
    nativeTitleBar: state.nativeTitleBar,
  });
  await loadRenderer(window, url);
  const queued = pendingDeepLink;
  pendingDeepLink = undefined;
  if (queued !== undefined) handleDeepLink(queued);
}

function isAllowedRendererNavigation(url: string): boolean {
  if (url.startsWith('app://renderer/')) return true;
  const dev = devRendererBase();
  if (dev === undefined) return false;
  try {
    return new URL(url).origin === new URL(dev).origin;
  } catch {
    return false;
  }
}

function installWebContentsGuards(): void {
  session.defaultSession.setPermissionRequestHandler((_contents, permission, callback) => {
    callback(permission === 'notifications' || permission === 'clipboard-sanitized-write');
  });
  session.defaultSession.setPermissionCheckHandler(
    (_contents, permission) =>
      permission === 'notifications' || permission === 'clipboard-sanitized-write',
  );
  app.on('web-contents-created', (_event, contents) => {
    contents.on('will-attach-webview', (event) => {
      event.preventDefault();
    });
    contents.setWindowOpenHandler(() => ({ action: 'deny' }));
    contents.on('will-navigate', (event, url) => {
      if (!isAllowedRendererNavigation(url)) event.preventDefault();
    });
  });
}

async function bootstrap(): Promise<void> {
  installWebContentsGuards();
  if (app.isPackaged) app.setAsDefaultProtocolClient(DEEP_LINK_SCHEME);
  if (process.platform === 'linux') installLinuxDesktopEntry();
  if (process.platform === 'darwin') {
    try {
      app.dock?.setIcon(appIcon());
    } catch {}
  }
  registerRendererProtocol(rendererDistRoot);
  installApplicationMenu(() => mainWindow, getDesktopState().locale);
  registerIpcHandlers({ getWindow: () => mainWindow });
  initAutoUpdater(() => mainWindow);

  const distRoot = rendererDistRoot();
  const dev = devRendererBase() !== undefined || process.env['OMNICODE_DESKTOP_DEV'] === '1';
  try {
    server = await startDesktopServer({
      version: app.getVersion(),
      dev,
      webAssetsDir: distRoot ?? undefined,
    });
  } catch (error) {
    dialog.showErrorBox(
      'OmniCode could not start',
      error instanceof Error ? error.message : String(error),
    );
    app.quit();
    return;
  }
  startupMark('server-ready');
  createTray(() => mainWindow);
  try {
    await openMainWindow();
    startupMark('renderer-loaded');
    const pendingLink = deepLinkFrom(process.argv);
    if (pendingLink !== undefined) handleDeepLink(pendingLink);
  } catch (error) {
    dialog.showErrorBox(
      'OmniCode could not load',
      error instanceof Error ? error.message : String(error),
    );
    app.quit();
  }
}

const hasLock = app.requestSingleInstanceLock();
if (!hasLock) {
  app.quit();
} else {
  app.on('second-instance', (_event, argv) => {
    const link = deepLinkFrom(argv);
    if (link !== undefined) handleDeepLink(link);
    else revealWindow();
  });

  app.on('open-url', (event, url) => {
    event.preventDefault();
    handleDeepLink(url);
  });

  app.once('ready', () => {
    startupMark('app-ready');
    bootstrap().catch((error: unknown) => {
      dialog.showErrorBox(
        'OmniCode could not start',
        error instanceof Error ? error.message : String(error),
      );
      app.quit();
    });
  });

  app.on('activate', () => {
    if (mainWindow === null) {
      void openMainWindow().catch(() => {});
    } else {
      revealWindow();
    }
  });

  app.on('window-all-closed', () => {
    if (process.platform !== 'darwin') app.quit();
  });

  app.on('before-quit', (event) => {
    if (quitting || server === null) return;
    event.preventDefault();
    quitting = true;
    destroyTray();
    stopSleepBlocker();
    stopAutoUpdater();
    const handle = server;
    server = null;
    void handle
      .close()
      .catch(() => {})
      .finally(() => {
        app.quit();
      });
  });
}
