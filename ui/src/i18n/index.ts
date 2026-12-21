import { createI18n } from 'vue-i18n';
import type { LocalePreference } from '@/backend';
import en from './en';
import fr from './fr';

export type Locale = 'fr' | 'en';
export const LOCALES: Locale[] = ['fr', 'en'];

export function systemLocale(): Locale {
  const lang = (typeof navigator !== 'undefined' ? navigator.language : 'en').slice(0, 2);
  return lang === 'fr' ? 'fr' : 'en';
}

export function resolveLocale(pref: LocalePreference): Locale {
  return pref === 'system' ? systemLocale() : pref;
}

export const i18n = createI18n({
  legacy: false,
  locale: systemLocale(),
  fallbackLocale: 'en',
  messages: { fr, en },
  missingWarn: false,
  fallbackWarn: false,
});

export function setLocale(locale: Locale): void {
  i18n.global.locale.value = locale;
  document.documentElement.lang = locale;
}

/** Country name in the interface language, from the ISO code. */
export function countryName(code: string, locale: Locale): string | undefined {
  try {
    return new Intl.DisplayNames([locale], { type: 'region' }).of(code);
  } catch {
    return undefined;
  }
}
