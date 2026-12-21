/*
 * Mock catalog built from the sanitized API fixture (tests/fixtures/api/countries.json).
 * Servers are synthesized per city with a seeded generator, so every run and
 * every screenshot shows the same numbers. Addresses come from the
 * documentation ranges (RFC 5737); public keys are obviously fake.
 */
import rawCountries from '../../../tests/fixtures/api/countries.json';
import type { Catalog, CityEntry, CountryEntry, IpInsights, Server } from './types';

interface RawCity {
  id: number;
  name: string;
  latitude: number;
  longitude: number;
  serverCount: number;
}

interface RawCountry {
  id: number;
  code: string;
  name: string;
  cities: RawCity[];
}

/** Small deterministic PRNG (mulberry32). */
export function seeded(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const MAX_SERVERS_PER_CITY = 12;

function fakeKey(n: number): string {
  // 43 base64 characters + '=' like a real key, but visibly made up.
  return `MOCK${n.toString(36).padStart(8, '0')}`.padEnd(43, 'A') + '=';
}

export function buildMockCatalog(): Catalog {
  const rand = seeded(1282);
  const countries: CountryEntry[] = [];
  const servers: Server[] = [];
  let serverId = 900_000;

  for (const raw of rawCountries as RawCountry[]) {
    const cities: CityEntry[] = [];
    // A handful of countries are virtual locations in the real catalog.
    const virtual = rand() < 0.08;
    let number = 100 + Math.floor(rand() * 1200);

    for (const city of raw.cities) {
      const count = Math.max(1, Math.min(city.serverCount, MAX_SERVERS_PER_CITY));
      const hasP2p = rand() < 0.75;
      const loads: number[] = [];
      for (let i = 0; i < count; i++) {
        number += 1 + Math.floor(rand() * 3);
        const load = Math.round(4 + rand() * rand() * 90);
        loads.push(load);
        serverId += 1;
        const code = raw.code.toLowerCase();
        servers.push({
          id: serverId,
          hostname: `${code}${number}.nordvpn.com`,
          name: `${raw.name} #${number}`,
          station: `198.51.100.${serverId % 254 + 1}`,
          load,
          online: true,
          countryCode: raw.code,
          cityId: city.id,
          cityName: city.name,
          publicKey: fakeKey(serverId),
          p2p: hasP2p && rand() < 0.8,
          virtualLocation: virtual,
          version: rand() < 0.75 ? '2.1.0' : '2.0.0',
        });
      }
      cities.push({
        id: city.id,
        name: city.name,
        latitude: city.latitude,
        longitude: city.longitude,
        serverCount: count,
        averageLoad: Math.round(loads.reduce((a, b) => a + b, 0) / loads.length),
        hasP2p,
        virtualLocation: virtual,
      });
    }

    if (cities.length === 0) continue;
    const total = cities.reduce((a, c) => a + c.serverCount, 0);
    countries.push({
      id: raw.id,
      code: raw.code,
      name: raw.name,
      latitude: cities.reduce((a, c) => a + c.latitude * c.serverCount, 0) / total,
      longitude: cities.reduce((a, c) => a + c.longitude * c.serverCount, 0) / total,
      cities: cities.sort((a, b) => a.name.localeCompare(b.name)),
      serverCount: total,
    });
  }

  countries.sort((a, b) => a.name.localeCompare(b.name));
  return { countries, servers };
}

/** Before connecting: the fixture's home address (Lyon, documentation range). */
export const homeInsights: IpInsights = {
  ip: '203.0.113.7',
  country: 'France',
  countryCode: 'FR',
  city: 'Lyon',
  isp: 'Example ISP',
  protected: false,
  latitude: 45.75,
  longitude: 4.85,
};
