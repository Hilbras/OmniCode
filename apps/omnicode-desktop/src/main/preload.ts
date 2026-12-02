import { contextBridge, ipcRenderer, webUtils } from 'electron';

import type {
  ColorScheme,
  DesktopLocale,
  LinuxNativeTitleBarResult,
  MenuActionListener,
  MenuPopupRequest,
  OpenDialogResult,
  PreventSleepState,
  ProviderModelsFetchResult,
  SaveDialogResult,
  TrayAttention,
  Unsubscribe,
  UpdateCheckResult,
  UpdateStatus,
} from '../shared/desktop';
import { IPC } from '../shared/ipcChannels';

function subscribe<T>(channel: string, callback: (payload: T) => void): Unsubscribe {
  const listener = (_event: unknown, payload: T): void => {
    callback(payload);
  };
  ipcRenderer.on(channel, listener);
  return () => {
    ipcRenderer.removeListener(channel, listener);
  };
}

const noopSubscription = (): Unsubscribe => () => {};

const api = {
  platform: process.platform,
  browserOverlaySupported: false,

  setTheme: (scheme: ColorScheme): void => {
    ipcRenderer.send(IPC.setTheme, scheme);
  },
  setLocale: (locale: DesktopLocale): void => {
    ipcRenderer.send(IPC.setLocale, locale);
  },
  setMenuSuspended: (suspended: boolean): void => {
    ipcRenderer.send(IPC.setMenuSuspended, suspended);
  },
  setMenuShortcuts: (bindings: Record<string, string | null>): void => {
    ipcRenderer.send(IPC.setMenuShortcuts, bindings);
  },
  popupWindowsMenu: (request: MenuPopupRequest): Promise<{ opened: boolean }> =>
    ipcRenderer.invoke(IPC.menuPopup, request) as Promise<{ opened: boolean }>,
  onMenuAction: (callback: MenuActionListener): Unsubscribe =>
    subscribe<string>(IPC.menuAction, callback),

  openExternal: (url: string): Promise<boolean> =>
    ipcRenderer.invoke(IPC.openExternal, url) as Promise<boolean>,
  writeClipboardText: (text: string): Promise<boolean> =>
    ipcRenderer.invoke(IPC.clipboardWrite, text) as Promise<boolean>,
  updateServerCredential: (token: string): Promise<void> =>
    ipcRenderer.invoke(IPC.updateServerCredential, token) as Promise<void>,

  showOpenDialog: (options: Record<string, unknown>): Promise<OpenDialogResult> =>
    ipcRenderer.invoke(IPC.showOpenDialog, options) as Promise<OpenDialogResult>,
  showSaveDialog: (options: Record<string, unknown>): Promise<SaveDialogResult> =>
    ipcRenderer.invoke(IPC.showSaveDialog, options) as Promise<SaveDialogResult>,
  getPathForFile: (file: Parameters<typeof webUtils.getPathForFile>[0]): string | null => {
    try {
      return webUtils.getPathForFile(file);
    } catch {
      return null;
    }
  },

  setOnboarded: (): void => {
    ipcRenderer.send(IPC.setOnboarded);
  },
  getOnboarded: (): Promise<boolean> => ipcRenderer.invoke(IPC.getOnboarded) as Promise<boolean>,

  isFullscreen: (): Promise<boolean> => ipcRenderer.invoke(IPC.isFullscreen) as Promise<boolean>,
  onFullscreenChanged: (callback: (fullscreen: boolean) => void): Unsubscribe =>
    subscribe<boolean>(IPC.fullscreenChanged, callback),

  showWindow: (): void => {
    ipcRenderer.send(IPC.showWindow);
  },
  hideWindow: (): void => {
    ipcRenderer.send(IPC.hideWindow);
  },
  showSelectionContextMenu: (selectionText: string): void => {
    ipcRenderer.send(IPC.showSelectionContextMenu, selectionText);
  },

  log: (level: 'info' | 'warn' | 'error', message: string, detail?: unknown): void => {
    ipcRenderer.send(IPC.log, level, message, detail);
  },
  track: (_event: string, _properties?: Record<string, unknown>): void => {},
  reportStartupMilestone: (milestone: string, stage?: string): void => {
    ipcRenderer.send(IPC.startupMilestone, milestone, stage);
  },

  isScreenshotSupported: (): boolean => false,
  captureScreenshot: (): Promise<never> => ipcRenderer.invoke(IPC.captureScreenshot) as Promise<never>,
  onScreenshotHotkey: noopSubscription,
  onScreenshotHotkeyResult: noopSubscription,

  getUpdateStatus: (): Promise<UpdateStatus> =>
    ipcRenderer.invoke(IPC.getUpdateStatus) as Promise<UpdateStatus>,
  onUpdateStatus: (callback: (status: UpdateStatus) => void): Unsubscribe =>
    subscribe<UpdateStatus>(IPC.updateStatus, callback),
  checkForUpdates: (): Promise<UpdateCheckResult> =>
    ipcRenderer.invoke(IPC.checkForUpdates) as Promise<UpdateCheckResult>,
  downloadUpdate: (): Promise<void> => ipcRenderer.invoke(IPC.downloadUpdate) as Promise<void>,
  installUpdate: (): Promise<void> => ipcRenderer.invoke(IPC.installUpdate) as Promise<void>,
  getUpdateAutoDownload: (): Promise<boolean> =>
    ipcRenderer.invoke(IPC.getUpdateAutoDownload) as Promise<boolean>,
  setUpdateAutoDownload: (enabled: boolean): Promise<void> =>
    ipcRenderer.invoke(IPC.setUpdateAutoDownload, enabled) as Promise<void>,

  getVibrancy: (): Promise<boolean> => ipcRenderer.invoke(IPC.getVibrancy) as Promise<boolean>,
  setVibrancy: (enabled: boolean): Promise<void> =>
    ipcRenderer.invoke(IPC.setVibrancy, enabled) as Promise<void>,
  setLinuxNativeTitleBar: (enabled: boolean): Promise<LinuxNativeTitleBarResult> =>
    ipcRenderer.invoke(IPC.setLinuxNativeTitleBar, enabled) as Promise<LinuxNativeTitleBarResult>,

  getPreventSleepState: (): Promise<PreventSleepState> =>
    ipcRenderer.invoke(IPC.getPreventSleepState) as Promise<PreventSleepState>,
  setPreventSystemSleep: (mode: string): Promise<PreventSleepState> =>
    ipcRenderer.invoke(IPC.setPreventSystemSleep, mode) as Promise<PreventSleepState>,
  setPreventLidSleep: (enabled: boolean): Promise<PreventSleepState> =>
    ipcRenderer.invoke(IPC.setPreventLidSleep, enabled) as Promise<PreventSleepState>,

  fetchProviderModels: (request: {
    url: string;
    headers: Record<string, string>;
    timeoutMs: number;
  }): Promise<ProviderModelsFetchResult> =>
    ipcRenderer.invoke(IPC.fetchProviderModels, request) as Promise<ProviderModelsFetchResult>,

  setTrayAttention: (attention: TrayAttention): void => {
    ipcRenderer.send(IPC.setTrayAttention, attention);
  },
  onTraySelectSession: noopSubscription,
  onQuitConfirm: (
    callback: (requestId: number, reasons: Array<'busy' | 'remote-control'>) => void,
  ): Unsubscribe =>
    subscribe<{ requestId: number; reasons: Array<'busy' | 'remote-control'> }>(
      IPC.quitConfirm,
      (payload) => {
        callback(payload.requestId, payload.reasons);
      },
    ),
  onQuitConfirmCancel: (callback: (requestId: number) => void): Unsubscribe =>
    subscribe<number>(IPC.quitConfirmCancel, callback),
  respondQuitConfirm: (
    choice: 'quit' | 'cancel' | 'unavailable',
    requestId: number,
  ): Promise<void> => {
    ipcRenderer.send(IPC.quitConfirmResponse, { choice, requestId });
    return Promise.resolve();
  },
  onFailureToast: noopSubscription,
  onLaunchAction: noopSubscription,
  onDeepLinkAuth: (callback: () => void): Unsubscribe =>
    subscribe<void>(IPC.deepLinkAuth, callback),
  onBrowserAnnotationRequested: noopSubscription,
  onBrowserOpenLinkRequested: noopSubscription,
  onBrowserCloseRequested: noopSubscription,
};

contextBridge.exposeInMainWorld('kimiDesktop', api);
