<script setup lang="ts">
import { PhShieldCheck, PhStar, PhWarning } from '@phosphor-icons/vue';
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import CountryList from '@/components/CountryList.vue';
import { formatBytes, formatDuration, formatPercent, formatRate } from '@/lib/format';
import { shortName } from '@/lib/search';
import { useCatalog } from '@/stores/catalog';
import { useConnection } from '@/stores/connection';
import { useSettings } from '@/stores/settings';
import { useUi } from '@/stores/ui';

const { t, locale } = useI18n();
const app = __BRAND__.name;
const catalog = useCatalog();
const connection = useConnection();
const settings = useSettings();
const ui = useUi();

const state = computed(() => connection.state);
const onCourse = computed(() => state.value !== 'disconnected');

/** The place shown under the state word: the destination when on course, else the selection. */
const place = computed(() => {
  if (onCourse.value) {
    const dest = connection.destination;
    if (dest?.place) return dest.place;
  }
  return catalog.place(ui.selected);
});

const placeTitle = computed(() => place.value?.city?.name ?? place.value?.label);
const placeCountry = computed(() =>
  place.value?.city ? catalog.index?.byKey.get(`country:${place.value.country.id}`)?.label : undefined,
);

const server = computed(() => {
  if (!onCourse.value) return undefined;
  const dest = connection.destination;
  if (!dest?.info) return undefined;
  return {
    name: shortName(dest.info.hostname),
    load: dest.server?.load,
    virtual: dest.server?.virtualLocation ?? false,
  };
});

const favorite = computed(() => !!place.value && settings.isFavorite(place.value.key));

/** Another place picked while connected: offer to move there. */
const switchTo = computed(() => {
  if (state.value !== 'connected' || !ui.selected) return undefined;
  const dest = connection.destination;
  const sel = catalog.place(ui.selected);
  if (!sel || !dest?.place) return undefined;
  const sameCity = sel.kind === 'city' && sel.key === dest.place.key;
  const sameCountry = sel.kind === 'country' && sel.country.id === dest.place.country.id;
  const sameServer = sel.kind === 'server' && sel.server?.id === dest.info?.id;
  return sameCity || sameCountry || sameServer ? undefined : (sel.city?.name ?? sel.label);
});

const insights = computed(() => connection.insights);
const errorText = computed(() => {
  const e = connection.actionError ?? connection.report.error;
  return e ? t(`error.${e.code}`, { app }) : '';
});

function primary() {
  switch (state.value) {
    case 'disconnected':
      return connection.connect(ui.selected);
    case 'error':
      return connection.connect(connection.pendingPlace ?? ui.selected);
    default:
      return connection.disconnect();
  }
}

const primaryLabel = computed(() => {
  switch (state.value) {
    case 'disconnected':
      return t('status.connect');
    case 'connecting':
    case 'reconnecting':
      return t('status.cancel');
    case 'error':
      return t('status.retry');
    default:
      return t('status.disconnect');
  }
});

const primaryClass = computed(() => {
  if (state.value === 'connected' || state.value === 'disconnecting') return 'btn-primary';
  if (state.value === 'disconnected' || state.value === 'error') return 'btn-ink';
  return '';
});

const disabled = computed(
  () => connection.busy && state.value !== 'connecting' || state.value === 'disconnecting' || !!connection.serviceError || (state.value === 'disconnected' && !!connection.report.conflict),
);
</script>

<template>
  <section class="status" :aria-label="t('status.label')" :data-state="state">
    <div class="head" aria-live="polite">
      <p class="word" :class="`is-${state}`">{{ t(`state.${state}`) }}</p>

      <p class="where">
        <template v-if="placeTitle">
          <span v-if="state === 'connecting' || state === 'reconnecting'" class="towards">{{ t('status.toward') }}</span>
          <span class="place">{{ placeTitle }}</span><span v-if="placeCountry" class="country">, {{ placeCountry }}</span>
          <button
            v-if="place"
            class="btn btn-quiet btn-icon star"
            type="button"
            :aria-pressed="favorite"
            :aria-label="t(favorite ? 'place.removeFavorite' : 'place.addFavorite', { place: placeTitle })"
            :title="t(favorite ? 'place.removeFavorite' : 'place.addFavorite', { place: placeTitle })"
            @click="settings.toggleFavorite(place.key)"
          >
            <PhStar :size="18" :weight="favorite ? 'fill' : 'regular'" />
          </button>
        </template>
        <template v-else>
          <span class="place">{{ t('status.quick') }}</span>
        </template>
      </p>

      <p v-if="server" class="meta num">
        {{ server.name }}<template v-if="server.load != null"> · {{ t('status.load', { load: formatPercent(server.load, locale) }) }}</template>
        <span v-if="server.virtual" class="tag" :title="t('status.virtualHint')">{{ t('status.virtual') }}</span>
      </p>
      <p v-else-if="!placeTitle" class="meta">{{ t('status.quickHint') }}</p>
    </div>

    <button class="btn main" :class="primaryClass" type="button" :disabled="disabled" @click="primary">
      {{ primaryLabel }}
    </button>

    <button v-if="switchTo" class="btn switch" type="button" :disabled="connection.busy" @click="connection.connect(ui.selected)">
      {{ t('status.switchTo', { place: switchTo }) }}
    </button>

    <p v-if="errorText" class="error" role="alert">
      <PhWarning :size="16" weight="bold" aria-hidden="true" />
      <span>{{ errorText }}</span>
    </p>

    <div v-if="connection.report.trafficBlocked && state !== 'connected'" class="blocked">
      <p class="blocked-title"><PhShieldCheck :size="16" aria-hidden="true" /> {{ t('status.blocked') }}</p>
      <p class="blocked-hint">{{ t('status.blockedHint') }}</p>
      <button v-if="state === 'error'" class="btn btn-quiet link" type="button" @click="connection.disconnect()">
        {{ t('status.unblock') }}
      </button>
    </div>

    <CountryList />

    <dl class="readings">
      <div class="row">
        <dt>{{ t('status.ip') }}</dt>
        <dd class="num">
          <template v-if="insights && !connection.insightsLoading">
            {{ insights.ip }}
            <span class="hint" :class="{ exposed: !insights.protected }">{{ insights.protected ? t('status.ipNord') : t('status.ipVisible') }}</span>
          </template>
          <span v-else-if="connection.insightsLoading" class="hint">{{ t('status.ipChecking') }}</span>
          <span v-else class="hint">{{ t('status.ipUnknown') }}</span>
        </dd>
      </div>
      <template v-if="state === 'connected'">
        <div class="row">
          <dt>{{ t('status.duration') }}</dt>
          <dd class="num">{{ formatDuration(connection.elapsedMs) }}</dd>
        </div>
        <div class="row">
          <dt>{{ t('status.down') }}</dt>
          <dd class="num">
            <span><span class="arrow" aria-hidden="true">↓</span>{{ formatRate(connection.rates.down, locale) }}</span>
            <span class="hint">{{ formatBytes(connection.stats?.rxBytes ?? 0, locale) }}</span>
          </dd>
        </div>
        <div class="row">
          <dt>{{ t('status.up') }}</dt>
          <dd class="num">
            <span><span class="arrow" aria-hidden="true">↑</span>{{ formatRate(connection.rates.up, locale) }}</span>
            <span class="hint">{{ formatBytes(connection.stats?.txBytes ?? 0, locale) }}</span>
          </dd>
        </div>
      </template>
    </dl>
  </section>
</template>

<style scoped>
.status {
  display: flex;
  flex-direction: column;
  box-sizing: border-box;
  height: 100%;
  gap: var(--space-4);
  padding: var(--space-5);
}

.head {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
}

.word {
  margin: 0;
  font-size: var(--text-state);
  font-weight: 500;
  line-height: 1.05;
  letter-spacing: -0.015em;
  font-variation-settings: 'opsz' 60;
}

.word.is-connected {
  color: var(--balise-text);
}

.word.is-error {
  color: var(--carmine);
}

.word.is-connecting,
.word.is-reconnecting,
.word.is-disconnecting {
  color: var(--ink-2);
}

.where {
  margin: var(--space-2) 0 0;
  font-size: var(--text-xl);
  line-height: 1.2;
}

.towards {
  margin-right: 0.3em;
  font-size: var(--text-lg);
  color: var(--ink-2);
}

.country {
  color: var(--ink-2);
  font-size: var(--text-lg);
}

.star {
  width: 28px;
  min-height: 28px;
  margin-left: var(--space-1);
  vertical-align: -3px;
  color: var(--ink-2);
}

.star[aria-pressed='true'] {
  color: var(--ink);
}

.switch {
  width: 100%;
  margin-top: calc(var(--space-2) * -1);
}

.meta {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  margin: 0;
  font-size: var(--text-sm);
  color: var(--ink-2);
}

.tag {
  padding: 0 var(--space-1);
  border: 1px solid var(--rule-2);
  border-radius: var(--radius-sm);
  font-family: var(--font-serif);
  font-style: italic;
}

.main {
  width: 100%;
  min-height: 44px;
  font-size: var(--text-lg);
}

.error {
  display: flex;
  gap: var(--space-2);
  margin: 0;
  color: var(--carmine);
  font-size: var(--text-sm);
}

.error :deep(svg) {
  flex: none;
  margin-top: 2px;
}

.blocked {
  padding: var(--space-3);
  border: 1px solid var(--rule-2);
  border-radius: var(--radius-sm);
  background: repeating-linear-gradient(135deg, transparent 0 6px, var(--surface) 6px 7px);
  font-size: var(--text-sm);
}

.blocked p {
  margin: 0;
}

.blocked-title {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  font-weight: 600;
}

.blocked-hint {
  margin-top: var(--space-1) !important;
  color: var(--ink-2);
}

.link {
  min-height: 28px;
  margin-top: var(--space-2);
  padding: 0;
  text-decoration: underline;
  text-underline-offset: 3px;
}

.readings {
  display: grid;
  gap: var(--space-2);
  margin: 0;
  padding-top: var(--space-4);
  border-top: 1px solid var(--rule);
}

.row {
  display: grid;
  grid-template-columns: 80px 1fr;
  align-items: baseline;
  gap: var(--space-3);
}

dt {
  font-size: var(--text-xs);
  letter-spacing: 0.06em;
  text-transform: uppercase;
  color: var(--ink-2);
  font-family: var(--font-mono);
}

/* Value, then its note: on one line when it fits, otherwise the note goes
   under the value, aligned with it. */
dd {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 2px var(--space-2);
  margin: 0;
  font-size: var(--text-md);
}

.hint {
  font-size: var(--text-xs);
  color: var(--ink-2);
}

.hint.exposed {
  color: var(--carmine);
}

.arrow {
  display: inline-block;
  width: 1.1em;
  color: var(--ink-2);
}
</style>
