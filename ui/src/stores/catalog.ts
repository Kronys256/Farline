import { defineStore } from 'pinia';
import { computed, shallowRef, watch } from 'vue';
import type { Catalog, PlaceKey } from '@/backend';
import { useBackend } from '@/backend/instance';
import { countryName, i18n, type Locale } from '@/i18n';
import { buildIndex, type Place } from '@/lib/search';
import { withoutVirtual } from '@/lib/virtual';
import { useSettings } from '@/stores/settings';

export const useCatalog = defineStore('catalog', () => {
  const raw = shallowRef<Catalog>();
  const settings = useSettings();
  /** What the interface offers: without virtual locations if the user asked so. */
  const catalog = computed(() =>
    raw.value && settings.settings.hideVirtual ? withoutVirtual(raw.value) : raw.value,
  );
  const loading = shallowRef(false);
  const locale = computed(() => i18n.global.locale.value as Locale);

  async function load() {
    // Signed in again: signing out erased the names, not this copy.
    if (raw.value) shareNames();
    if (raw.value || loading.value) return;
    loading.value = true;
    try {
      raw.value = await useBackend().catalog();
    } finally {
      loading.value = false;
    }
  }

  /** The tray menu and the notifications name countries as the window does. */
  function shareNames() {
    const lang = locale.value;
    if (!raw.value) return;
    const names = Object.fromEntries(raw.value.countries.map((c) => [c.code, countryName(c.code, lang) ?? c.name]));
    void useBackend().setCountryNames(names).catch(() => {});
  }
  watch([raw, locale], shareNames);

  const index = computed(() => {
    const c = catalog.value;
    if (!c) return undefined;
    const lang = locale.value;
    return buildIndex(c, (code) => countryName(code, lang));
  });

  const place = (key: PlaceKey | null | undefined): Place | undefined =>
    key ? index.value?.byKey.get(key) ?? serverPlace(key) : undefined;

  /** Servers are not in byKey (thousands of them): look them up on demand. */
  function serverPlace(key: PlaceKey): Place | undefined {
    if (!key.startsWith('server:') || !catalog.value) return undefined;
    const id = Number(key.slice(7));
    const server = catalog.value.servers.find((s) => s.id === id);
    if (!server) return undefined;
    return index.value?.search(server.hostname.split('.')[0] ?? '', 1)[0];
  }

  const serverById = (id: number) => catalog.value?.servers.find((s) => s.id === id);

  /** Where quick connect goes, if it is a place still offered. */
  const preferred = computed(() => place(settings.settings.preferred));

  return { catalog, loading, load, index, place, preferred, serverById };
});
