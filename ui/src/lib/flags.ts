import { ref, watchEffect, type Ref } from 'vue';

/*
 * Country flags from flag-icons (MIT), 4:3. Each flag is its own small module,
 * imported only when a list shows it: the 278 files never weigh on startup.
 */
const loaders = import.meta.glob<string>('../../node_modules/flag-icons/flags/4x3/*.svg', {
  query: '?url',
  import: 'default',
});

const byCode = new Map<string, () => Promise<string>>();
for (const [path, load] of Object.entries(loaders)) {
  const code = /([a-z0-9-]+)\.svg$/.exec(path)?.[1];
  if (code) byCode.set(code, load);
}

const cache = new Map<string, Promise<string | undefined>>();

/** URL of the flag of an ISO 3166-1 alpha-2 code, or undefined when there is none. */
export function flagUrl(code: string): Promise<string | undefined> {
  const key = code.toLowerCase();
  let url = cache.get(key);
  if (!url) {
    const load = byCode.get(key);
    url = load ? load().catch(() => undefined) : Promise.resolve(undefined);
    cache.set(key, url);
  }
  return url;
}

/** Codes a flag exists for (tests). */
export function hasFlag(code: string): boolean {
  return byCode.has(code.toLowerCase());
}

/** The flags of the countries a component shows, filled in as they load. */
export function useFlags(codes: () => string[]): Ref<Record<string, string>> {
  const flags = ref<Record<string, string>>({});
  watchEffect(() => {
    for (const code of codes()) {
      if (code in flags.value) continue;
      void flagUrl(code).then((url) => {
        if (url) flags.value = { ...flags.value, [code]: url };
      });
    }
  });
  return flags;
}
