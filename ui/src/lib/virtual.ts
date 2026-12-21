import type { Catalog } from '@/backend';

/**
 * The catalog without servers in a virtual location (a server elsewhere that
 * shows an address from the country it is listed in). Cities and countries
 * left with no server disappear; counts follow.
 */
export function withoutVirtual(catalog: Catalog): Catalog {
  const servers = catalog.servers.filter((s) => !s.virtualLocation);
  const perCity = new Map<number, number>();
  for (const s of servers) {
    if (s.cityId != null) perCity.set(s.cityId, (perCity.get(s.cityId) ?? 0) + 1);
  }
  const countries = catalog.countries.flatMap((country) => {
    const cities = country.cities
      .filter((c) => !c.virtualLocation && (perCity.get(c.id) ?? 0) > 0)
      .map((c) => ({ ...c, serverCount: perCity.get(c.id) ?? 0 }));
    if (!cities.length) return [];
    const serverCount = cities.reduce((n, c) => n + c.serverCount, 0);
    return [{ ...country, cities, serverCount }];
  });
  return { countries, servers };
}
