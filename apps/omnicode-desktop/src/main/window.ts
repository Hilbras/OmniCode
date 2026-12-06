import { readFileSync, writeFileSync } from 'node:fs';

import { BrowserWindow, nativeTheme, screen, shell, type BrowserWindowConstructorOptions } from 'electron';

import { preloadFilePath, windowStatePath } from './appPaths';
import { getDesktopState } from './appState';
import { appIcon } from './icon';
import { normalizeRendererBase } from './rendererUrl';
import { startupMark } from './startupLog';
import { parseWindowState, restoreBounds } from './windowState';

export const WINDOWS_TITLEBAR_HEIGHT = 36;

const MIN_WIDTH = 720;
const MIN_HEIGHT = 480;

function isDark(): boolean {
  return nativeTheme.shouldUseDarkColors;
}

function titleBarOptions(): Partial<BrowserWindowConstructorOptions> {
  if (process.platform === 'darwin') {
    return { titleBarStyle: 'hidden', trafficLightPosition: { x: 14, y: 10 } };
  }
  if (process.platform === 'linux' && getDesktopState().nativeTitleBar) {
    return { frame: true, titleBarStyle: 'default' };
  }
  return {
    frame: false,
    titleBarStyle: 'hidden',
    titleBarOverlay: {
      color: '#00000000',
      symbolColor: isDark() ? '#f2f2f2' : '#202020',
      height: WINDOWS_TITLEBAR_HEIGHT,
    },
  };
}

function readStoredState(): ReturnType<typeof parseWindowState> {
  try {
    const raw = JSON.parse(readFileSync(windowStatePath(), 'utf8')) as unknown;
    if (raw === null || typeof raw !== 'object' || (raw as { version?: unknown }).version !== 2) {
      return { maximized: false };
    }
    return parseWindowState(raw);
  } catch {
    return {};
  }
}

function saveWindowState(win: BrowserWindow): void {
  try {
    const bounds = win.getNormalBounds();
    const state = {
      version: 2,
      bounds: {
        x: bounds.x,
        y: bounds.y,
        width: bounds.width,
        height: bounds.height,
      },
      maximized: win.isMaximized(),
    };
    writeFileSync(windowStatePath(), `${JSON.stringify(state, null, 2)}\n`, 'utf8');
  } catch {}
}

export function applyTitleBarOverlay(win: BrowserWindow): void {
  if (win.isDestroyed() || process.platform === 'darwin') return;
  try {
    win.setTitleBarOverlay({
      color: '#00000000',
      symbolColor: isDark() ? '#f2f2f2' : '#202020',
      height: WINDOWS_TITLEBAR_HEIGHT,
    });
  } catch {}
}

function presentWindow(win: BrowserWindow, maximize: boolean): void {
  if (win.isMinimized()) win.restore();
  // Wayland can leave a show:false window minimized after show(); toggling
  // always-on-top forces it onto the current workspace before we release it.
  win.setAlwaysOnTop(true);
  try {
    win.show();
    if (win.isMinimized()) win.restore();
    if (maximize) win.maximize();
  } finally {
    win.setAlwaysOnTop(false);
  }
  win.focus();
  win.moveTop();
}

export function createMainWindow(): BrowserWindow {
  const stored = readStoredState();
  const saved = stored.bounds;
  const workArea =
    saved === undefined || saved.x === undefined || saved.y === undefined
      ? screen.getPrimaryDisplay().workArea
      : screen.getDisplayMatching({
          x: saved.x,
          y: saved.y,
          width: saved.width,
          height: saved.height,
        }).workArea;
  const bounds = restoreBounds(stored.bounds, workArea);
  const win = new BrowserWindow({
    ...bounds,
    minWidth: MIN_WIDTH,
    minHeight: MIN_HEIGHT,
    show: false,
    title: 'OmniCode',
    backgroundColor: isDark() ? '#0d0b08' : '#faf9f5',
    icon: appIcon(),
    ...titleBarOptions(),
    webPreferences: {
      preload: preloadFilePath(),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      webviewTag: false,
      navigateOnDragDrop: false,
      safeDialogs: true,
      spellcheck: true,
    },
  });

  if (process.platform !== 'darwin') win.setIcon(appIcon());
  if (process.platform !== 'darwin' && !(process.platform === 'linux' && getDesktopState().nativeTitleBar)) {
    win.setMenuBarVisibility(false);
  }
  win.on('close', () => {
    saveWindowState(win);
  });
  // Maximizing a hidden window leaves it minimized on Wayland; maximize after show().
  win.once('ready-to-show', () => {
    startupMark('window-ready-to-show');
    presentWindow(win, stored.maximized === true);
  });

  win.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:\/\//i.test(url)) void shell.openExternal(url);
    return { action: 'deny' };
  });
  win.webContents.on('will-navigate', (event, url) => {
    if (isRendererUrl(url)) return;
    event.preventDefault();
    if (/^https?:\/\//i.test(url)) void shell.openExternal(url);
  });
  const syncOverlay = (): void => {
    applyTitleBarOverlay(win);
  };
  nativeTheme.on('updated', syncOverlay);
  win.on('closed', () => nativeTheme.removeListener('updated', syncOverlay));

  return win;
}

export function isRendererUrl(url: string): boolean {
  if (url.startsWith('app://renderer/')) return true;
  const devBase = normalizeRendererBase(process.env['OMNICODE_DESKTOP_RENDERER_URL']);
  if (devBase === undefined) return false;
  try {
    return url.startsWith(`${new URL(devBase).origin}/`);
  } catch {
    return false;
  }
}

export async function loadRenderer(win: BrowserWindow, url: string): Promise<void> {
  await win.loadURL(url);
  presentWindow(win, false);
}
