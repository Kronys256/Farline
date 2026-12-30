import { afterEach, describe, expect, it, vi } from 'vitest';
import { createMockBackend } from './mock';
import type { StatusReport } from './types';

afterEach(() => {
  vi.useRealTimers();
});

const opts = { killSwitch: true, dns: { kind: 'nord' } as const };

describe('mock backend', () => {
  it('goes connecting → connected and reports the server', async () => {
    vi.useFakeTimers();
    const backend = createMockBackend({ speed: 1 });
    const states: StatusReport[] = [];
    await backend.subscribe({ onState: (s) => states.push(s), onStats: () => {} });
    const pending = backend.catalog();
    await vi.advanceTimersByTimeAsync(300);
    const catalog = await pending;
    const bordeaux = catalog.countries.flatMap((c) => c.cities).find((c) => c.name === 'Bordeaux');
    expect(bordeaux).toBeDefined();
    const done = backend.connect({ kind: 'city', cityId: bordeaux?.id ?? 0 }, opts);
    await vi.advanceTimersByTimeAsync(1500);
    await done;
    expect(states.map((s) => s.state)).toEqual(['connecting', 'connected']);
    expect(states[1]?.trafficBlocked).toBe(true);
    const server = catalog.servers.find((s) => s.id === states[1]?.server?.id);
    expect(server?.cityId).toBe(bordeaux?.id);
  });

  it('picks the least loaded server and honours the P2P filter', async () => {
    vi.useFakeTimers();
    const backend = createMockBackend({ speed: 0 });
    const p = backend.catalog();
    await vi.advanceTimersByTimeAsync(0);
    const catalog = await p;
    const us = catalog.countries.find((c) => c.code === 'US');
    const done = backend.connect({ kind: 'country', countryId: us?.id ?? 0, p2p: true }, opts);
    await vi.advanceTimersByTimeAsync(0);
    await done;
    const status = backend.status();
    await vi.advanceTimersByTimeAsync(0);
    const id = (await status).server?.id;
    const chosen = catalog.servers.find((s) => s.id === id);
    const best = Math.min(...catalog.servers.filter((s) => s.countryCode === 'US' && s.p2p).map((s) => s.load));
    expect(chosen?.p2p).toBe(true);
    expect(chosen?.load).toBe(best);
  });

  it('rejects obviously wrong tokens', async () => {
    const backend = createMockBackend({ scenario: 'onboarding', speed: 0 });
    await expect(backend.signIn('short', true)).rejects.toMatchObject({ code: 'tokenRejected' });
    await expect(backend.signIn('a'.repeat(20) + ':x', true)).rejects.toMatchObject({ code: 'tokenRejected' });
    await backend.signIn('abcdef0123456789abcdef0123456789', true);
    expect(await backend.account()).toEqual({ signedIn: true, keyKept: true });
    await backend.setKeyKept(false);
    expect(await backend.account()).toEqual({ signedIn: true, keyKept: false });
  });

  it('refuses to connect when the official app is connected', async () => {
    const backend = createMockBackend({ scenario: 'conflict', speed: 0 });
    await expect(backend.connect({ kind: 'quick' }, opts)).rejects.toMatchObject({ code: 'conflictOfficialApp' });
  });

  it('reports a stopped service', async () => {
    const backend = createMockBackend({ scenario: 'service', speed: 0 });
    await expect(backend.status()).rejects.toMatchObject({ code: 'serviceNotRunning' });
  });

  it('uses documentation addresses only', async () => {
    const backend = createMockBackend({ speed: 0 });
    const catalog = await backend.catalog();
    expect(catalog.servers.every((s) => s.station.startsWith('198.51.100.'))).toBe(true);
    expect((await backend.insights()).ip).toBe('203.0.113.7');
  });
});
