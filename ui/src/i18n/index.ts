import { createI18n } from 'vue-i18n';
import type { LocalePreference } from '@/backend';
import de from './de';
import en from './en';
import es from './es';
import fr from './fr';
import it from './it';
import pt from './pt';

/**
 * The interface languages, each named in itself. Adding one: a messages file
 * typed `typeof fr`, an entry here, the same code in `src-tauri/src/store.rs`
 * (settings check) and in `src-tauri/src/tray.rs` (menu texts).
 */
export const LANGUAGES = [
  { code: 'en', name: 'English' },
  { code: 'fr', name: 'Français' },
  { code: 'de', name: 'Deutsch' },
  { code: 'es', name: 'Español' },
  { code: 'it', name: 'Italiano' },
  { code: 'pt', name: 'Português (Brasil)' },
] as const;

export type Locale = (typeof LANGUAGES)[number]['code'];
export const LOCALES: Locale[] = LANGUAGES.map((l) => l.code);
const FALLBACK: Locale = 'en';

export function isLocale(value: unknown): value is Locale {
  return typeof value === 'string' && (LOCALES as string[]).includes(value);
}

/** The first of the system's preferred languages that the app speaks, else English. */
export function systemLocale(preferred: readonly string[] = browserLanguages()): Locale {
  for (const tag of preferred) {
    const base = tag.toLowerCase().split(/[-_]/)[0];
    if (isLocale(base)) return base;
  }
  return FALLBACK;
}

function browserLanguages(): readonly string[] {
  if (typeof navigator === 'undefined') return [];
  return navigator.languages?.length ? navigator.languages : [navigator.language];
}

export function resolveLocale(pref: LocalePreference): Locale {
  return pref === 'system' ? systemLocale() : pref;
}

export const i18n = createI18n({
  legacy: false,
  locale: systemLocale(),
  fallbackLocale: FALLBACK,
  messages: { en, fr, de, es, it, pt },
  missingWarn: false,
  fallbackWarn: false,
});

export function setLocale(locale: Locale): void {
  i18n.global.locale.value = locale;
  document.documentElement.lang = locale === 'pt' ? 'pt-BR' : locale;
}

/** Country name in the interface language, from the ISO code. */
export function countryName(code: string, locale: Locale): string | undefined {
  try {
    return new Intl.DisplayNames([locale], { type: 'region' }).of(code);
  } catch {
    return undefined;
  }
}
