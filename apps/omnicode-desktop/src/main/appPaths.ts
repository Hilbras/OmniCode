import { app } from 'electron';
import { join } from 'node:path';

export function rendererDistDir(): string {
  return app.isPackaged
    ? join(process.resourcesPath, 'desktop-dist')
    : join(app.getAppPath(), 'desktop-dist');
}

export function preloadFilePath(): string {
  return join(__dirname, 'preload.cjs');
}

export function windowStatePath(): string {
  return join(app.getPath('userData'), 'window-state.json');
}

export function appIconPath(): string {
  return app.isPackaged
    ? join(process.resourcesPath, 'icon.png')
    : join(app.getAppPath(), 'build', 'icon.png');
}
