// Tiny reactive i18n (spec 0026c): en + zh dictionaries, `t(key, vars)` reads
// the reactive locale so templates re-render on switch, and the choice is
// persisted in localStorage under `omnicode.locale`.

import { ref } from 'vue';
import { PREF_LOCALE, readPref, writePref } from '../lib/prefs';
import { en } from './en';
import { zh } from './zh';

export type Locale = 'en' | 'zh';

export const LOCALES: readonly Locale[] = ['en', 'zh'];
export const dictionaries: Record<Locale, Record<string, string>> = { en, zh };
export const locale = ref<Locale>('en');

export function isLocale(value: unknown): value is Locale {
  return value === 'en' || value === 'zh';
}

/** Translate a key; `{name}` placeholders are replaced from `vars`. */
export function t(key: string, vars?: Record<string, string | number>): string {
  let text = dictionaries[locale.value][key] ?? en[key] ?? key;
  if (vars) {
    for (const [name, value] of Object.entries(vars)) {
      text = text.replaceAll(`{${name}}`, String(value));
    }
  }
  return text;
}

export function applyLocale(): void {
  if (typeof document === 'undefined') return;
  document.documentElement.lang = locale.value === 'zh' ? 'zh-CN' : 'en';
}

export function setLocale(next: Locale): void {
  locale.value = next;
  writePref(PREF_LOCALE, next);
  applyLocale();
}

/** Restore the persisted locale (default English) and apply it to `<html>`. */
export function initLocale(): void {
  const stored = readPref(PREF_LOCALE);
  if (isLocale(stored)) locale.value = stored;
  applyLocale();
}
