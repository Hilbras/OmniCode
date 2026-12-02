import { createI18n, type I18n } from 'vue-i18n';
import en from './locales/en';

export type KimiMessageSchema = { en: typeof en; zh: typeof en };

export const messages = { en } as unknown as KimiMessageSchema;

const LOCALE_STORAGE_KEY = 'kimi-locale';

export function detect(): 'en' | 'zh' {
  let stored: string | null = null;
  try {
    stored = globalThis.localStorage?.getItem(LOCALE_STORAGE_KEY) ?? null;
  } catch {
    stored = null;
  }
  if (stored === 'en' || stored === 'zh') return stored;
  return globalThis.navigator?.language?.toLowerCase().startsWith('zh') ? 'zh' : 'en';
}

export type KimiI18n = I18n<KimiMessageSchema, {}, {}, string, false>;

const zhLoads = new WeakMap<KimiI18n, Promise<void>>();

export function loadLocaleMessages(i18n: KimiI18n, locale: string): Promise<void> {
  if (locale !== 'zh') return Promise.resolve();
  let loading = zhLoads.get(i18n);
  if (loading === undefined) {
    loading = import('./locales/zh').then((module) => {
      i18n.global.setLocaleMessage('zh', module.default as unknown as typeof en);
    });
    zhLoads.set(i18n, loading);
  }
  return loading;
}

export function createOmniI18n(opts: { locale?: string }): KimiI18n {
  const locale = opts.locale ?? detect();
  const i18n = createI18n({
    legacy: false,
    locale,
    fallbackLocale: 'en',
    messages,
    warnHtmlMessage: false,
  });
  void loadLocaleMessages(i18n, locale);
  return i18n;
}
