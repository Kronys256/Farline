/*
 * Browser mock of the backend: a small state machine with realistic delays.
 * Pick a starting point with `?scenario=` (see `Scenario`). Nothing leaves the page.
 */
import { buildMockCatalog, homeInsights } from './mockData';
import {
  defaultSettings,
  type AppError,
  type Backend,
  type Catalog,
  type ConnectOptions,
  type ErrorCode,
  type IpInsights,
  type Server,
  type Settings,
  type Shortcuts,
  type StatusReport,
  type Subscription,
  type Target,
  type TunnelStats,
} from './types';

import type { Scenario } from './scenarios';
import { platform } from '@/lib/platform';

export interface MockOptions {
  scenario?: Scenario;
  /** The user copies a token after opening the token page (`?copy`). */
  copiesToken?: boolean;
  /** A newer version to offer (`?update=1.1.0`). */
  update?: string;
  /** The version whose changes were last seen (`?seen=0.9.0`): shows "What's new". */
  lastSeen?: string;
  /** Multiplies every delay; 0 makes the mock synchronous-ish (tests). */
  speed?: number;
  now?: () => number;
}

const TOKEN_PATTERN = /^[\x21-\x7e]{16,512}$/;

function fail(code: ErrorCode, message: string): AppError {
  return { code, message };
}

export function createMockBackend(options: MockOptions = {}): Backend {
  const scenario = options.scenario ?? 'disconnected';
  const speed = options.speed ?? 1;
  const mockUpdate = options.update;
  const now = options.now ?? (() => Date.now());
  const wait = (ms: number) => new Promise<void>((r) => setTimeout(r, ms * speed));

  let catalog: Catalog | undefined;
  const getCatalog = () => (catalog ??= buildMockCatalog());

  let signedIn = scenario !== 'onboarding';
  let keyKept = false;
  let tokenWatch = 0;
  let settings: Settings = defaultSettings();
  const shortcuts: Shortcuts = { desktop: true, startMenu: platform === 'windows' ? true : null };
  // As if a previous session had seen the user unprotected in Lyon.
  if (scenario !== 'onboarding') settings.lastHome = { latitude: 45.8, longitude: 4.9 };
  settings.lastSeenVersion = options.lastSeen ?? __VERSION__;
  let report: StatusReport = { state: 'disconnected', sinceUnixMs: now(), trafficBlocked: false };
  let current: Server | undefined;
  let rx = 0;
  let tx = 0;
  let handshake: number | undefined;
  let statsTimer: ReturnType<typeof setInterval> | undefined;
  let generation = 0;
  const listeners = new Set<Subscription>();

  const emit = (next: Partial<StatusReport> & Pick<StatusReport, 'state'>) => {
    report = { trafficBlocked: false, conflict: null, error: null, server: null, ...next, sinceUnixMs: now() };
    for (const l of listeners) l.onState(report);
  };

  const info = (s: Server) => ({ id: s.id, hostname: s.hostname, endpoint: s.station });

  const startStats = () => {
    stopStats();
    let t = 0;
    statsTimer = setInterval(() => {
      t += 1;
      // A slow wave so the rates look alive without being noisy.
      rx += Math.round(900_000 + 600_000 * Math.sin(t / 3) + 200_000 * Math.sin(t * 1.7));
      tx += Math.round(60_000 + 30_000 * Math.sin(t / 2));
      if (t % 120 === 0) handshake = now();
      const stats: TunnelStats = { rxBytes: rx, txBytes: tx, lastHandshakeUnixMs: handshake ?? null, atUnixMs: now() };
      for (const l of listeners) l.onStats(stats);
    }, 1000);
  };
  const stopStats = () => {
    if (statsTimer !== undefined) clearInterval(statsTimer);
    statsTimer = undefined;
  };

  const pick = (target: Target): Server | undefined => {
    const { servers, countries } = getCatalog();
    const p2p = 'p2p' in target && target.p2p === true;
    let pool: Server[];
    switch (target.kind) {
      case 'server':
        pool = servers.filter((s) => s.id === target.serverId);
        break;
      case 'city':
        pool = servers.filter((s) => s.cityId === target.cityId);
        break;
      case 'country': {
        const code = countries.find((c) => c.id === target.countryId)?.code;
        pool = servers.filter((s) => s.countryCode === code);
        break;
      }
      case 'quick':
        pool = servers.filter((s) => s.countryCode === homeInsights.countryCode);
        break;
    }
    if (p2p) pool = pool.filter((s) => s.p2p);
    return [...pool].sort((a, b) => a.load - b.load)[0];
  };

  const findServer = (city: string) =>
    getCatalog()
      .servers.filter((s) => s.cityName === city)
      .sort((a, b) => a.load - b.load)[0];

  // Scenario starting points.
  switch (scenario) {
    case 'connected': {
      current = findServer('Marseille');
      rx = 1_843_200_000;
      tx = 96_400_000;
      handshake = now() - 42_000;
      report = { state: 'connected', server: current && info(current), sinceUnixMs: now() - 2_530_000, trafficBlocked: true };
      const country = (code: string) => `country:${getCatalog().countries.find((c) => c.code === code)?.id ?? 0}` as const;
      const city = `city:${current?.cityId ?? 0}` as const;
      settings.favorites = [city, country('CH'), country('JP')];
      settings.recents = [city, country('NL'), country('US')];
      startStats();
      break;
    }
    case 'connecting':
      current = findServer('Marseille');
      report = { state: 'connecting', server: current && info(current), sinceUnixMs: now() - 600, trafficBlocked: true };
      break;
    case 'conflict':
      report = { state: 'disconnected', sinceUnixMs: now(), trafficBlocked: false, conflict: 'officialAppConnected' };
      break;
    case 'error':
      current = findServer('Tokyo');
      report = {
        state: 'error',
        server: current && info(current),
        sinceUnixMs: now() - 20_000,
        trafficBlocked: true,
        error: fail('handshakeTimeout', 'no handshake within 15 s'),
      };
      break;
    default:
      break;
  }

  const serviceDown = scenario === 'service';
  const guard = () => {
    if (serviceDown) throw fail('serviceNotRunning', 'the manager service is not running');
  };

  return {
    async account() {
      await wait(80);
      return { signedIn, keyKept };
    },
    async signIn(token, keepKey) {
      await wait(700);
      const t = token.trim();
      if (!TOKEN_PATTERN.test(t) || t.includes(':') || /^x+$/i.test(t)) {
        throw fail('tokenRejected', 'the API refused the token');
      }
      signedIn = true;
      keyKept = keepKey;
    },
    async signInCopied(keepKey) {
      await wait(700);
      signedIn = true;
      keyKept = keepKey;
    },
    async setKeyKept(keep) {
      await wait(100);
      keyKept = keep;
    },
    async signOut() {
      await wait(150);
      signedIn = false;
      keyKept = false;
      settings = defaultSettings();
    },
    async catalog() {
      await wait(250);
      return getCatalog();
    },
    async insights(): Promise<IpInsights> {
      await wait(300);
      if (report.state === 'connected' && current) {
        const country = getCatalog().countries.find((c) => c.code === current?.countryCode);
        const city = country?.cities.find((c) => c.id === current?.cityId);
        return {
          ip: current.station,
          country: country?.name ?? null,
          countryCode: current.countryCode ?? null,
          city: city?.name ?? null,
          isp: 'Example Hosting',
          protected: true,
          latitude: city?.latitude ?? null,
          longitude: city?.longitude ?? null,
        };
      }
      return homeInsights;
    },
    async connect(target: Target, opts: ConnectOptions) {
      guard();
      if (report.conflict) throw fail('conflictOfficialApp', 'the official app is connected');
      const server = pick(target);
      if (!server) throw fail('noServer', 'no server matches');
      const id = ++generation;
      current = server;
      stopStats();
      emit({ state: 'connecting', server: info(server), trafficBlocked: opts.killSwitch });
      await wait(1400);
      if (id !== generation) return;
      rx = 0;
      tx = 0;
      handshake = now();
      emit({ state: 'connected', server: info(server), trafficBlocked: opts.killSwitch });
      startStats();
    },
    async disconnect() {
      guard();
      const id = ++generation;
      stopStats();
      emit({ state: 'disconnecting', server: current ? info(current) : null, trafficBlocked: report.trafficBlocked });
      await wait(400);
      if (id !== generation) return;
      current = undefined;
      emit({ state: 'disconnected' });
    },
    async status() {
      guard();
      await wait(60);
      return report;
    },
    async subscribe(handlers) {
      guard();
      listeners.add(handlers);
      return () => listeners.delete(handlers);
    },
    async loadSettings() {
      await wait(40);
      return structuredClone(settings);
    },
    async saveSettings(next) {
      settings = JSON.parse(JSON.stringify(next)) as Settings; // the real backend sends JSON too
    },
    async checkUpdate() {
      await wait(400);
      if (!settings.checkUpdates || !mockUpdate) return null;
      const notes = `## [${mockUpdate}] - 2027-02-01

### Added

- A sample change, only in the mock.
- Another one, with \`code\`.

### Fixed

- A sample fix.

${__CHANGELOG__}`;
      return { version: mockUpdate, currentVersion: __VERSION__, notes, date: null, installable: platform === 'windows' };
    },
    async installUpdate(onProgress) {
      const total = 10_400_000;
      for (let done = 0; done <= total; done += 1_300_000) {
        onProgress({ kind: 'downloading', done, total });
        await wait(120);
      }
      onProgress({ kind: 'installing' });
      await wait(800);
    },
    async shortcuts() {
      await wait(30);
      return { ...shortcuts };
    },
    async setShortcut(kind, enabled) {
      await wait(60);
      shortcuts[kind] = enabled;
      return { ...shortcuts };
    },
    async openReleasePage() {},
    async openTokenPage(onWatch) {
      // The mock never opens anything.
      const id = ++tokenWatch;
      onWatch('waiting');
      if (!options.copiesToken) return;
      await wait(900);
      if (id === tokenWatch) onWatch('copied');
    },
    async stopTokenWatch() {
      tokenWatch++;
    },
    async setCountryNames() {},
    async listen() {
      return () => {};
    },
    window: {
      async minimize() {},
      async toggleMaximize() {},
      async close() {},
      async setTheme() {},
    },
  };
}
