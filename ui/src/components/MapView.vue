<script setup lang="ts">
/*
 * The chart: Canvas 2D, Equal Earth with coasts and borders, cities as round
 * marks of a fixed size on screen (bigger for the larger hubs), the chosen
 * place as ⊕, and while connecting a great-circle course drawn in dashes from
 * where the user is to the server. Orange (« balise ») only ever means
 * "protected": it appears on the course and the destination once connected.
 */
import { geoDistance } from 'd3-geo';
import { select } from 'd3-selection';
import { zoom as d3zoom, zoomIdentity, type D3ZoomEvent, type ZoomBehavior, type ZoomTransform } from 'd3-zoom';
import { Globe, Minus, Plus } from '@lucide/vue';
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import type { CityEntry, CountryEntry, PlaceKey } from '@/backend';
import { countryAnchors, createChart, loadDetailedOutlines, niceScale, routePoints, type Chart, type Outlines } from '@/lib/chart';
import { formatCoordinates, formatKm } from '@/lib/format';
import { useCatalog } from '@/stores/catalog';
import { useConnection } from '@/stores/connection';
import { useUi } from '@/stores/ui';

const { t, locale } = useI18n();
const catalog = useCatalog();
const connection = useConnection();
const ui = useUi();

const host = ref<HTMLDivElement>();
const canvas = ref<HTMLCanvasElement>();
const hovered = shallowRef<{ city: CityEntry; country: CountryEntry }>();
const pointer = shallowRef<[number, number]>();
const scale = ref({ km: 1000, px: 96 });

const reducedMotion = typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
/** Generous on purpose: the marks are small, the click target is not. */
const HIT_RADIUS = 16;
const DETAIL_ZOOM = 3;

let chart: Chart | undefined;
/** `chart` is not reactive (it holds Path2D objects); this flag is. */
const chartReady = ref(false);
let detailed: Outlines | undefined;
let detailedLoading = false;
let ctx: CanvasRenderingContext2D | null = null;
let width = 0;
let height = 0;
let dpr = 1;
/** Reference space → container pixels at zoom 1. */
let base = { k: 1, x: 0, y: 0 };
let view: ZoomTransform = zoomIdentity;
let behavior: ZoomBehavior<HTMLCanvasElement, unknown> | undefined;
let frame = 0;
let animating = false;
let resizeObserver: ResizeObserver | undefined;
let themeObserver: MutationObserver | undefined;
/** When the current connection attempt started, for the course animation. */
let courseStart = performance.now();

interface Palette {
  paper: string;
  water: string;
  land: string;
  coast: string;
  border: string;
  graticule: string;
  city: string;
  /** Edge of the city marks: the paper, or a darker shade where the fill is faint. */
  cityEdge: string;
  /** Rainbow palette: the stops cities and the course take their colours from. */
  spectrum: string[];
  ink: string;
  ink2: string;
  balise: string;
  carmine: string;
  rule2: string;
}
let colors: Palette | undefined;

function readColors() {
  const s = getComputedStyle(document.documentElement);
  const v = (name: string) => s.getPropertyValue(name).trim();
  colors = {
    paper: v('--paper'),
    water: v('--water'),
    land: v('--land'),
    coast: v('--coast'),
    border: v('--border'),
    graticule: v('--graticule'),
    city: v('--city'),
    cityEdge: v('--city-edge') || v('--paper'),
    spectrum: v('--spectrum').split(/\s+/).filter((c) => c.startsWith('#')),
    ink: v('--ink'),
    ink2: v('--ink-2'),
    balise: v('--balise'),
    carmine: v('--carmine'),
    rule2: v('--rule-2'),
  };
}

/**
 * A city's colour: the palette's, or with the rainbow one of the spectrum's,
 * picked from its id so that neighbours differ and a city keeps its colour.
 */
function cityColor(pal: Palette, city: CityEntry): string {
  const n = pal.spectrum.length;
  return n > 1 ? (pal.spectrum[city.id % n] as string) : pal.city;
}

// ---- Cities in reference space -------------------------------------------------

interface Mark {
  city: CityEntry;
  country: CountryEntry;
  x: number;
  y: number;
}

const marks = computed<Mark[]>(() => {
  const c = catalog.catalog;
  if (!c || !chartReady.value || !chart) return [];
  const out: Mark[] = [];
  for (const country of c.countries) {
    for (const city of country.cities) {
      const [x, y] = chart.project(city.longitude, city.latitude);
      if (Number.isFinite(x)) out.push({ city, country, x, y });
    }
  }
  return out;
});

/** Country names, biggest networks first (they win where names would overlap). */
const countryNames = computed(() => {
  const c = catalog.catalog;
  if (!c || !chartReady.value || !chart) return [];
  const anchors = countryAnchors(chart, c.countries);
  return c.countries
    .flatMap((country) => {
      const a = anchors.get(country.id);
      if (!a) return [];
      const name = catalog.index?.byKey.get(`country:${country.id}`)?.label ?? country.name;
      return [{ name: name.toLocaleUpperCase(), ...a, servers: country.serverCount }];
    })
    .sort((a, b) => b.servers - a.servers);
});

// ---- Transforms ----------------------------------------------------------------

const S = () => view.k * base.k;
const toScreen = (x: number, y: number): [number, number] => [
  view.x + view.k * (base.x + base.k * x),
  view.y + view.k * (base.y + base.k * y),
];
const toRef = (sx: number, sy: number): [number, number] => [
  ((sx - view.x) / view.k - base.x) / base.k,
  ((sy - view.y) / view.k - base.y) / base.k,
];

function fitBase() {
  if (!chart) return;
  const [[x0, y0], [x1, y1]] = chart.band;
  const k = Math.min(width / (x1 - x0), height / (y1 - y0));
  base = { k, x: (width - k * (x1 + x0)) / 2, y: (height - k * (y1 + y0)) / 2 };
}

/** Zoom transform that centres reference point (x, y) at zoom level k. */
function transformAt(x: number, y: number, k: number): ZoomTransform {
  const bx = base.x + base.k * x;
  const by = base.y + base.k * y;
  return zoomIdentity.translate(width / 2 - k * bx, height / 2 - k * by).scale(k);
}

/** Zoom transform that frames a set of reference points with some margin. */
function transformFraming(points: [number, number][], maxK = 7): ZoomTransform {
  const xs = points.map((p) => base.x + base.k * p[0]);
  const ys = points.map((p) => base.y + base.k * p[1]);
  const [minX, maxX, minY, maxY] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  const k = Math.min(maxK, 0.6 * Math.min(width / Math.max(1, maxX - minX), height / Math.max(1, maxY - minY)));
  const cx = (minX + maxX) / 2;
  const cy = (minY + maxY) / 2;
  return zoomIdentity.translate(width / 2 - k * cx, height / 2 - k * cy).scale(Math.max(1, k));
}

/** `zoom.transform` skips the translate extent (only gestures apply it): clamp by hand. */
function clamp(t: ZoomTransform): ZoomTransform {
  if (!behavior) return t;
  return behavior.constrain()(
    t,
    [
      [0, 0],
      [width, height],
    ],
    behavior.translateExtent(),
  );
}

let flight = 0;
function flyTo(wanted: ZoomTransform) {
  if (!behavior || !canvas.value) return;
  const target = clamp(wanted);
  const sel = select(canvas.value);
  const b = behavior;
  if (reducedMotion) {
    sel.call(b.transform, target);
    return;
  }
  const from = view;
  const id = ++flight;
  const start = performance.now();
  const duration = 520;
  const step = (now: number) => {
    if (id !== flight) return;
    const p = Math.min(1, (now - start) / duration);
    const e = 1 - (1 - p) ** 3;
    const k = Math.exp(Math.log(from.k) + (Math.log(target.k) - Math.log(from.k)) * e);
    // Interpolate the reference point at the centre, not the raw translation.
    const c0 = [(width / 2 - from.x) / from.k, (height / 2 - from.y) / from.k];
    const c1 = [(width / 2 - target.x) / target.k, (height / 2 - target.y) / target.k];
    const cx = (c0[0] as number) + ((c1[0] as number) - (c0[0] as number)) * e;
    const cy = (c0[1] as number) + ((c1[1] as number) - (c0[1] as number)) * e;
    sel.call(b.transform, zoomIdentity.translate(width / 2 - k * cx, height / 2 - k * cy).scale(k));
    if (p < 1) requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}

// ---- Drawing -------------------------------------------------------------------

function request() {
  if (!frame) frame = requestAnimationFrame(draw);
}

/** Radius on screen of a city mark: the same at every zoom, a bit larger for hubs. */
function markRadius(city: CityEntry): number {
  if (city.serverCount >= 100) return 5.5;
  if (city.serverCount >= 20) return 4.5;
  return 3.5;
}

function cross(c: CanvasRenderingContext2D, x: number, y: number, r: number) {
  c.moveTo(x - r, y);
  c.lineTo(x + r, y);
  c.moveTo(x, y - r);
  c.lineTo(x, y + r);
}

/** The interface font, for the labels drawn on the chart. */
const UI_FONT = `'Segoe UI Variable Text', 'Segoe UI', system-ui, sans-serif`;

function label(c: CanvasRenderingContext2D, text: string, x: number, y: number, color: string, size = 12, weight = 500) {
  if (!colors) return;
  c.font = `${weight} ${size}px ${UI_FONT}`;
  c.lineJoin = 'round';
  c.lineWidth = 3.5;
  c.strokeStyle = colors.paper;
  c.strokeText(text, x, y);
  c.fillStyle = color;
  c.fillText(text, x, y);
}

/** Destination marker ⊕: a ring with a cross through it. */
function target(c: CanvasRenderingContext2D, x: number, y: number, color: string, filled: boolean) {
  c.beginPath();
  c.arc(x, y, 8, 0, Math.PI * 2);
  if (filled && colors) {
    c.fillStyle = colors.paper;
    c.fill();
  }
  c.lineWidth = 2.2;
  c.strokeStyle = color;
  c.stroke();
  c.beginPath();
  cross(c, x, y, 13);
  c.lineWidth = 1.8;
  c.stroke();
}

function placeCoords(): { lon: number; lat: number; name: string } | undefined {
  const dest = connection.destination;
  if (connection.isActive || connection.state === 'error' || connection.state === 'disconnecting') {
    const city = dest?.place?.city;
    if (city) return { lon: city.longitude, lat: city.latitude, name: city.name };
  }
  const p = catalog.place(ui.selected);
  if (!p) return undefined;
  if (p.city) return { lon: p.city.longitude, lat: p.city.latitude, name: p.city.name };
  return { lon: p.country.longitude, lat: p.country.latitude, name: p.label };
}

function draw(now: number) {
  frame = 0;
  const c = ctx;
  if (!c || !chart || !colors || width === 0) return;
  const pal = colors;
  const k = S();

  c.setTransform(dpr, 0, 0, dpr, 0, 0);
  c.fillStyle = pal.paper;
  c.fillRect(0, 0, width, height);

  // Reference-space layers.
  c.setTransform(dpr * k, 0, 0, dpr * k, dpr * (view.x + view.k * base.x), dpr * (view.y + view.k * base.y));
  c.fillStyle = pal.water;
  c.fill(chart.sphere);
  c.lineWidth = 0.7 / k;
  c.strokeStyle = pal.graticule;
  c.stroke(chart.graticule);
  const outlines = view.k >= DETAIL_ZOOM && detailed ? detailed : chart;
  const land = outlines.land;
  c.fillStyle = pal.land;
  c.fill(land);
  c.lineWidth = 0.7 / k;
  c.strokeStyle = pal.border;
  c.stroke(outlines.borders);
  c.lineWidth = 0.9 / k;
  c.lineJoin = 'round';
  c.strokeStyle = pal.coast;
  c.stroke(land);
  c.lineWidth = 1 / k;
  c.strokeStyle = pal.rule2;
  c.stroke(chart.sphere);

  // Screen-space layers.
  c.setTransform(dpr, 0, 0, dpr, 0, 0);

  const p2p = connection.p2pOnly;
  const visible: { m: Mark; sx: number; sy: number }[] = [];
  const dimmed: { m: Mark; sx: number; sy: number }[] = [];
  for (const m of marks.value) {
    const [sx, sy] = toScreen(m.x, m.y);
    if (sx < -10 || sy < -10 || sx > width + 10 || sy > height + 10) continue;
    (p2p && !m.city.hasP2p ? dimmed : visible).push({ m, sx, sy });
  }
  // Country names, under everything else: spaced capitals as on a chart. A
  // name shows once its country is wide enough on screen to hold it, and never
  // over a city mark (it moves up or down a little, or waits for more zoom).
  type Box = [number, number, number, number];
  const hits = (a: Box, list: Box[]) => list.some((b) => a[0] < b[2] && a[2] > b[0] && a[1] < b[3] && a[3] > b[1]);
  const markBoxes: Box[] = [...visible, ...dimmed].map(({ m, sx, sy }) => {
    const r = markRadius(m.city) + 2;
    return [sx - r, sy - r, sx + r, sy + r];
  });
  const taken: Box[] = [];
  c.font = `600 9.5px ${UI_FONT}`;
  c.letterSpacing = '1.2px';
  c.textAlign = 'center';
  c.lineJoin = 'round';
  c.globalAlpha = 0.75;
  for (const n of countryNames.value) {
    const [sx, sy] = toScreen(n.x, n.y);
    if (sx < -100 || sy < -20 || sx > width + 100 || sy > height + 20) continue;
    const w = c.measureText(n.name).width;
    if (n.span * k < w * 1.1) continue;
    for (const dy of [0, -11, 11, -20, 20]) {
      const box: Box = [sx - w / 2 - 3, sy + dy - 8, sx + w / 2 + 3, sy + dy + 3];
      if (hits(box, markBoxes) || hits(box, taken)) continue;
      taken.push(box);
      c.lineWidth = 3;
      c.strokeStyle = pal.land;
      c.strokeText(n.name, sx, sy + dy);
      c.fillStyle = pal.ink2;
      c.fillText(n.name, sx, sy + dy);
      break;
    }
  }
  c.globalAlpha = 1;
  c.letterSpacing = '0px';
  c.textAlign = 'start';

  // Small hubs first, so the larger marks stay on top where they overlap.
  const bySize = (a: { m: Mark }, b: { m: Mark }) => a.m.city.serverCount - b.m.city.serverCount;
  c.lineWidth = 1.5;
  c.strokeStyle = pal.cityEdge;
  c.globalAlpha = 0.3;
  for (const { m, sx, sy } of dimmed) {
    c.beginPath();
    c.arc(sx, sy, markRadius(m.city), 0, Math.PI * 2);
    c.fillStyle = cityColor(pal, m.city);
    c.fill();
  }
  c.globalAlpha = 1;
  for (const { m, sx, sy } of [...visible].sort(bySize)) {
    c.beginPath();
    c.arc(sx, sy, markRadius(m.city), 0, Math.PI * 2);
    c.fillStyle = cityColor(pal, m.city);
    c.fill();
    c.stroke();
  }

  const state = connection.state;
  const place = placeCoords();
  const home = connection.home;
  const placeScreen = place ? toScreen(...chart.project(place.lon, place.lat)) : undefined;

  // City names once zoomed in, biggest first, without overlaps; the chosen
  // place keeps its own label and the space around its marker.
  if (view.k >= 2.5) {
    if (place && placeScreen) {
      c.font = `600 14px ${UI_FONT}`;
      const [px, py] = placeScreen;
      taken.push([px - 16, py - 28, px + 18 + c.measureText(place.name).width, py + 16]);
    }
    if (home) {
      const [hx, hy] = toScreen(...chart.project(home.longitude, home.latitude));
      taken.push([hx - 6, hy - 6, hx + 6, hy + 6]);
    }
    c.font = `500 12px ${UI_FONT}`;
    const sorted = [...visible].sort((a, b) => b.m.city.serverCount - a.m.city.serverCount);
    for (const { m, sx, sy } of sorted) {
      if (place && m.city.name === place.name) continue;
      const w = c.measureText(m.city.name).width;
      const r = markRadius(m.city);
      const box: [number, number, number, number] = [sx + r + 2, sy - 14, sx + r + 6 + w, sy + 2];
      if (taken.some((b) => box[0] < b[2] && box[2] > b[0] && box[1] < b[3] && box[3] > b[1])) continue;
      taken.push(box);
      label(c, m.city.name, sx + r + 4, sy - 4, pal.ink2);
    }
  }

  // Course and destination.
  let keepAnimating = false;
  if (home) {
    const [hx, hy] = toScreen(...chart.project(home.longitude, home.latitude));
    c.beginPath();
    c.arc(hx, hy, 4, 0, Math.PI * 2);
    c.fillStyle = pal.ink;
    c.fill();
  }

  const onCourse = state === 'connecting' || state === 'reconnecting' || state === 'connected' || state === 'error';
  if (place && home && onCourse) {
    const pts = routePoints(chart, [home.longitude, home.latitude], [place.lon, place.lat]).map((p) => toScreen(p[0], p[1]));
    let fraction = 1;
    if (state === 'connecting' && !reducedMotion) {
      // Drawn out to the destination, then the dashes keep moving until the
      // handshake turns the course solid orange.
      const p = Math.min(1, (now - courseStart) / 1000);
      fraction = 1 - (1 - p) ** 2;
      keepAnimating = true;
    }
    const last = Math.max(1, Math.round(fraction * (pts.length - 1)));
    c.beginPath();
    pts.slice(0, last + 1).forEach(([x, y], i) => (i ? c.lineTo(x, y) : c.moveTo(x, y)));
    c.lineCap = 'round';
    if (state === 'connected') {
      c.setLineDash([]);
      c.strokeStyle = pal.balise;
      const [first, end] = [pts[0], pts[last]];
      if (pal.spectrum.length > 1 && first && end) {
        const gradient = c.createLinearGradient(first[0], first[1], end[0], end[1]);
        pal.spectrum.forEach((stop, i) => gradient.addColorStop(i / (pal.spectrum.length - 1), stop));
        c.strokeStyle = gradient;
      }
      c.lineWidth = 2.4;
    } else {
      c.setLineDash([6, 6]);
      c.lineDashOffset = reducedMotion ? 0 : -now / 40;
      c.strokeStyle = state === 'error' ? pal.carmine : pal.ink;
      c.lineWidth = 1.8;
      if (state !== 'error') keepAnimating = true;
    }
    c.stroke();
    c.setLineDash([]);
  }

  if (place && placeScreen) {
    const [px, py] = placeScreen;
    const color = state === 'connected' ? pal.balise : state === 'error' ? pal.carmine : pal.ink;
    target(c, px, py, color, true);
    label(c, place.name, px + 14, py - 12, pal.ink, 14, 600);
  }

  if (hovered.value) {
    const m = marks.value.find((x) => x.city.id === hovered.value?.city.id);
    if (m) {
      const [sx, sy] = toScreen(m.x, m.y);
      const r = markRadius(m.city);
      c.beginPath();
      c.arc(sx, sy, r, 0, Math.PI * 2);
      c.fillStyle = pal.ink;
      c.fill();
      c.beginPath();
      c.arc(sx, sy, r + 4, 0, Math.PI * 2);
      c.lineWidth = 1.5;
      c.strokeStyle = pal.ink;
      c.stroke();
      label(c, m.city.name, sx + r + 7, sy + r + 12, pal.ink, 13, 600);
    }
  }

  animating = keepAnimating;
  if (animating) request();
}

// ---- Scale bar -----------------------------------------------------------------

function updateScale() {
  if (!chart || width === 0) return;
  const cx = width / 2;
  const cy = height / 2;
  const a = chart.projection.invert?.(toRef(cx - 50, cy));
  const b = chart.projection.invert?.(toRef(cx + 50, cy));
  if (!a || !b) return;
  const km = geoDistance(a, b) * 6371;
  if (!Number.isFinite(km) || km === 0) return;
  scale.value = niceScale(km / 100);
}

const coordinates = computed(() => {
  if (hovered.value) return formatCoordinates(hovered.value.city.latitude, hovered.value.city.longitude);
  const pt = pointer.value;
  if (pt && chart?.projection.invert) {
    const ll = chart.projection.invert(toRef(pt[0], pt[1]));
    if (ll && Math.abs(ll[1]) <= 90) return formatCoordinates(ll[1], ll[0]);
  }
  const place = placeCoords();
  return place ? formatCoordinates(place.lat, place.lon) : '';
});

// ---- Interaction ---------------------------------------------------------------

function hit(sx: number, sy: number): Mark | undefined {
  let best: Mark | undefined;
  let bestD = HIT_RADIUS * HIT_RADIUS;
  for (const m of marks.value) {
    if (connection.p2pOnly && !m.city.hasP2p) continue;
    const [x, y] = toScreen(m.x, m.y);
    const d = (x - sx) ** 2 + (y - sy) ** 2;
    if (d < bestD) {
      bestD = d;
      best = m;
    }
  }
  return best;
}

function onPointerMove(e: PointerEvent) {
  const rect = canvas.value?.getBoundingClientRect();
  if (!rect) return;
  const sx = e.clientX - rect.left;
  const sy = e.clientY - rect.top;
  pointer.value = [sx, sy];
  const m = hit(sx, sy);
  if (m?.city.id !== hovered.value?.city.id) {
    hovered.value = m ? { city: m.city, country: m.country } : undefined;
    request();
  }
  if (canvas.value) canvas.value.style.cursor = m ? 'pointer' : 'grab';
}

function onPointerLeave() {
  pointer.value = undefined;
  if (hovered.value) {
    hovered.value = undefined;
    request();
  }
}

let downAt: [number, number] | undefined;
function onPointerDown(e: PointerEvent) {
  downAt = [e.clientX, e.clientY];
}
function cityAt(e: MouseEvent): Mark | undefined {
  const rect = canvas.value?.getBoundingClientRect();
  return rect ? hit(e.clientX - rect.left, e.clientY - rect.top) : undefined;
}

function onClick(e: MouseEvent) {
  // Ignore the click that ends a drag.
  if (downAt && Math.hypot(e.clientX - downAt[0], e.clientY - downAt[1]) > 4) return;
  const m = cityAt(e);
  if (m) ui.select(`city:${m.city.id}`, false);
}

/**
 * Double click on a city: connect there when disconnected, or move there when
 * connected (like « Passer par »). Nothing while a change is under way, the
 * service is unreachable or the official app holds the connection.
 */
function onDoubleClick(e: MouseEvent) {
  const m = cityAt(e);
  if (!m || connection.busy || connection.serviceError) return;
  const state = connection.state;
  if (state === 'connected') {
    if (m.city.id === connection.destination?.place?.city?.id) return;
  } else if (state !== 'disconnected' || connection.report.conflict) {
    return;
  }
  const key: PlaceKey = `city:${m.city.id}`;
  ui.select(key, false);
  void connection.connect(key);
}

function zoomBy(factor: number) {
  if (!behavior || !canvas.value) return;
  const target = transformAt(...toRef(width / 2, height / 2), Math.min(40, Math.max(1, view.k * factor)));
  flyTo(target);
}

function resetView() {
  flyTo(zoomIdentity);
}

function frameCurrent() {
  if (!chart || width === 0) return;
  const place = placeCoords();
  const home = connection.home;
  if (place && home && connection.state !== 'disconnected') {
    flyTo(transformFraming([chart.project(home.longitude, home.latitude), chart.project(place.lon, place.lat)]));
  } else if (place) {
    const p = catalog.place(ui.selected);
    flyTo(transformAt(...chart.project(place.lon, place.lat), p?.kind === 'country' ? 3 : 5));
  } else if (home) {
    flyTo(transformAt(...chart.project(home.longitude, home.latitude), 4));
  }
}

// ---- Lifecycle -----------------------------------------------------------------

function resize() {
  const el = host.value;
  const cv = canvas.value;
  if (!el || !cv) return;
  const firstLayout = width === 0;
  // Keep the same point in the middle and the same scale across resizes.
  const keep = firstLayout ? undefined : { centre: toRef(width / 2, height / 2), scale: S() };
  width = el.clientWidth;
  height = el.clientHeight;
  dpr = window.devicePixelRatio || 1;
  cv.width = Math.round(width * dpr);
  cv.height = Math.round(height * dpr);
  cv.style.width = `${width}px`;
  cv.style.height = `${height}px`;
  fitBase();
  if (chart) {
    // Panning stops at the inhabited band: never past the poles' empty paper.
    const [[x0, y0], [x1, y1]] = chart.band;
    behavior?.extent([
      [0, 0],
      [width, height],
    ]).translateExtent([
      [base.x + base.k * x0, base.y + base.k * y0],
      [base.x + base.k * x1, base.y + base.k * y1],
    ]);
  }
  if (keep && behavior && cv && width > 0) {
    const k = Math.min(40, Math.max(1, keep.scale / base.k));
    select(cv).call(behavior.transform, clamp(transformAt(keep.centre[0], keep.centre[1], k)));
  }
  updateScale();
  if (firstLayout && width > 0) frameCurrent();
  request();
}

onMounted(async () => {
  chart = createChart();
  chartReady.value = true;
  readColors();
  ctx = canvas.value?.getContext('2d') ?? null;
  if (canvas.value) {
    behavior = d3zoom<HTMLCanvasElement, unknown>()
      .scaleExtent([1, 40])
      // d3's own rule, plus: a double click on a city is ours (see onDoubleClick).
      .filter((e: MouseEvent | WheelEvent) => {
        if ((e.ctrlKey && e.type !== 'wheel') || e.button) return false;
        return e.type !== 'dblclick' || !cityAt(e);
      })
      .on('zoom', (e: D3ZoomEvent<HTMLCanvasElement, unknown>) => {
        view = e.transform;
        if (view.k >= DETAIL_ZOOM && !detailed && !detailedLoading && chart) {
          detailedLoading = true;
          void loadDetailedOutlines(chart.projection).then((o) => {
            detailed = o;
            request();
          });
        }
        updateScale();
        request();
      });
    select(canvas.value).call(behavior);
  }
  resizeObserver = new ResizeObserver(resize);
  if (host.value) resizeObserver.observe(host.value);
  themeObserver = new MutationObserver(() => {
    readColors();
    request();
  });
  themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme', 'data-palette'] });
  resize();
  await document.fonts?.ready;
  request();
});

onBeforeUnmount(() => {
  resizeObserver?.disconnect();
  themeObserver?.disconnect();
  if (frame) cancelAnimationFrame(frame);
});

watch(marks, request);
// A new interface language renames the countries.
watch(countryNames, request);
watch(() => connection.p2pOnly, request);
watch(() => ui.focusRequest, frameCurrent);
watch(
  () => connection.state,
  (state, previous) => {
    if (state === 'connecting' && previous !== 'connecting') courseStart = performance.now();
    if (state === 'connecting' || (state === 'connected' && previous !== 'connecting')) frameCurrent();
    request();
  },
);
watch(() => connection.home, (home, before) => {
  if (home && !before && connection.state === 'disconnected' && !ui.selected) frameCurrent();
  request();
});
watch(() => [ui.selected, connection.destination?.place?.key], request);
// The state can arrive before the catalog: frame the course once the destination is known.
watch(
  () => connection.destination?.place?.key,
  (key, before) => {
    if (key && !before) frameCurrent();
  },
);

const ariaLabel = computed(() => {
  const place = placeCoords();
  return place ? `${t('map.label')} — ${place.name}` : t('map.label');
});
</script>

<template>
  <div ref="host" class="map">
    <canvas
      ref="canvas"
      role="img"
      :aria-label="ariaLabel"
      @pointermove="onPointerMove"
      @pointerleave="onPointerLeave"
      @pointerdown="onPointerDown"
      @click="onClick"
    @dblclick="onDoubleClick"
    />

    <div class="controls" role="group" :aria-label="t('map.label')">
      <button class="btn btn-icon control" type="button" :title="t('map.zoomIn')" :aria-label="t('map.zoomIn')" @click="zoomBy(2)">
        <Plus :size="16" />
      </button>
      <button class="btn btn-icon control" type="button" :title="t('map.zoomOut')" :aria-label="t('map.zoomOut')" @click="zoomBy(0.5)">
        <Minus :size="16" />
      </button>
      <button class="btn btn-icon control" type="button" :title="t('map.reset')" :aria-label="t('map.reset')" @click="resetView">
        <Globe :size="16" />
      </button>
    </div>

    <div class="legend num" aria-hidden="true">
      <span class="scale">
        <svg :width="scale.px + 2" height="10">
          <path :d="`M1 1v8M${scale.px / 2 + 1} 4v5M${scale.px + 1} 1v8M1 9H${scale.px + 1}`" />
        </svg>
        {{ formatKm(scale.km, locale) }}
      </span>
      <span v-if="coordinates">{{ coordinates }}</span>
    </div>
  </div>
</template>

<style scoped>
.map {
  position: relative;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: var(--paper);
}

canvas {
  display: block;
  touch-action: none;
  cursor: grab;
}

canvas:active {
  cursor: grabbing;
}

.controls {
  position: absolute;
  top: var(--space-3);
  right: var(--space-3);
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 3px;
  border: 1px solid var(--rule);
  border-radius: var(--radius-md);
  background: var(--panel);
  box-shadow: var(--shadow-sm);
}

.control {
  border-color: transparent;
  background: transparent;
}

.control:hover:not(:disabled) {
  border-color: transparent;
  background: var(--accent-soft);
}

.legend {
  position: absolute;
  left: var(--space-3);
  bottom: var(--space-3);
  display: flex;
  align-items: center;
  gap: var(--space-4);
  padding: var(--space-1) var(--space-2);
  border: 1px solid var(--rule);
  border-radius: var(--radius-sm);
  background: color-mix(in srgb, var(--panel) 90%, transparent);
  font-size: var(--text-xs);
  color: var(--ink);
  pointer-events: none;
}

.scale {
  display: inline-flex;
  align-items: center;
  gap: var(--space-2);
}

.scale path {
  fill: none;
  stroke: var(--ink);
  stroke-width: 1;
}
</style>
