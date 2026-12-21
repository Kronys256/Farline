import type { Backend } from './types';

let instance: Backend | undefined;

/** Set once at startup (main.ts) or by a test. */
export function provideBackend(backend: Backend): void {
  instance = backend;
}

export function useBackend(): Backend {
  if (!instance) throw new Error('backend not provided');
  return instance;
}
