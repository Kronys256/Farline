import { describe, expect, it } from 'vitest';
import { isLocale, LOCALES, systemLocale } from './index';

describe('systemLocale', () => {
  it('takes the first preferred language the app speaks', () => {
    expect(systemLocale(['de-AT', 'fr-FR'])).toBe('de');
    expect(systemLocale(['ja-JP', 'pt-BR', 'en-US'])).toBe('pt');
    expect(systemLocale(['es_419'])).toBe('es');
  });

  it('falls back to English', () => {
    expect(systemLocale(['ja-JP', 'ko'])).toBe('en');
    expect(systemLocale([])).toBe('en');
  });
});

describe('isLocale', () => {
  it('knows every interface language and nothing else', () => {
    for (const code of LOCALES) expect(isLocale(code)).toBe(true);
    expect(isLocale('system')).toBe(false);
    expect(isLocale('xx')).toBe(false);
    expect(isLocale(null)).toBe(false);
  });
});
