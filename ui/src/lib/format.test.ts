import { describe, expect, it } from 'vitest';
import { niceScale } from './chart';
import { parseDnsList } from './dns';
import { distanceKm, formatBytes, formatCoordinates, formatDuration, formatRate } from './format';

const nbsp = (s: string) => s.replace(/[\u00a0\u202f]/g, ' ');

describe('format', () => {
  it('formats sizes with decimal units per locale', () => {
    expect(nbsp(formatBytes(1_843_200_000, 'fr'))).toBe('1,8 Go');
    expect(nbsp(formatBytes(1_843_200_000, 'en'))).toBe('1.8 GB');
    expect(nbsp(formatBytes(512, 'en'))).toBe('512 B');
    expect(nbsp(formatRate(12_400_000, 'fr'))).toBe('12,4 Mo/s');
  });

  it('formats durations as hh:mm:ss', () => {
    expect(formatDuration(2_530_000)).toBe('00:42:10');
    expect(formatDuration(-5)).toBe('00:00:00');
    expect(formatDuration(90_000_000)).toBe('25:00:00');
  });

  it('formats coordinates in degrees and minutes', () => {
    expect(formatCoordinates(43.2965, 5.3698)).toBe('43°18′N\u20025°22′E');
    expect(formatCoordinates(-33.8688, -70.6693)).toBe('33°52′S\u200270°40′W');
  });

  it('measures great-circle distances', () => {
    expect(Math.round(distanceKm(48.8566, 2.3522, 43.2965, 5.3698))).toBe(660);
  });

  it('picks round scale-bar lengths', () => {
    expect(niceScale(10).km).toBe(1000);
    expect(niceScale(2.2).km).toBe(200);
  });
});

describe('custom DNS', () => {
  it('accepts one or two public addresses', () => {
    expect(parseDnsList('9.9.9.9, 149.112.112.112')).toEqual({ ok: true, servers: ['9.9.9.9', '149.112.112.112'] });
    expect(parseDnsList('2620:fe::fe')).toEqual({ ok: true, servers: ['2620:fe::fe'] });
  });

  it('rejects private, local and malformed addresses', () => {
    for (const bad of ['192.168.1.1', '10.0.0.1', '127.0.0.1', '172.20.0.1', '100.64.0.1', 'fe80::1', '1.2.3', 'dns.google']) {
      expect(parseDnsList(bad)).toEqual({ ok: false, invalid: bad });
    }
  });

  it('rejects more than two and empty input', () => {
    expect(parseDnsList('1.1.1.1 8.8.8.8 9.9.9.9')).toEqual({ ok: false, invalid: '9.9.9.9' });
    expect(parseDnsList('  ')).toEqual({ ok: false });
  });
});
