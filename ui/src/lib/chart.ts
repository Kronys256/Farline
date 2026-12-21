/*
 * Geometry of the chart: an Equal Earth projection computed once at a fixed
 * reference size, turned into Path2D objects. The view then only changes the
 * canvas transform, so panning and zooming never re-project anything.
 */
import { geoArea, geoBounds, geoContains, geoEqualEarth, geoGraticule, geoInterpolate, geoPath, type GeoProjection } from 'd3-geo';
import { feature, mesh } from 'topojson-client';
import countries110 from 'world-atlas/countries-110m.json';

export const REF_WIDTH = 1000;

export interface Chart {
  projection: GeoProjection;
  sphere: Path2D;
  graticule: Path2D;
  land: Path2D;
  /** Land borders between countries (not the coastline). */
  borders: Path2D;
  /** Country shapes (110m), to place the country names. */
  shapes: GeoJSON.Feature[];
  /** Reference-space box of the latitudes worth showing at the widest zoom. */
  band: [[number, number], [number, number]];
  project(lon: number, lat: number): [number, number];
}

type Topology = Parameters<typeof feature>[0];
type TopoObject = Parameters<typeof feature>[1];
type CountriesTopology = Topology & { objects: { land: TopoObject; countries: TopoObject } };

export interface Outlines {
  land: Path2D;
  borders: Path2D;
}

/** Land and the borders between countries, from one world-atlas countries file. */
function outlines(topology: CountriesTopology, projection: GeoProjection): Outlines {
  const path = geoPath(projection).digits(2);
  const land = feature(topology, topology.objects.land);
  const borders = mesh(topology, topology.objects.countries as Parameters<typeof mesh>[1], (a, b) => a !== b);
  return { land: new Path2D(path(land) ?? ''), borders: new Path2D(path(borders) ?? '') };
}

export function createChart(): Chart {
  const projection = geoEqualEarth().fitWidth(REF_WIDTH, { type: 'Sphere' }).precision(0.2);
  const path = geoPath(projection).digits(2);
  const sphere = new Path2D(path({ type: 'Sphere' }) ?? '');
  const graticule = new Path2D(path(geoGraticule().step([10, 10])()) ?? '');
  const topology = countries110 as unknown as CountriesTopology;
  const { land, borders } = outlines(topology, projection);
  const collection = feature(topology, topology.objects.countries);
  const shapes = 'features' in collection ? collection.features : [collection];

  // Inhabited band: 58°S to 75°N, across all longitudes.
  const samples: [number, number][] = [];
  for (let lon = -180; lon <= 180; lon += 10) samples.push([lon, -58], [lon, 75]);
  samples.push([-180, 0], [180, 0]);
  const pts = samples.map((p): [number, number] => projection(p) ?? [0, 0]);
  const xs = pts.map((p) => p[0]);
  const ys = pts.map((p) => p[1]);
  const band: Chart['band'] = [
    [Math.min(...xs), Math.min(...ys)],
    [Math.max(...xs), Math.max(...ys)],
  ];

  return {
    projection,
    sphere,
    graticule,
    land,
    borders,
    shapes,
    band,
    project: (lon, lat) => (projection([lon, lat]) ?? [Number.NaN, Number.NaN]) as [number, number],
  };
}

/** The detailed coastline and borders (50m), loaded the first time the user zooms in. */
export async function loadDetailedOutlines(projection: GeoProjection): Promise<Outlines> {
  const { default: topology } = await import('world-atlas/countries-50m.json');
  return outlines(topology as unknown as CountriesTopology, projection);
}

export interface AnchorInput {
  id: number;
  latitude: number;
  longitude: number;
  cities: readonly { latitude: number; longitude: number }[];
}

/**
 * Where to write each country's name, in reference space: the middle of the
 * largest landmass of the shape that holds most of its cities (France's name
 * goes over France, not French Guiana). Countries are matched by geography,
 * not by name: NordVPN's names and the atlas's differ. Without a match (a
 * coastal city off the coarse 110m coast), the country's own point is used.
 */
export interface Anchor {
  x: number;
  y: number;
  /** Width of that landmass in reference units (0 when unknown): small countries get their name once zoomed in. */
  span: number;
}

export function countryAnchors(chart: Chart, countries: readonly AnchorInput[]): Map<number, Anchor> {
  const path = geoPath(chart.projection);
  const boxes = chart.shapes.map((s) => geoBounds(s));
  const inBox = (i: number, lon: number, lat: number) => {
    const [[x0, y0], [x1, y1]] = boxes[i] as [[number, number], [number, number]];
    const lonOk = x0 <= x1 ? lon >= x0 && lon <= x1 : lon >= x0 || lon <= x1;
    return lonOk && lat >= y0 && lat <= y1;
  };
  // First pass: the shape holding most of each country's cities.
  const best = new Map<number, { shape: number; votes: number }>();
  for (const country of countries) {
    const votes = new Map<number, number>();
    const points = country.cities.length ? country.cities : [country];
    for (const p of points) {
      chart.shapes.forEach((shape, i) => {
        if (inBox(i, p.longitude, p.latitude) && geoContains(shape, [p.longitude, p.latitude])) {
          votes.set(i, (votes.get(i) ?? 0) + 1);
        }
      });
    }
    const top = [...votes.entries()].sort((a, b) => b[1] - a[1])[0];
    if (top) best.set(country.id, { shape: top[0], votes: top[1] });
  }
  // A shape belongs to one country only: Monaco's city lies inside France's
  // coarse outline, and must not put "Monaco" over France.
  const owner = new Map<number, { id: number; votes: number }>();
  for (const [id, b] of best) {
    const o = owner.get(b.shape);
    if (!o || b.votes > o.votes) owner.set(b.shape, { id, votes: b.votes });
  }
  const out = new Map<number, Anchor>();
  for (const country of countries) {
    const b = best.get(country.id);
    const shape = b && owner.get(b.shape)?.id === country.id ? chart.shapes[b.shape] : undefined;
    let anchor: [number, number] | undefined;
    let span = 0;
    if (shape?.geometry) {
      const g = shape.geometry;
      const polygons: GeoJSON.Polygon[] =
        g.type === 'MultiPolygon' ? g.coordinates.map((coordinates) => ({ type: 'Polygon', coordinates })) : g.type === 'Polygon' ? [g] : [];
      const largest = polygons.sort((x, y) => geoArea(y) - geoArea(x))[0];
      if (largest) {
        anchor = path.centroid(largest);
        const [[x0], [x1]] = path.bounds(largest);
        span = x1 - x0;
      }
    }
    if (!anchor || !Number.isFinite(anchor[0])) anchor = chart.project(country.longitude, country.latitude);
    if (Number.isFinite(anchor[0]) && Number.isFinite(span)) out.set(country.id, { x: anchor[0], y: anchor[1], span });
  }
  return out;
}

/** Great-circle route between two [lon, lat] points, projected, `steps + 1` points. */
export function routePoints(chart: Chart, from: [number, number], to: [number, number], steps = 64): [number, number][] {
  const interpolate = geoInterpolate(from, to);
  const out: [number, number][] = [];
  for (let i = 0; i <= steps; i++) {
    const [lon, lat] = interpolate(i / steps);
    out.push(chart.project(lon, lat));
  }
  return out;
}

/** A round scale-bar length (km) whose drawn length is close to `targetPx`. */
export function niceScale(kmPerPx: number, targetPx = 96): { km: number; px: number } {
  const candidates = [1, 2, 5, 10, 20, 25, 50, 100, 200, 250, 500, 1000, 2000, 2500, 5000];
  let best = candidates[0] as number;
  for (const c of candidates) {
    if (Math.abs(c / kmPerPx - targetPx) < Math.abs(best / kmPerPx - targetPx)) best = c;
  }
  return { km: best, px: best / kmPerPx };
}
