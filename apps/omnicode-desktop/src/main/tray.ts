import { Menu, Tray, app, nativeImage, type BrowserWindow } from 'electron';

import { appIcon } from './icon';

let tray: Tray | null = null;

export function createTray(getWindow: () => BrowserWindow | null): void {
  if (tray !== null) return;
  try {
    const source = appIcon();
    const image = source.isEmpty()
      ? nativeImage.createEmpty()
      : source.resize({ width: process.platform === 'linux' ? 22 : 16, height: process.platform === 'linux' ? 22 : 16 });
    tray = new Tray(image);
    tray.setToolTip('OmniCode');
    tray.setContextMenu(
      Menu.buildFromTemplate([
        {
          label: 'Show OmniCode',
          click: () => {
            const window = getWindow();
            if (window === null) return;
            if (window.isMinimized()) window.restore();
            window.show();
            window.focus();
          },
        },
        { type: 'separator' },
        { label: 'Quit OmniCode', click: () => { app.quit(); } },
      ]),
    );
    tray.on('click', () => {
      const window = getWindow();
      if (window === null) return;
      if (window.isVisible()) window.hide();
      else {
        window.show();
        window.focus();
      }
    });
  } catch {
    tray = null;
  }
}

export function destroyTray(): void {
  try {
    tray?.destroy();
  } catch {}
  tray = null;
}
