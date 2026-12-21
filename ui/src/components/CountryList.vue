<script setup lang="ts">
/*
 * Every country with servers, with its flag. One click connects to the best
 * server of that country at that moment (NordVPN's own ranking, as for quick
 * connect), or moves there when already connected.
 */
import { PhMagnifyingGlass, PhX } from '@phosphor-icons/vue';
import { computed, nextTick, ref, watch, watchEffect } from 'vue';
import { useI18n } from 'vue-i18n';
import type { PlaceKey } from '@/backend';
import { flagUrl } from '@/lib/flags';
import { normalize } from '@/lib/search';
import { useCatalog } from '@/stores/catalog';
import { useConnection } from '@/stores/connection';
import { useUi } from '@/stores/ui';

const { t, locale } = useI18n();
const catalog = useCatalog();
const connection = useConnection();
const ui = useUi();

interface Row {
  key: PlaceKey;
  code: string;
  label: string;
  servers: number;
  p2p: boolean;
}

const rows = computed<Row[]>(() => {
  const countries = catalog.catalog?.countries ?? [];
  const out = countries.map((c): Row => {
    const key: PlaceKey = `country:${c.id}`;
    return {
      key,
      code: c.code,
      label: catalog.index?.byKey.get(key)?.label ?? c.name,
      servers: c.serverCount,
      p2p: c.cities.some((city) => city.hasP2p),
    };
  });
  return out.sort((a, b) => a.label.localeCompare(b.label, locale.value));
});

/** Filter typed above the list: accents and case do not matter, ISO codes work too. */
const query = ref('');
const shown = computed(() => {
  const q = normalize(query.value);
  if (!q) return rows.value;
  return rows.value.filter((r) => normalize(r.label).includes(q) || r.code.toLowerCase() === q);
});

const flags = ref<Record<string, string>>({});
watchEffect(() => {
  for (const row of rows.value) {
    if (row.code in flags.value) continue;
    void flagUrl(row.code).then((url) => {
      if (url) flags.value = { ...flags.value, [row.code]: url };
    });
  }
});

/** Country of the current (or requested) connection. */
const currentKey = computed(() => {
  const place = connection.destination?.place;
  return place ? `country:${place.country.id}` : undefined;
});

/** Keep the current country in sight, without moving the rest of the page. */
const list = ref<HTMLUListElement>();
watch(
  [currentKey, () => shown.value.length],
  async () => {
    await nextTick();
    const el = list.value;
    const row = el?.querySelector<HTMLElement>('[aria-current]');
    if (!el || !row) return;
    // Scroll the list only (scrollIntoView would also move the panel).
    el.scrollTop = row.offsetTop - (el.clientHeight - row.offsetHeight) / 2;
  },
  { immediate: true },
);

const locked = computed(
  () =>
    connection.busy ||
    !!connection.serviceError ||
    connection.state === 'disconnecting' ||
    (connection.state === 'disconnected' && !!connection.report.conflict),
);

function pick(row: Row) {
  if (locked.value) return;
  ui.select(row.key);
  if (row.key === currentKey.value && connection.isActive) return;
  void connection.connect(row.key);
}
</script>

<template>
  <section class="countries" :aria-label="t('countries.title')">
    <header class="head">
      <h2 class="title">{{ t('countries.title') }}</h2>
      <span class="hint">{{ t('countries.hint') }}</span>
    </header>
    <div class="filter">
      <PhMagnifyingGlass :size="14" class="lens" aria-hidden="true" />
      <input
        v-model="query"
        class="field input"
        type="search"
        :placeholder="t('countries.filter')"
        :aria-label="t('countries.filter')"
        autocomplete="off"
        spellcheck="false"
        @keydown.esc.prevent="query = ''"
      />
      <button v-if="query" class="btn btn-quiet btn-icon clear" type="button" :aria-label="t('countries.clear')" :title="t('countries.clear')" @click="query = ''">
        <PhX :size="12" />
      </button>
    </div>
    <ul ref="list" class="list" role="list">
      <li v-for="row in shown" :key="row.key">
        <button
          class="row"
          type="button"
          :class="{ current: row.key === currentKey, protected: row.key === currentKey && connection.state === 'connected', dim: connection.p2pOnly && !row.p2p }"
          :disabled="locked || (connection.p2pOnly && !row.p2p)"
          :aria-current="row.key === currentKey ? 'location' : undefined"
          :title="t('countries.connect', { country: row.label })"
          @click="pick(row)"
        >
          <img v-if="flags[row.code]" class="flag" :src="flags[row.code]" alt="" width="20" height="15" />
          <span v-else class="flag" aria-hidden="true" />
          <span class="name">{{ row.label }}</span>
          <span class="count num" :aria-label="t('countries.servers', { n: row.servers })">{{ row.servers }}</span>
        </button>
      </li>
      <li v-if="!shown.length" class="empty">{{ t('countries.none') }}</li>
    </ul>
  </section>
</template>

<style scoped>
.countries {
  display: flex;
  flex-direction: column;
  min-height: 120px;
  flex: 1 1 0;
}

.head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--space-2);
  padding-bottom: var(--space-2);
  border-bottom: 1px solid var(--rule);
}

.title {
  margin: 0;
  font-family: var(--font-mono);
  font-size: var(--text-xs);
  font-weight: 400;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  color: var(--ink-2);
}

.hint {
  font-size: var(--text-xs);
  font-style: italic;
  color: var(--ink-2);
}

.filter {
  position: relative;
  /* Room below for the focus ring (2 px + 2 px offset), so it never runs over the first row. */
  margin: var(--space-2) 0 var(--space-3);
}

.lens {
  position: absolute;
  top: 50%;
  left: var(--space-2);
  transform: translateY(-50%);
  color: var(--ink-2);
  pointer-events: none;
}

.input {
  min-height: 30px;
  padding-left: calc(var(--space-2) + 20px);
  padding-right: 30px;
  font-size: var(--text-sm);
}

.input::-webkit-search-cancel-button {
  display: none;
}

.clear {
  position: absolute;
  top: 50%;
  right: 2px;
  width: 26px;
  min-height: 26px;
  transform: translateY(-50%);
  color: var(--ink-2);
}

.empty {
  padding: var(--space-3) var(--space-2);
  font-size: var(--text-sm);
  font-style: italic;
  color: var(--ink-2);
}

.list {
  position: relative;
  flex: 1 1 0;
  min-height: 0;
  margin: 0 calc(var(--space-2) * -1);
  padding: var(--space-1) 0;
  overflow-y: auto;
  list-style: none;
  scrollbar-width: thin;
  scrollbar-color: var(--rule-2) transparent;
}

.row {
  display: grid;
  grid-template-columns: 20px 1fr auto;
  align-items: center;
  gap: var(--space-3);
  width: 100%;
  min-height: 34px;
  padding: 0 var(--space-2);
  border: 0;
  border-radius: var(--radius-sm);
  background: none;
  color: var(--ink);
  font: inherit;
  font-size: var(--text-md);
  text-align: left;
  cursor: pointer;
}

.row:hover:not(:disabled) {
  background: var(--surface);
}

.row:focus-visible {
  outline: 2px solid var(--ink);
  outline-offset: -2px;
}

.row:disabled {
  cursor: default;
}

.row.dim {
  opacity: 0.4;
}

.flag {
  display: block;
  width: 20px;
  height: 15px;
  border-radius: 2px;
  box-shadow: 0 0 0 1px var(--rule);
  object-fit: cover;
  background: var(--surface);
}

.name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.current .name {
  font-weight: 600;
}

.count {
  font-size: var(--text-xs);
  color: var(--ink-2);
}

.current .count::before {
  content: '';
  display: inline-block;
  width: 7px;
  height: 7px;
  margin-right: var(--space-2);
  border-radius: 50%;
  background: var(--ink);
  vertical-align: 1px;
}

/* Orange only once protected, as everywhere else. */
.protected .count::before {
  background: var(--balise);
}
</style>
