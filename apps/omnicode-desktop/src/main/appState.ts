import { readFileSync, writeFileSync } from 'node:fs';
import { randomUUID } from 'node:crypto';
import { join } from 'node:path';

import { app } from 'electron';

import type { DesktopLocale } from '../shared/desktop';

export interface DesktopState {
  onboarded: boolean;
  updateAutoDownload: boolean;
  deviceId: string;
  locale: DesktopLocale;
  vibrancy: boolean;
  nativeTitleBar: boolean;
  remoteControlRestore: { restoreEnabled: boolean; previousEnabled: boolean };
}

const DEFAULTS: DesktopState = {
  onboarded: false,
  updateAutoDownload: false,
  deviceId: randomUUID(),
  locale: 'en',
  vibrancy: false,
  nativeTitleBar: false,
  remoteControlRestore: { restoreEnabled: false, previousEnabled: false },
};

let cache: DesktopState | null = null;

function statePath(): string {
  return join(app.getPath('userData'), 'desktop-state.json');
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object';
}

function readState(): DesktopState {
  if (cache !== null) return cache;
  let raw: unknown;
  try {
    raw = JSON.parse(readFileSync(statePath(), 'utf8')) as unknown;
  } catch {
    cache = { ...DEFAULTS };
    persist();
    return cache;
  }
  const record = isRecord(raw) ? raw : {};
  const restore = isRecord(record['remoteControlRestore']) ? record['remoteControlRestore'] : {};
  const storedDeviceId = record['deviceId'];
  const deviceId =
    typeof storedDeviceId === 'string' && storedDeviceId !== ''
      ? storedDeviceId
      : DEFAULTS.deviceId;
  cache = {
    onboarded: record['onboarded'] === true,
    updateAutoDownload: record['updateAutoDownload'] === true,
    deviceId,
    locale: record['locale'] === 'zh' ? 'zh' : 'en',
    vibrancy: record['vibrancy'] === true,
    nativeTitleBar: record['nativeTitleBar'] === true,
    remoteControlRestore: {
      restoreEnabled: restore['restoreEnabled'] === true,
      previousEnabled: restore['previousEnabled'] === true,
    },
  };
  if (deviceId !== storedDeviceId) persist();
  return cache;
}

function persist(): void {
  if (cache === null) return;
  try {
    writeFileSync(statePath(), `${JSON.stringify(cache, null, 2)}\n`, 'utf8');
  } catch {}
}

export function getDesktopState(): DesktopState {
  return readState();
}

export function updateDesktopState(patch: Partial<DesktopState>): DesktopState {
  const current = readState();
  cache = {
    ...current,
    ...patch,
    remoteControlRestore: patch.remoteControlRestore ?? current.remoteControlRestore,
  };
  persist();
  return cache;
}
