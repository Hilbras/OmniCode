import { createOmniI18n, detect, loadLocaleMessages } from '@vendor/app-i18n';
import { safeSetString, STORAGE_KEYS } from '@vendor/app-core/lib';

export const availableLocales = [
  { code: 'en', label: 'English' },
  { code: 'zh', label: '简体中文' },
] as const;

export type LocaleCode = (typeof availableLocales)[number]['code'];

export const i18n = createOmniI18n({ locale: detect() });

export function setLocale(l: LocaleCode): void {
  if (l === 'zh') {
    void loadLocaleMessages(i18n, 'zh').then(() => {
      i18n.global.locale.value = l;
      safeSetString(STORAGE_KEYS.locale, l);
    });
    return;
  }
  i18n.global.locale.value = l;
  safeSetString(STORAGE_KEYS.locale, l);
}

export default i18n;
