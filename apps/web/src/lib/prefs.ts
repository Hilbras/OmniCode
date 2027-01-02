// Non-secret UI preferences (theme, style, locale, layout) survive reloads in
// localStorage. Storage may be unavailable, so reads/writes never throw.

export const PREF_THEME = 'omnicode.theme';
export const PREF_STYLE = 'omnicode.style';
export const PREF_LOCALE = 'omnicode.locale';
export const PREF_SIDEBAR_WIDTH = 'omnicode.sidebarWidth';
export const PREF_SIDEBAR_OPEN = 'omnicode.sidebarOpen';
export const PREF_SHORTCUTS = 'omnicode.shortcuts';
export const PREF_ONBOARDING = 'omnicode.onboarding.done';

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
