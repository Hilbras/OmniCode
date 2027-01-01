// i18n parity and persistence (spec 0026c): en/zh dictionaries must cover
// the exact same keys with matching placeholders, and the locale switch
// updates <html lang> and survives a reload.

import { beforeEach, describe, expect, it } from 'vitest';
import { dictionaries, initLocale, isLocale, locale, setLocale, t } from '../src/i18n';
import { en } from '../src/i18n/en';
import { zh } from '../src/i18n/zh';
import { PREF_LOCALE } from '../src/lib/prefs';

function placeholders(text: string): string[] {
  return [...text.matchAll(/\{(\w+)\}/g)].map((match) => match[1] ?? '').sort();
}

describe('i18n', () => {
  beforeEach(() => {
    localStorage.clear();
    locale.value = 'en';
    document.documentElement.lang = 'en';
  });

  it('keeps en and zh dictionaries in parity with matching placeholders', () => {
    const enKeys = Object.keys(en).sort();
    const zhKeys = Object.keys(zh).sort();
    expect(zhKeys).toEqual(enKeys);
    for (const key of enKeys) {
      expect(en[key]?.trim(), `en:${key}`).toBeTruthy();
      expect(zh[key]?.trim(), `zh:${key}`).toBeTruthy();
      expect(placeholders(zh[key] ?? ''), `placeholders:${key}`).toEqual(
        placeholders(en[key] ?? ''),
      );
    }
    expect(Object.keys(dictionaries)).toEqual(['en', 'zh']);
  });

  it('interpolates named variables and falls back to the key', () => {
    expect(t('sidebar.events', { count: 3 })).toBe('3 events');
    expect(t('missing.key')).toBe('missing.key');
    expect(isLocale('zh')).toBe(true);
    expect(isLocale('fr')).toBe(false);
  });

  it('switches locale, updates <html lang> and persists the choice', () => {
    setLocale('zh');
    expect(t('panel.chat')).toBe('对话');
    expect(t('sidebar.events', { count: 2 })).toBe('2 个事件');
    expect(document.documentElement.lang).toBe('zh-CN');
    expect(localStorage.getItem(PREF_LOCALE)).toBe('zh');

    // Simulate a reload: the module defaults to en, then restores storage.
    locale.value = 'en';
    initLocale();
    expect(locale.value).toBe('zh');
    expect(t('panel.files')).toBe('文件');
  });

  it('ignores an unknown stored locale and stays on English', () => {
    localStorage.setItem(PREF_LOCALE, 'fr');
    locale.value = 'en';
    initLocale();
    expect(locale.value).toBe('en');
    expect(document.documentElement.lang).toBe('en');
  });
});
