import { defineStore } from 'pinia';
import { computed, shallowRef } from 'vue';
import type { Catalog, PlaceKey } from '@/backend';
import { useBackend } from '@/backend/instance';
import { countryName, i18n, type Locale } from '@/i18n';
import { buildIndex, type Place } from '@/lib/search';

export const useCatalog = defineStore('catalog', () => {
  const catalog = shallowRef<Catalog>();
  const loading = shallowRef(false);
  const locale = computed(() => i18n.global.locale.value as Locale);

  async function load() {
    if (catalog.value || loading.value) return;
    loading.value = true;
    try {
      catalog.value = await useBackend().catalog();
    } finally {
      loading.value = false;
    }
  }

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

  return { catalog, loading, load, index, place, serverById };
});
