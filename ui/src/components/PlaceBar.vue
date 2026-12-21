<script setup lang="ts">
import { PhClockCounterClockwise, PhMagnifyingGlass, PhStar } from '@phosphor-icons/vue';
import {
  ComboboxAnchor,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxPortal,
  ComboboxRoot,
  ComboboxViewport,
  PopoverContent,
  PopoverPortal,
  PopoverRoot,
  PopoverTrigger,
} from 'reka-ui';
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import type { PlaceKey } from '@/backend';
import { formatPercent } from '@/lib/format';
import type { Place } from '@/lib/search';
import { useCatalog } from '@/stores/catalog';
import { useConnection } from '@/stores/connection';
import { useSettings } from '@/stores/settings';
import { useUi } from '@/stores/ui';

const { t, locale } = useI18n();
const catalog = useCatalog();
const connection = useConnection();
const settings = useSettings();
const ui = useUi();

const query = ref('');
const results = computed(() => catalog.index?.search(query.value, 9) ?? []);

const favorites = computed(() => resolve(settings.settings.favorites));
const recents = computed(() => resolve(settings.settings.recents));
const listOpen = ref<'favorites' | 'recents' | null>(null);

function resolve(keys: PlaceKey[]): Place[] {
  return keys.map((k) => catalog.place(k)).filter((p): p is Place => !!p);
}

function choose(key: PlaceKey | null) {
  if (key) ui.select(key);
  query.value = '';
  listOpen.value = null;
}

function detail(p: Place): string {
  if (p.kind === 'server' && p.server) return t('status.load', { load: formatPercent(p.server.load, locale.value) });
  const count = p.city?.serverCount ?? p.country.serverCount;
  return t('place.servers', { n: count }, count);
}

function context(p: Place): string | undefined {
  if (p.kind === 'country') return undefined;
  const country = catalog.index?.byKey.get(`country:${p.country.id}`)?.label ?? p.country.name;
  return p.kind === 'server' && p.city ? `${p.city.name}, ${country}` : country;
}
</script>

<template>
  <div class="bar">
    <ComboboxRoot
      class="search"
      :model-value="null"
      ignore-filter
      open-on-focus
      :reset-search-term-on-blur="false"
      @update:model-value="(v) => choose(v as PlaceKey | null)"
    >
      <ComboboxAnchor class="anchor">
        <PhMagnifyingGlass :size="16" class="lens" aria-hidden="true" />
        <ComboboxInput
          v-model="query"
          class="field input"
          :placeholder="t('place.search')"
          :aria-label="t('place.searchLabel')"
          spellcheck="false"
          autocomplete="off"
        />
      </ComboboxAnchor>
      <ComboboxPortal>
        <ComboboxContent v-if="query.trim()" class="popover" position="popper" side="top" :side-offset="6" align="start">
          <ComboboxViewport class="list">
            <ComboboxEmpty class="empty">{{ t('place.empty', { query }) }}</ComboboxEmpty>
            <ComboboxItem v-for="p in results" :key="p.key" :value="p.key" class="item">
              <span class="code num">{{ p.countryCode }}</span>
              <span class="label">
                <span :class="p.kind === 'server' ? 'num' : 'place'">{{ p.label }}</span>
                <span v-if="context(p)" class="context">{{ context(p) }}</span>
              </span>
              <span class="detail num">{{ detail(p) }}</span>
            </ComboboxItem>
          </ComboboxViewport>
        </ComboboxContent>
      </ComboboxPortal>
    </ComboboxRoot>

    <PopoverRoot :open="listOpen === 'favorites'" @update:open="(o) => (listOpen = o ? 'favorites' : null)">
      <PopoverTrigger class="btn btn-quiet tab" :aria-label="t('place.favorites')">
        <PhStar :size="16" aria-hidden="true" />
        <span>{{ t('place.favorites') }}</span>
      </PopoverTrigger>
      <PopoverPortal>
        <PopoverContent class="popover" side="top" :side-offset="6" align="start">
          <p v-if="!favorites.length" class="empty">{{ t('place.noFavorites') }}</p>
          <ul v-else class="list plain">
            <li v-for="p in favorites" :key="p.key">
              <button class="item" type="button" @click="choose(p.key)">
                <span class="code num">{{ p.countryCode }}</span>
                <span class="label">
                  <span :class="p.kind === 'server' ? 'num' : 'place'">{{ p.label }}</span>
                  <span v-if="context(p)" class="context">{{ context(p) }}</span>
                </span>
              </button>
            </li>
          </ul>
        </PopoverContent>
      </PopoverPortal>
    </PopoverRoot>

    <PopoverRoot :open="listOpen === 'recents'" @update:open="(o) => (listOpen = o ? 'recents' : null)">
      <PopoverTrigger class="btn btn-quiet tab" :aria-label="t('place.recents')">
        <PhClockCounterClockwise :size="16" aria-hidden="true" />
        <span>{{ t('place.recents') }}</span>
      </PopoverTrigger>
      <PopoverPortal>
        <PopoverContent class="popover" side="top" :side-offset="6" align="start">
          <p v-if="!recents.length" class="empty">{{ t('place.noRecents') }}</p>
          <ul v-else class="list plain">
            <li v-for="p in recents" :key="p.key">
              <button class="item" type="button" @click="choose(p.key)">
                <span class="code num">{{ p.countryCode }}</span>
                <span class="label">
                  <span :class="p.kind === 'server' ? 'num' : 'place'">{{ p.label }}</span>
                  <span v-if="context(p)" class="context">{{ context(p) }}</span>
                </span>
              </button>
            </li>
          </ul>
        </PopoverContent>
      </PopoverPortal>
    </PopoverRoot>

    <button
      class="btn btn-quiet tab p2p"
      type="button"
      :aria-pressed="connection.p2pOnly"
      :title="t('place.p2pHint')"
      @click="connection.p2pOnly = !connection.p2pOnly"
    >
      <span class="check" aria-hidden="true" />
      {{ t('place.p2p') }}
    </button>
  </div>
</template>

<style scoped>
.bar {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: var(--space-2) var(--space-3);
  border-top: 1px solid var(--rule);
  background: var(--surface);
}

.search {
  flex: 1;
  min-width: 0;
  max-width: 460px;
  margin-right: auto;
}

.anchor {
  position: relative;
  display: flex;
  align-items: center;
}

.lens {
  position: absolute;
  left: var(--space-3);
  color: var(--ink-2);
  pointer-events: none;
}

.input {
  padding-left: 34px;
}

.tab {
  flex: none;
  gap: 6px;
  padding: 0 var(--space-2);
  font-size: var(--text-sm);
  color: var(--ink);
}

.tab[data-state='open'] {
  background: var(--accent-soft);
}

.check {
  width: 14px;
  height: 14px;
  border: 1.5px solid var(--ink-2);
  border-radius: 4px;
}

.p2p[aria-pressed='true'] .check {
  border-color: var(--accent-fill);
  background: var(--accent-fill)
    url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='white' stroke-width='4' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M20 6 9 17l-5-5'/%3E%3C/svg%3E")
    center / 10px no-repeat;
}
</style>

<style>
/* Portalled content lives outside the component, so these styles are global. */
.popover {
  z-index: 50;
  width: min(420px, calc(100vw - 32px));
  max-height: 340px;
  overflow: auto;
  padding: var(--space-1);
  border: 1px solid var(--rule-2);
  border-radius: var(--radius-md);
  background: var(--panel);
  box-shadow: var(--shadow);
  color: var(--ink);
  font-family: var(--font-ui);
  font-size: var(--text-md);
}

.popover .plain {
  margin: 0;
  padding: 0;
  list-style: none;
}

.popover .item {
  display: grid;
  grid-template-columns: 30px 1fr auto;
  align-items: center;
  gap: var(--space-3);
  width: 100%;
  min-height: 40px;
  padding: var(--space-1) var(--space-2);
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  text-align: left;
  cursor: pointer;
}

.popover .item[data-highlighted],
.popover .item:hover {
  background: var(--accent-soft);
}

.popover .code {
  font-size: var(--text-xs);
  color: var(--ink-2);
  text-align: center;
  border-radius: 4px;
  background: var(--panel-3);
  padding: 1px 0;
}

.popover .label {
  display: flex;
  flex-direction: column;
  min-width: 0;
  line-height: 1.25;
}

.popover .context {
  font-size: var(--text-sm);
  color: var(--ink-2);
}

.popover .detail {
  font-size: var(--text-xs);
  color: var(--ink-2);
}

.popover .empty {
  margin: 0;
  padding: var(--space-3);
  font-size: var(--text-sm);
  color: var(--ink-2);
}
</style>
