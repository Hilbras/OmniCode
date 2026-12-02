import { Menu, app, shell, type BrowserWindow, type MenuItemConstructorOptions } from 'electron';

import type { DesktopLocale, MenuPopupRequest, WindowsMenuId } from '../shared/desktop';
import { IPC } from '../shared/ipcChannels';
import {
  MENU_SHORTCUT_ACTION_IDS,
  resolveMenuAccelerator,
  type MenuShortcutActionId,
  type MenuShortcutBindings,
} from './menuAccelerator';

interface MenuLabels {
  file: string;
  edit: string;
  view: string;
  help: string;
  settings: string;
  newChat: string;
  openFolder: string;
  closeWindow: string;
  quit: string;
  undo: string;
  redo: string;
  cut: string;
  copy: string;
  paste: string;
  delete: string;
  selectAll: string;
  reload: string;
  forceReload: string;
  devTools: string;
  resetZoom: string;
  zoomIn: string;
  zoomOut: string;
  fullscreen: string;
  terminal: string;
  documentation: string;
  logs: string;
  about: string;
}

const LABELS: Record<DesktopLocale, MenuLabels> = {
  en: {
    file: 'File',
    edit: 'Edit',
    view: 'View',
    help: 'Help',
    settings: 'Settings…',
    newChat: 'New Chat',
    openFolder: 'Open Folder…',
    closeWindow: 'Close Window',
    quit: 'Quit OmniCode',
    undo: 'Undo',
    redo: 'Redo',
    cut: 'Cut',
    copy: 'Copy',
    paste: 'Paste',
    delete: 'Delete',
    selectAll: 'Select All',
    reload: 'Reload',
    forceReload: 'Force Reload',
    devTools: 'Toggle Developer Tools',
    resetZoom: 'Actual Size',
    zoomIn: 'Zoom In',
    zoomOut: 'Zoom Out',
    fullscreen: 'Toggle Full Screen',
    terminal: 'Toggle Terminal',
    documentation: 'Documentation',
    logs: 'Open Logs Folder',
    about: 'About OmniCode',
  },
  zh: {
    file: '文件',
    edit: '编辑',
    view: '视图',
    help: '帮助',
    settings: '设置…',
    newChat: '新建对话',
    openFolder: '打开文件夹…',
    closeWindow: '关闭窗口',
    quit: '退出 OmniCode',
    undo: '撤销',
    redo: '重做',
    cut: '剪切',
    copy: '复制',
    paste: '粘贴',
    delete: '删除',
    selectAll: '全选',
    reload: '重新加载',
    forceReload: '强制重新加载',
    devTools: '开发者工具',
    resetZoom: '实际大小',
    zoomIn: '放大',
    zoomOut: '缩小',
    fullscreen: '切换全屏',
    terminal: '切换终端',
    documentation: '文档',
    logs: '打开日志文件夹',
    about: '关于 OmniCode',
  },
};

const DEFAULT_MENU_ACCELERATORS: Readonly<Record<MenuShortcutActionId, string>> = {
  openSettings: 'Command+,',
  newSession: 'CmdOrCtrl+N',
  closeSessionView: 'CmdOrCtrl+W',
  openFolder: 'CmdOrCtrl+O',
  toggleTerminal: 'CmdOrCtrl+J',
};

const MENU_ITEM_BY_ACTION: Readonly<Record<MenuShortcutActionId, string>> = {
  openSettings: 'open-settings',
  newSession: 'new-chat',
  closeSessionView: 'close-session-view',
  openFolder: 'open-folder',
  toggleTerminal: 'toggle-terminal',
};

let applicationMenu: Menu | null = null;
let locale: DesktopLocale = 'en';
let suspended = false;
let menuShortcutBindings: MenuShortcutBindings | null = null;
let getWindow: () => BrowserWindow | null = () => null;
let popupSerial = 0;
let activePopup: { id: WindowsMenuId; menu: Menu; serial: number } | null = null;

function sendMenuAction(id: string): void {
  const win = getWindow();
  if (win === null || win.isDestroyed()) return;
  win.webContents.send(IPC.menuAction, id);
}

function accelerator(binding: string | undefined): string | undefined {
  return suspended ? undefined : binding;
}

function menuAccelerators(): Record<string, string | undefined> {
  const accelerators: Record<string, string | undefined> = {};
  for (const actionId of MENU_SHORTCUT_ACTION_IDS) {
    accelerators[MENU_ITEM_BY_ACTION[actionId]] = accelerator(
      resolveMenuAccelerator(menuShortcutBindings?.[actionId], DEFAULT_MENU_ACCELERATORS[actionId]),
    );
  }
  return accelerators;
}

function buildMenu(labels: MenuLabels): Menu {
  const isMac = process.platform === 'darwin';
  const accelerators = menuAccelerators();

  const fileItems: MenuItemConstructorOptions[] = [
    {
      id: 'new-chat',
      label: labels.newChat,
      accelerator: accelerators['new-chat'],
      click: () => { sendMenuAction('new-chat'); },
    },
    {
      id: 'open-folder',
      label: labels.openFolder,
      accelerator: accelerators['open-folder'],
      click: () => { sendMenuAction('open-folder'); },
    },
    { type: 'separator' },
    {
      id: 'close-session-view',
      label: labels.closeWindow,
      accelerator: accelerators['close-session-view'],
      click: () => { sendMenuAction('close-session-view'); },
    },
    ...(isMac ? [] : [{ type: 'separator' as const }, { role: 'quit' as const, label: labels.quit }]),
  ];

  const editItems: MenuItemConstructorOptions[] = [
    {
      id: 'undo',
      label: labels.undo,
      accelerator: accelerator('CmdOrCtrl+Z'),
      click: () => { sendMenuAction('undo'); },
    },
    {
      id: 'redo',
      label: labels.redo,
      accelerator: accelerator(isMac ? 'Shift+Command+Z' : 'Ctrl+Y'),
      click: () => { sendMenuAction('redo'); },
    },
    { type: 'separator' },
    { role: 'cut', label: labels.cut },
    { role: 'copy', label: labels.copy },
    { role: 'paste', label: labels.paste },
    { role: 'delete', label: labels.delete },
    { type: 'separator' },
    {
      id: 'select-all',
      label: labels.selectAll,
      accelerator: accelerator('CmdOrCtrl+A'),
      click: () => { sendMenuAction('select-all'); },
    },
  ];

  const viewItems: MenuItemConstructorOptions[] = [
    {
      id: 'browser-reload',
      label: labels.reload,
      accelerator: accelerator('CmdOrCtrl+R'),
      click: () => { sendMenuAction('browser-reload'); },
    },
    { role: 'forceReload', label: labels.forceReload },
    { role: 'toggleDevTools', label: labels.devTools },
    { type: 'separator' },
    { role: 'resetZoom', label: labels.resetZoom },
    { role: 'zoomIn', label: labels.zoomIn },
    { role: 'zoomOut', label: labels.zoomOut },
    { type: 'separator' },
    {
      id: 'toggle-terminal',
      label: labels.terminal,
      accelerator: accelerators['toggle-terminal'],
      click: () => { sendMenuAction('toggle-terminal'); },
    },
    { type: 'separator' },
    { role: 'togglefullscreen', label: labels.fullscreen },
  ];

  const helpItems: MenuItemConstructorOptions[] = [
    {
      id: 'help-docs',
      label: labels.documentation,
      click: () => {
        void shell.openExternal('https://github.com/Hilbras/OmniCode');
      },
    },
    {
      id: 'open-logs-folder',
      label: labels.logs,
      click: () => {
        try {
          void shell.openPath(app.getPath('logs'));
        } catch {}
      },
    },
    ...(isMac
      ? []
      : [
          { type: 'separator' as const },
          {
            id: 'help-about',
            label: labels.about,
            click: () => { app.showAboutPanel(); },
          },
        ]),
  ];

  const template: MenuItemConstructorOptions[] = [
    ...(isMac
      ? [
          {
            label: app.name,
            submenu: [
              { role: 'about' as const, label: labels.about },
              { type: 'separator' as const },
              {
                id: 'open-settings',
                label: labels.settings,
                accelerator: accelerators['open-settings'],
                click: () => { sendMenuAction('open-settings'); },
              },
              { type: 'separator' as const },
              { role: 'services' as const },
              { type: 'separator' as const },
              { role: 'hide' as const },
              { role: 'hideOthers' as const },
              { role: 'unhide' as const },
              { type: 'separator' as const },
              { role: 'quit' as const, label: labels.quit },
            ],
          },
        ]
      : []),
    { id: 'file-menu', label: labels.file, submenu: fileItems },
    { id: 'edit-menu', label: labels.edit, submenu: editItems },
    { id: 'view-menu', label: labels.view, submenu: viewItems },
    { id: 'help-menu', label: labels.help, submenu: helpItems },
  ];

  return Menu.buildFromTemplate(template);
}

export function installApplicationMenu(
  windowGetter: () => BrowserWindow | null,
  initialLocale: DesktopLocale,
): void {
  getWindow = windowGetter;
  locale = initialLocale;
  rebuildApplicationMenu();
}

export function setMenuLocale(next: DesktopLocale): void {
  if (next === locale) return;
  locale = next;
  rebuildApplicationMenu();
}

export function setMenuSuspended(next: boolean): void {
  if (next === suspended) return;
  suspended = next;
  rebuildApplicationMenu();
}

export function setMenuShortcuts(next: MenuShortcutBindings): void {
  const current = menuShortcutBindings;
  const unchanged =
    current !== null &&
    MENU_SHORTCUT_ACTION_IDS.every((actionId) => current[actionId] === next[actionId]);
  if (unchanged) return;
  menuShortcutBindings = next;
  rebuildApplicationMenu();
}

function rebuildApplicationMenu(): void {
  applicationMenu = buildMenu(LABELS[locale]);
  Menu.setApplicationMenu(applicationMenu);
}

export function normalizeMenuPopupPoint(
  x: number,
  y: number,
  zoomFactor: number,
): { x: number; y: number } | null {
  if (![x, y, zoomFactor].every(Number.isFinite) || zoomFactor <= 0) return null;
  return {
    x: Math.max(0, Math.round(x * zoomFactor)),
    y: Math.max(0, Math.round(y * zoomFactor)),
  };
}

export function popupWindowsMenu(request: MenuPopupRequest): Promise<{ opened: boolean }> {
  if (process.platform === 'darwin') return Promise.resolve({ opened: false });
  const win = getWindow();
  const submenu = applicationMenu?.getMenuItemById(`${request.id}-menu`)?.submenu;
  if (win === null || win.isDestroyed() || submenu === undefined) {
    return Promise.resolve({ opened: false });
  }
  const point = normalizeMenuPopupPoint(request.x, request.y, win.webContents.getZoomFactor());
  if (point === null) return Promise.resolve({ opened: false });

  const serial = ++popupSerial;
  if (activePopup !== null) {
    activePopup.menu.closePopup(win);
    const toggledSame = activePopup.id === request.id;
    activePopup = null;
    if (toggledSame) return Promise.resolve({ opened: false });
  }

  return new Promise((resolve) => {
    activePopup = { id: request.id, menu: submenu, serial };
    try {
      submenu.popup({
        window: win,
        x: point.x,
        y: point.y,
        callback: () => {
          if (activePopup?.serial === serial) activePopup = null;
          resolve({ opened: true });
        },
      });
    } catch {
      if (activePopup?.serial === serial) activePopup = null;
      resolve({ opened: false });
    }
  });
}
