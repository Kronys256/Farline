/*
 * Place search over the catalog: countries (API name, localized name, ISO
 * code), cities and servers by short name (`fr1282`). Accent and case
 * insensitive, so « lyon », « Lyon » and « zurich » for « Zürich » all match.
 */
import type { Catalog, CityEntry, CountryEntry, PlaceKey, Server } from '@/backend';

export type PlaceKind = 'country' | 'city' | 'server';

export interface Place {
  key: PlaceKey;
  kind: PlaceKind;
  /** What the user reads first: country, city or server short name. */
  label: string;
  countryCode: string;
  country: CountryEntry;
  city?: CityEntry;
  server?: Server;
}

export function normalize(text: string): string {
  return text
    .normalize('NFD')
    .replace(/\p{Diacritic}/gu, '')
    .toLowerCase()
    .trim();
}

/** `fr1282.nordvpn.com` → `fr1282`. */
export const shortName = (hostname: string) => hostname.split('.')[0] ?? hostname;

export interface PlaceIndex {
  /** Every country and city, for lookups by key. */
  byKey: Map<PlaceKey, Place>;
  search(query: string, limit?: number): Place[];
}

interface Entry {
  place: Place;
  terms: string[];
}

function score(terms: string[], q: string): number {
  let best = 0;
  for (const t of terms) {
    if (t === q) return 100;
    if (t.startsWith(q)) best = Math.max(best, 80);
    else if (t.split(/[\s-]+/).some((w) => w.startsWith(q))) best = Math.max(best, 60);
    else if (q.length >= 3 && t.includes(q)) best = Math.max(best, 30);
  }
  return best;
}

/**
 * @param localName localized country name (for example from Intl.DisplayNames), or undefined.
 */
export function buildIndex(catalog: Catalog, localName: (code: string) => string | undefined): PlaceIndex {
  const byKey = new Map<PlaceKey, Place>();
  const entries: Entry[] = [];
  const countryByCode = new Map<string, CountryEntry>();

  for (const country of catalog.countries) {
    countryByCode.set(country.code, country);
    const local = localName(country.code);
    const place: Place = {
      key: `country:${country.id}`,
      kind: 'country',
      label: local ?? country.name,
      countryCode: country.code,
      country,
    };
    byKey.set(place.key, place);
    entries.push({
      place,
      terms: [...new Set([normalize(country.name), normalize(local ?? ''), country.code.toLowerCase()])].filter(Boolean),
    });
    for (const city of country.cities) {
      const cityPlace: Place = {
        key: `city:${city.id}`,
        kind: 'city',
        label: city.name,
        countryCode: country.code,
        country,
        city,
      };
      byKey.set(cityPlace.key, cityPlace);
      entries.push({ place: cityPlace, terms: [normalize(city.name)] });
    }
  }

  const servers = catalog.servers;

  return {
    byKey,
    search(query, limit = 8) {
      const q = normalize(query);
      if (!q) return [];
      const found = entries
        .map((e) => ({ place: e.place, s: score(e.terms, q) }))
        .filter((r) => r.s > 0)
        .sort((a, b) => b.s - a.s || b.place.country.serverCount - a.place.country.serverCount);

      // Server short names: « fr1282 », or « fr12 » as a prefix.
      const serverHits: Place[] = [];
      if (/^[a-z]{2}\d+$/.test(q)) {
        for (const s of servers) {
          if (!shortName(s.hostname).startsWith(q)) continue;
          const country = s.countryCode ? countryByCode.get(s.countryCode) : undefined;
          if (!country) continue;
          const city = country.cities.find((c) => c.id === s.cityId);
          serverHits.push({
            key: `server:${s.id}`,
            kind: 'server',
            label: shortName(s.hostname),
            countryCode: country.code,
            country,
            ...(city ? { city } : {}),
            server: s,
          });
          if (serverHits.length >= limit) break;
        }
      }
      return [...serverHits, ...found.map((r) => r.place)].slice(0, limit);
    },
  };
}
