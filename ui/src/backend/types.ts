/*
 * What the interface needs from the rest of the app. Two implementations:
 * `tauri.ts` (Rust commands, which talk to the manager service) and `mock.ts`
 * (a state machine for the browser, the screenshots and the unit tests).
 *
 * Shapes mirror the Rust types serialized in camelCase: crates/core
 * (catalog.rs, model.rs) and crates/ipc (messages.rs).
 */

import type { Locale } from '@/i18n';
import type { PaletteId } from '@/lib/palettes';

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
  | 'keyStale'
  | 'noServer'
  | 'updateFailed';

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
  /** Where quick connect goes; `null` for the fastest server. */
  preferred: PlaceKey | null;
  notifications: boolean;
  hideVirtual: boolean;
  /** Look for a new release on GitHub. */
  checkUpdates: boolean;
  /** The version whose changes the user has seen ("What's new"). */
  lastSeenVersion: string | null;
  theme: ThemePreference;
  palette: PaletteId;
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
  preferred: null,
  notifications: true,
  hideVirtual: false,
  checkUpdates: true,
  lastSeenVersion: null,
  theme: 'system',
  palette: 'releve',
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

/** What this PC keeps to sign in. */
export interface Account {
  signedIn: boolean;
  /** The WireGuard key is kept too: an expired token does not matter. */
  keyKept: boolean;
}

/** The clipboard watch started by `openTokenPage`. */
export type TokenWatch = 'waiting' | 'copied' | 'ended';

/** Changes made outside the window, from the tray menu. */
export interface AppEvents {
  onSettingsChanged(): void;
  onOpenSettings(): void;
}

export type Unsubscribe = () => void;

export interface Backend {
  account(): Promise<Account>;
  /**
   * Checks the token against the API, then stores it, with the key if asked.
   * Rejects with `tokenRejected`.
   */
  signIn(token: string, keepKey: boolean): Promise<void>;
  /** The same with the token picked up from the clipboard, which never comes here. */
  signInCopied(keepKey: boolean): Promise<void>;
  /** Keeps the key of the current account, or erases it. */
  setKeyKept(keep: boolean): Promise<void>;
  /** Forgets the token, the key, the catalog cache and the private settings. */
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

  /** A newer release, if any (and if the user lets the app look). */
  checkUpdate(): Promise<UpdateInfo | null>;
  /** Downloads and starts the installer of the update found last; the app then restarts. */
  installUpdate(onProgress: (p: UpdateProgress) => void): Promise<void>;
  /** Opens the page of the latest release, where the app cannot update itself (Linux). */
  openReleasePage(): Promise<void>;

  /** Opens the Nord Account page where access tokens are created. */
  openTokenPage(onWatch: (w: TokenWatch) => void): Promise<void>;
  stopTokenWatch(): Promise<void>;

  /** Country names by ISO code, for the tray menu and the notifications. */
  setCountryNames(names: Record<string, string>): Promise<void>;
  listen(events: AppEvents): Promise<Unsubscribe>;

  window: {
    minimize(): Promise<void>;
    toggleMaximize(): Promise<void>;
    close(): Promise<void>;
    /** Theme of the window frame and its Mica backdrop; `null` follows Windows. */
    setTheme(theme: 'light' | 'dark' | null): Promise<void>;
  };
}

export interface UpdateInfo {
  version: string;
  currentVersion: string;
  /** `false` where the user installs the package by hand (Linux). */
  installable: boolean;
  /** CHANGELOG.md of the release (every version). */
  notes?: string | null;
  date?: string | null;
}

export type UpdateProgress = { kind: 'downloading'; done: number; total?: number | null } | { kind: 'installing' };

export type ShortcutKind = 'desktop' | 'startMenu';
/** `startMenu` is `null` where the menu entry is not the user's (Linux: the package's). */
export interface Shortcuts {
  desktop: boolean;
  startMenu: boolean | null;
}

export const TOKEN_PAGE_URL = 'https://my.nordaccount.com/dashboard/nordvpn/access-tokens/';

export function isAppError(value: unknown): value is AppError {
  return (
    typeof value === 'object' &&
    value !== null &&
    typeof (value as AppError).code === 'string' &&
    typeof (value as AppError).message === 'string'
  );
}
