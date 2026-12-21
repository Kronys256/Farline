import { describe, expect, it } from 'vitest';
import { buildMockCatalog } from '@/backend/mockData';
import { buildIndex, normalize, shortName } from './search';

const catalog = buildMockCatalog();
const fr = (code: string) => new Intl.DisplayNames(['fr'], { type: 'region' }).of(code);
const index = buildIndex(catalog, fr);

describe('normalize', () => {
  it('drops accents and case', () => {
    expect(normalize('  Zürich ')).toBe('zurich');
    expect(normalize('São Paulo')).toBe('sao paulo');
  });
});

describe('search', () => {
  it('finds a city without its accents', () => {
    const zurich = catalog.countries.flatMap((c) => c.cities).find((c) => normalize(c.name) === 'zurich');
    expect(zurich).toBeDefined();
    expect(index.search('zurich')[0]?.key).toBe(`city:${zurich?.id}`);
  });

  it('finds a country by its localized name and by its ISO code', () => {
    const germany = catalog.countries.find((c) => c.code === 'DE');
    expect(index.search('allemagne')[0]?.key).toBe(`country:${germany?.id}`);
    expect(index.search('de').map((p) => p.key)).toContain(`country:${germany?.id}`);
  });

  it('puts prefix matches first', () => {
    const first = index.search('par')[0];
    expect(first?.label).toBe('Paris');
  });

  it('finds servers by short name', () => {
    const server = catalog.servers.find((s) => s.countryCode === 'FR');
    expect(server).toBeDefined();
    const name = shortName(server?.hostname ?? '');
    const hit = index.search(name)[0];
    expect(hit?.kind).toBe('server');
    expect(hit?.label).toBe(name);
  });

  it('returns nothing for an empty query', () => {
    expect(index.search('   ')).toEqual([]);
  });
});
