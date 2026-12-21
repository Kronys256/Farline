import { describe, expect, it } from 'vitest';
import type { Catalog, CityEntry, Server } from '@/backend';
import { withoutVirtual } from './virtual';

const city = (id: number, virtualLocation = false): CityEntry => ({
  id,
  name: `City ${id}`,
  latitude: 0,
  longitude: 0,
  serverCount: 0,
  hasP2p: false,
  virtualLocation,
});

const server = (id: number, cityId: number, virtualLocation = false): Server => ({
  id,
  hostname: `xx${id}.nordvpn.com`,
  name: `Server ${id}`,
  station: '1.2.3.4',
  load: 10,
  online: true,
  cityId,
  publicKey: 'k',
  p2p: false,
  virtualLocation,
});

describe('withoutVirtual', () => {
  const catalog: Catalog = {
    countries: [
      { id: 1, code: 'FR', name: 'France', latitude: 0, longitude: 0, serverCount: 3, cities: [city(10), city(11)] },
      { id: 2, code: 'BS', name: 'Bahamas', latitude: 0, longitude: 0, serverCount: 1, cities: [city(20, true)] },
    ],
    servers: [server(1, 10), server(2, 10, true), server(3, 11), server(4, 20, true)],
  };

  it('drops virtual servers, then empty cities and countries', () => {
    const out = withoutVirtual(catalog);
    expect(out.servers.map((s) => s.id)).toEqual([1, 3]);
    expect(out.countries.map((c) => c.code)).toEqual(['FR']);
    expect(out.countries[0]?.cities.map((c) => c.serverCount)).toEqual([1, 1]);
    expect(out.countries[0]?.serverCount).toBe(2);
  });
});
