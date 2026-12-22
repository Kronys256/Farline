/**
 * The operating system the interface runs on. A few texts and looks differ:
 * where the service is started, where the token is kept, how an update is
 * installed, and Windows' Mica backdrop.
 */
export type Platform = 'windows' | 'linux';

function detect(): Platform {
  // The mock accepts ?platform=linux, for screenshots.
  if (__MOCK__ && typeof window !== 'undefined') {
    const forced = new URLSearchParams(window.location.search).get('platform');
    if (forced === 'linux' || forced === 'windows') return forced;
  }
  const ua = typeof navigator !== 'undefined' ? navigator.userAgent : '';
  return /Linux|X11/.test(ua) && !/Windows/.test(ua) ? 'linux' : 'windows';
}

export const platform: Platform = detect();

/** The key of the text for this platform: `<key>Linux` when it exists on Linux. */
export function platformKey(key: string, exists: (k: string) => boolean): string {
  return platform === 'linux' && exists(`${key}Linux`) ? `${key}Linux` : key;
}
