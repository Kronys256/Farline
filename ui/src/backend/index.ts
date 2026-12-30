import type { Backend } from './types';
import { SCENARIOS, type Scenario } from './scenarios';

export * from './types';

/** `true` inside the Tauri webview. */
export const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

function scenarioFromUrl(): Scenario | undefined {
  const value = new URLSearchParams(window.location.search).get('scenario');
  return SCENARIOS.find((s) => s === value);
}

/**
 * The mock is only bundled in mock builds: `__MOCK__` is a compile-time
 * constant, so the release build drops that branch and its fixture data.
 */
export async function createBackend(): Promise<Backend> {
  if (__MOCK__) {
    const { createMockBackend } = await import('./mock');
    const scenario = scenarioFromUrl();
    const params = new URLSearchParams(window.location.search);
    return createMockBackend({
      ...(scenario ? { scenario } : {}),
      ...(params.has('copy') ? { copiesToken: true } : {}),
      ...(params.get('update') ? { update: params.get('update') as string } : {}),
      ...(params.get('seen') ? { lastSeen: params.get('seen') as string } : {}),
    });
  }
  const { createTauriBackend } = await import('./tauri');
  return createTauriBackend();
}
