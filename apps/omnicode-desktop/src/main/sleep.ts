import { powerSaveBlocker } from 'electron';

import type { PreventSleepState, SleepPreventionMode } from '../shared/desktop';

let mode: SleepPreventionMode = 'allow-sleep';
let blockerId: number | null = null;

function isMode(value: unknown): value is SleepPreventionMode {
  return (
    value === 'allow-sleep' ||
    value === 'prevent-app-suspension' ||
    value === 'prevent-display-sleep'
  );
}

function stopBlocker(): void {
  if (blockerId === null) return;
  try {
    if (powerSaveBlocker.isStarted(blockerId)) powerSaveBlocker.stop(blockerId);
  } catch {}
  blockerId = null;
}

export function getPreventSleepState(): PreventSleepState {
  return { system: mode, lid: false, lidSupported: false };
}

export function setPreventSystemSleep(next: unknown): PreventSleepState {
  const requested: SleepPreventionMode = isMode(next) ? next : 'allow-sleep';
  stopBlocker();
  mode = requested;
  if (requested !== 'allow-sleep') {
    try {
      blockerId = powerSaveBlocker.start(requested);
    } catch {
      mode = 'allow-sleep';
    }
  }
  return getPreventSleepState();
}

export function setPreventLidSleep(_enabled: unknown): PreventSleepState {
  return getPreventSleepState();
}

export function stopSleepBlocker(): void {
  stopBlocker();
  mode = 'allow-sleep';
}
