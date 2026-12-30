/*
 * Backend over Tauri commands (src-tauri/src/commands.rs). Errors arrive as
 * `AppError` objects; anything else is wrapped as `internal`.
 */
import { Channel, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  isAppError,
  type AppError,
  type Backend,
  type StatusReport,
  type TokenWatch,
  type TunnelStats,
  type UpdateProgress,
} from './types';

type StreamEvent =
  | { kind: 'state'; value: StatusReport }
  | { kind: 'stats'; value: TunnelStats }
  | { kind: 'service'; value: AppError };

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (e) {
    if (isAppError(e)) throw e;
    const error: AppError = { code: 'internal', message: String(e) };
    throw error;
  }
}

export function createTauriBackend(): Backend {
  const win = getCurrentWindow();
  return {
    account: () => call('account'),
    signIn: (token, keepKey) => call('sign_in', { token, keepKey }),
    signInCopied: (keepKey) => call('sign_in_copied', { keepKey }),
    setKeyKept: (keep) => call('set_key_kept', { keep }),
    signOut: () => call('sign_out'),
    catalog: () => call('catalog'),
    insights: () => call('ip_insights'),
    connect: (target, options) => call('connect', { target, options }),
    disconnect: () => call('disconnect'),
    status: () => call('status'),
    async subscribe(handlers) {
      const channel = new Channel<StreamEvent>();
      channel.onmessage = (event) => {
        if (event.kind === 'state') handlers.onState(event.value);
        else if (event.kind === 'stats') handlers.onStats(event.value);
        else handlers.onService?.(event.value);
      };
      const id = await call<number>('subscribe', { channel });
      return () => {
        void call('unsubscribe', { id }).catch(() => {});
      };
    },
    loadSettings: () => call('load_settings'),
    saveSettings: (settings) => call('save_settings', { settings }),
    checkUpdate: () => call('check_update'),
    async installUpdate(onProgress) {
      const channel = new Channel<UpdateProgress>();
      channel.onmessage = onProgress;
      await call('install_update', { onProgress: channel });
    },
    openReleasePage: () => call('open_release_page'),
    shortcuts: () => call('shortcuts'),
    setShortcut: (kind, enabled) => call('set_shortcut', { kind, enabled }),
    async openTokenPage(onWatch) {
      const channel = new Channel<TokenWatch>();
      channel.onmessage = onWatch;
      await call('open_token_page', { channel });
    },
    stopTokenWatch: () => call('stop_token_watch'),
    setCountryNames: (names) => call('set_country_names', { names }),
    async listen(events) {
      // Names in src-tauri/src/tray.rs.
      const stops = await Promise.all([
        listen('settings-changed', () => events.onSettingsChanged()),
        listen('open-settings', () => events.onOpenSettings()),
      ]);
      return () => stops.forEach((stop) => stop());
    },
    window: {
      minimize: () => win.minimize(),
      toggleMaximize: () => win.toggleMaximize(),
      close: () => win.close(),
      setTheme: (theme) => win.setTheme(theme),
    },
  };
}
