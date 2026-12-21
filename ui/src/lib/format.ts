/* Number formatting for the instrument panel. Everything is locale aware and tabular. */

const UNITS: Record<string, string[]> = {
  fr: ['o', 'ko', 'Mo', 'Go', 'To'],
  en: ['B', 'kB', 'MB', 'GB', 'TB'],
};

function units(locale: string): string[] {
  return UNITS[locale.slice(0, 2)] ?? (UNITS.en as string[]);
}

/** 1 843 200 000 → « 1,8 Go » (decimal units, like Windows' network panels). */
export function formatBytes(bytes: number, locale: string): string {
  const u = units(locale);
  let value = Math.max(0, bytes);
  let i = 0;
  while (value >= 1000 && i < u.length - 1) {
    value /= 1000;
    i++;
  }
  const digits = i === 0 || value >= 100 ? 0 : 1;
  const n = new Intl.NumberFormat(locale, { minimumFractionDigits: digits, maximumFractionDigits: digits }).format(value);
  return `${n}\u202f${u[i]}`;
}

export function formatRate(bytesPerSecond: number, locale: string): string {
  return `${formatBytes(bytesPerSecond, locale)}/s`;
}

/** 2 530 000 ms → « 00:42:10 ». Days roll into hours. */
export function formatDuration(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  return [h, m, s].map((n) => String(n).padStart(2, '0')).join(':');
}

function dms(value: number, pos: string, neg: string): string {
  const abs = Math.abs(value);
  let deg = Math.floor(abs);
  let min = Math.round((abs - deg) * 60);
  if (min === 60) {
    deg += 1;
    min = 0;
  }
  return `${deg}°${String(min).padStart(2, '0')}′${value >= 0 ? pos : neg}`;
}

/** 43.2965, 5.3698 → « 43°18′N 5°22′E ». */
export function formatCoordinates(latitude: number, longitude: number): string {
  return `${dms(latitude, 'N', 'S')}\u2002${dms(longitude, 'E', 'W')}`;
}

export function formatKm(km: number, locale: string): string {
  return `${new Intl.NumberFormat(locale, { maximumFractionDigits: 0 }).format(km)}\u202fkm`;
}

export function formatPercent(value: number, locale: string): string {
  return new Intl.NumberFormat(locale, { style: 'percent', maximumFractionDigits: 0 }).format(value / 100);
}

/** Great-circle distance in km (haversine, mean Earth radius). */
export function distanceKm(lat1: number, lon1: number, lat2: number, lon2: number): number {
  const r = Math.PI / 180;
  const dLat = (lat2 - lat1) * r;
  const dLon = (lon2 - lon1) * r;
  const a = Math.sin(dLat / 2) ** 2 + Math.cos(lat1 * r) * Math.cos(lat2 * r) * Math.sin(dLon / 2) ** 2;
  return 2 * 6371.0088 * Math.asin(Math.min(1, Math.sqrt(a)));
}
