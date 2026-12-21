/*
 * Geometry of the chart: an Equal Earth projection computed once at a fixed
 * reference size, turned into Path2D objects. The view then only changes the
 * canvas transform, so panning and zooming never re-project anything.
 */
import { geoEqualEarth, geoGraticule, geoInterpolate, geoPath, type GeoProjection } from 'd3-geo';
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
  const { land, borders } = outlines(countries110 as unknown as CountriesTopology, projection);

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
    band,
    project: (lon, lat) => (projection([lon, lat]) ?? [Number.NaN, Number.NaN]) as [number, number],
  };
}

/** The detailed coastline and borders (50m), loaded the first time the user zooms in. */
export async function loadDetailedOutlines(projection: GeoProjection): Promise<Outlines> {
  const { default: topology } = await import('world-atlas/countries-50m.json');
  return outlines(topology as unknown as CountriesTopology, projection);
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
