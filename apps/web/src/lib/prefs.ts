// Non-secret UI preferences (theme, locale) survive reloads in localStorage.
// Storage may be unavailable (private mode, tests without DOM), so reads and
// writes never throw.

export const PREF_THEME = 'omnicode.theme';
export const PREF_LOCALE = 'omnicode.locale';

export function readPref(key: string): string | undefined {
  try {
    if (typeof localStorage === 'undefined') return undefined;
    return localStorage.getItem(key) ?? undefined;
  } catch {
    return undefined;
  }
}

export function writePref(key: string, value: string): void {
  try {
    if (typeof localStorage === 'undefined') return;
    localStorage.setItem(key, value);
  } catch {
    /* storage unavailable: keep the in-memory preference */
  }
}
