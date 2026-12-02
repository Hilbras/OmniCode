import { safeGetString, safeSetString, STORAGE_KEYS } from '@vendor/app-core/lib';

export type MotionPreference = 'system' | 'reduced' | 'off';

const PREFERENCES: readonly MotionPreference[] = ['system', 'reduced', 'off'];

export function readMotionPreference(): MotionPreference {
  const value = safeGetString(STORAGE_KEYS.motion);
  return PREFERENCES.find((preference) => preference === value) ?? 'system';
}

export function applyMotionPreference(preference: MotionPreference = readMotionPreference()): void {
  document.documentElement.dataset['motion'] = preference;
}

export function setMotionPreference(preference: MotionPreference): void {
  safeSetString(STORAGE_KEYS.motion, preference);
  applyMotionPreference(preference);
}
