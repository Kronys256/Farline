/*
 * What the interface needs from the rest of the app. Two implementations:
 * `tauri.ts` (Rust commands, which talk to the manager service) and `mock.ts`
 * (a state machine for the browser, the screenshots and the unit tests).
 *
 * Shapes mirror the Rust types serialized in camelCase: crates/core
 * (catalog.rs, model.rs) and crates/ipc (messages.rs).
 */

import type { Locale } from '@/i18n';

export type TunnelState =
  | 'disconnected'
  | 'connecting'
  | 'connected'
  | 'reconnecting'
  | 'disconnecting'
  | 'error';

/** Codes from the manager (crates/ipc ErrorCode) plus the app's own. */
export type ErrorCode =
  | 'protocolMismatch'
  | 'invalidRequest'
  | 'endpointNotPublic'
  | 'invalidDns'
  | 'serverUnknown'
  | 'serverMismatch'
  | 'serverOffline'
  | 'apiUnreachable'
  | 'conflictOfficialApp'
  | 'handshakeTimeout'
  | 'tunnelFailed'
  | 'busy'
  | 'internal'
  // App side
  | 'serviceNotRunning'
  | 'untrustedService'
  | 'tokenRejected'
  | 'tokenMissing'
  | 'noServer';

export interface AppError {
  code: ErrorCode;
  /** Developer-facing English detail; never shown as is, never a secret. */
  message: string;
}

export type Conflict = 'officialAppConnected' | 'tunnelAddressInUse';

export interface ServerInfo {
  id: number;
  hostname: string;
  endpoint: string;
}

export interface StatusReport {
  state: TunnelState;
  server?: ServerInfo | null;
  sinceUnixMs: number;
  trafficBlocked: boolean;
  conflict?: Conflict | null;
  error?: AppError | null;
}

export interface TunnelStats {
  rxBytes: number;
  txBytes: number;
  lastHandshakeUnixMs?: number | null;
  atUnixMs: number;
}

export interface CityEntry {
  id: number;
  name: string;
  latitude: number;
  longitude: number;
  serverCount: number;
  averageLoad?: number | null;
  hasP2p: boolean;
  virtualLocation: boolean;
}

export interface CountryEntry {
  id: number;
  /** ISO 3166-1 alpha-2, upper case. */
  code: string;
  name: string;
  latitude: number;
  longitude: number;
  cities: CityEntry[];
  serverCount: number;
}

export interface Server {
  id: number;
  hostname: string;
  name: string;
  station: string;
  load: number;
  online: boolean;
  countryCode?: string | null;
  cityId?: number | null;
  cityName?: string | null;
  publicKey: string;
  p2p: boolean;
  virtualLocation: boolean;
  version?: string | null;
}

export interface Catalog {
  countries: CountryEntry[];
  servers: Server[];
}

export interface IpInsights {
  ip: string;
  country?: string | null;
  countryCode?: string | null;
  city?: string | null;
  isp?: string | null;
  /** `true` when the NordVPN API sees a NordVPN address. */
  protected: boolean;
  latitude?: number | null;
  longitude?: number | null;
}

/** Where to connect. The Rust side picks the server for quick, country and city targets. */
export type Target =
  | { kind: 'quick'; p2p?: boolean }
  | { kind: 'country'; countryId: number; p2p?: boolean }
  | { kind: 'city'; cityId: number; p2p?: boolean }
  | { kind: 'server'; serverId: number };

export type DnsChoice = { kind: 'nord' } | { kind: 'custom'; servers: string[] };

export interface ConnectOptions {
  killSwitch: boolean;
  /** Local network reachable outside the tunnel (DNS excepted). */
  allowLan?: boolean;
  dns: DnsChoice;
}

export type ThemePreference = 'system' | 'light' | 'dark';
/** `system`: the first Windows display language the app speaks, else English. */
export type LocalePreference = 'system' | Locale;

/** A place the user can save or come back to. */
export type PlaceKey = `country:${number}` | `city:${number}` | `server:${number}`;

/** What to do when the app starts. */
export type LaunchConnection = 'off' | 'quick' | 'last';

export interface Settings {
  killSwitch: boolean;
  dns: DnsChoice;
  allowLan: boolean;
  autostart: boolean;
  /** Started with Windows: stay in the notification area. */
  startMinimized: boolean;
  connectOnLaunch: LaunchConnection;
  notifications: boolean;
  hideVirtual: boolean;
  theme: ThemePreference;
  locale: LocalePreference;
  favorites: PlaceKey[];
  /** Most recent first, at most 8. */
  recents: PlaceKey[];
  /**
   * Where the user was last seen unprotected, rounded to 0.1° (about 10 km),
   * so the course can be drawn when the app starts already connected.
   * Stays on this PC; erased with the token.
   */
  lastHome: { latitude: number; longitude: number } | null;
}

export const defaultSettings = (): Settings => ({
  killSwitch: true,
  dns: { kind: 'nord' },
  allowLan: false,
  autostart: false,
  startMinimized: true,
  connectOnLaunch: 'off',
  notifications: true,
  hideVirtual: false,
  theme: 'system',
  locale: 'system',
  favorites: [],
  recents: [],
  lastHome: null,
});

export interface Subscription {
  onState(report: StatusReport): void;
  onStats(stats: TunnelStats): void;
  /** The service stopped answering; the next onState means it is back. */
  onService?(error: AppError): void;
}

export type Unsubscribe = () => void;

export interface Backend {
  /** `true` when a token is stored. */
  hasToken(): Promise<boolean>;
  /** Checks the token against the API, then stores it. Rejects with `tokenRejected`. */
  signIn(token: string): Promise<void>;
  /** Forgets the token, the catalog cache and the private settings. */
  signOut(): Promise<void>;

  catalog(): Promise<Catalog>;
  insights(): Promise<IpInsights>;

  connect(target: Target, options: ConnectOptions): Promise<void>;
  disconnect(): Promise<void>;
  status(): Promise<StatusReport>;
  subscribe(handlers: Subscription): Promise<Unsubscribe>;

  loadSettings(): Promise<Settings>;
  saveSettings(settings: Settings): Promise<void>;

  /** The app's shortcuts for this Windows user. */
  shortcuts(): Promise<Shortcuts>;
  setShortcut(kind: ShortcutKind, enabled: boolean): Promise<Shortcuts>;

  /** Opens the Nord Account page where access tokens are created. */
  openTokenPage(): Promise<void>;

  window: {
    minimize(): Promise<void>;
    toggleMaximize(): Promise<void>;
    close(): Promise<void>;
    /** Theme of the window frame and its Mica backdrop; `null` follows Windows. */
    setTheme(theme: 'light' | 'dark' | null): Promise<void>;
  };
}

export type ShortcutKind = 'desktop' | 'startMenu';
export type Shortcuts = Record<ShortcutKind, boolean>;

export const TOKEN_PAGE_URL = 'https://my.nordaccount.com/dashboard/nordvpn/access-tokens/';

export function isAppError(value: unknown): value is AppError {
  return (
    typeof value === 'object' &&
    value !== null &&
    typeof (value as AppError).code === 'string' &&
    typeof (value as AppError).message === 'string'
  );
}
