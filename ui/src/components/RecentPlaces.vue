<script setup lang="ts">
/*
 * The last places used, under the map: one click connects there, or moves
 * there when already connected. Shows as many as fit on one row.
 */
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { useFlags } from '@/lib/flags';
import type { Place } from '@/lib/search';
import { useCatalog } from '@/stores/catalog';
import { useConnection } from '@/stores/connection';
import { useSettings } from '@/stores/settings';
import { useUi } from '@/stores/ui';

const { t } = useI18n();
const catalog = useCatalog();
const connection = useConnection();
const settings = useSettings();
const ui = useUi();

const places = computed(() =>
  settings.settings.recents.map((k) => catalog.place(k)).filter((p): p is Place => !!p),
);
const flags = useFlags(() => places.value.map((p) => p.countryCode));

const country = (p: Place) => catalog.index?.byKey.get(`country:${p.country.id}`)?.label ?? p.country.name;

function detail(p: Place): string {
  if (p.kind === 'country') return t('place.fastest');
  return p.kind === 'server' && p.city ? p.city.name : country(p);
}

/** The place asked for, if the current connection comes from this list. */
function isCurrent(p: Place): boolean {
  const dest = connection.destination;
  if (!connection.isActive || !dest?.place) return false;
  if (p.kind === 'server') return p.server?.id === dest.info?.id;
  if (p.kind === 'city') return p.key === dest.place.key;
  return p.country.id === dest.place.country.id;
}

function pick(p: Place) {
  if (connection.locked) return;
  ui.select(p.key);
  if (!isCurrent(p)) void connection.connect(p.key);
}
</script>

<template>
  <section v-if="places.length" class="recents" :aria-label="t('place.recents')">
    <h2 class="title">{{ t('place.recents') }}</h2>
    <ul class="cards" role="list">
      <li v-for="p in places" :key="p.key">
        <button
          class="place-card"
          type="button"
          :class="{ current: isCurrent(p) }"
          :disabled="connection.locked"
          :aria-current="isCurrent(p) ? 'location' : undefined"
          :title="t('place.connect', { place: p.label })"
          @click="pick(p)"
        >
          <img v-if="flags[p.countryCode]" class="flag" :src="flags[p.countryCode]" alt="" width="20" height="15" />
          <span v-else class="flag" aria-hidden="true" />
          <span class="text">
            <span class="name" :class="{ num: p.kind === 'server' }">{{ p.label }}</span>
            <span class="detail">{{ detail(p) }}</span>
          </span>
        </button>
      </li>
    </ul>
  </section>
</template>

<style scoped>
.recents {
  padding: var(--space-2) var(--space-3);
  border-top: 1px solid var(--rule);
  background: var(--surface);
}

.title {
  margin: 0 0 var(--space-1);
  font-size: var(--text-xs);
  font-weight: 600;
  color: var(--ink-2);
}

/* One row: the cards that do not fit wrap onto rows of no height. */
.cards {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(136px, 1fr));
  grid-template-rows: 48px;
  grid-auto-rows: 0;
  column-gap: var(--space-2);
  max-height: 48px;
  margin: 0;
  padding: 0;
  overflow: hidden;
  list-style: none;
}

.cards li {
  min-width: 0;
  overflow: hidden;
}

.place-card {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  width: 100%;
  height: 48px;
  padding: 0 var(--space-3);
  border: 1px solid var(--rule);
  border-radius: var(--radius-md);
  background: var(--panel);
  color: var(--ink);
  font: inherit;
  text-align: left;
  cursor: pointer;
}

.place-card:hover:not(:disabled) {
  background: var(--accent-soft);
}

.place-card:focus-visible {
  outline-offset: -2px;
}

.place-card:disabled {
  cursor: default;
  opacity: 0.6;
}

.place-card.current {
  border-color: var(--balise-text);
}

.flag {
  flex: none;
  width: 20px;
  height: 15px;
  border-radius: 2px;
  background: var(--panel-3);
}

.text {
  display: flex;
  flex-direction: column;
  min-width: 0;
  line-height: 1.25;
}

.name,
.detail {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.name {
  font-size: var(--text-sm);
  font-weight: 600;
}

.detail {
  font-size: var(--text-xs);
  color: var(--ink-2);
}
</style>
