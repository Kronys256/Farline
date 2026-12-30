<script setup lang="ts">
import { Power, ShieldCheck, Star, TriangleAlert } from '@lucide/vue';
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import CountryList from '@/components/CountryList.vue';
import { formatBytes, formatDuration, formatPercent, formatRate } from '@/lib/format';
import { platformKey } from '@/lib/platform';
import { shortName } from '@/lib/search';
import { useCatalog } from '@/stores/catalog';
import { useConnection } from '@/stores/connection';
import { useSession } from '@/stores/session';
import { useSettings } from '@/stores/settings';
import { useUi } from '@/stores/ui';

const { t, te, locale } = useI18n();
const app = __BRAND__.name;
const catalog = useCatalog();
const connection = useConnection();
const session = useSession();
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
  return e ? t(platformKey(`error.${e.code}`, te), { app, service: __BRAND__.id }) : '';
});

/** Errors a new token solves. */
const needsToken = computed(() =>
  ['tokenRejected', 'tokenMissing', 'keyStale'].includes(connection.actionError?.code ?? ''),
);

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

/* The main button is filled when it starts something (connect, try again). */
const primaryClass = computed(() =>
  state.value === 'disconnected' || state.value === 'error' ? 'btn-primary' : '',
);

const disabled = computed(
  () => connection.busy && state.value !== 'connecting' || state.value === 'disconnecting' || !!connection.serviceError || (state.value === 'disconnected' && !!connection.report.conflict),
);
</script>

<template>
  <section class="status" :aria-label="t('status.label')" :data-state="state">
    <div class="card state-card">
    <div class="head" aria-live="polite">
      <p class="word display" :class="`is-${state}`">{{ t(`state.${state}`) }}</p>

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
            <Star :size="18" :fill="favorite ? 'currentColor' : 'none'" />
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
      <p v-else-if="!placeTitle" class="meta">{{
        catalog.preferred ? t('status.quickTo', { place: catalog.preferred.label }) : t('status.quickHint')
      }}</p>
    </div>

    <button class="btn main" :class="primaryClass" type="button" :disabled="disabled" @click="primary">
      <Power :size="18" aria-hidden="true" />
      {{ primaryLabel }}
    </button>

    <button v-if="switchTo" class="btn switch" type="button" :disabled="connection.busy" @click="connection.connect(ui.selected)">
      {{ t('status.switchTo', { place: switchTo }) }}
    </button>

    <p v-if="errorText" class="error" role="alert">
      <TriangleAlert :size="16" :stroke-width="2.2" aria-hidden="true" />
      <span>{{ errorText }}</span>
    </p>
    <button v-if="needsToken" class="btn switch" type="button" @click="session.renew()">
      {{ t('settings.renewToken') }}
    </button>

    <div v-if="connection.report.trafficBlocked && state !== 'connected'" class="blocked">
      <p class="blocked-title"><ShieldCheck :size="16" aria-hidden="true" /> {{ t('status.blocked') }}</p>
      <p class="blocked-hint">{{ t('status.blockedHint') }}</p>
      <button v-if="state === 'error'" class="btn btn-quiet link" type="button" @click="connection.disconnect()">
        {{ t('status.unblock') }}
      </button>
    </div>
    </div>

    <CountryList />

    <dl class="card readings">
      <div class="row">
        <dt>
          {{ t('status.ip') }}
          <span v-if="insights && !connection.insightsLoading" class="pill" :class="insights.protected ? 'ok' : 'bad'">
            {{ insights.protected ? t('status.ipNord') : t('status.ipVisible') }}
          </span>
        </dt>
        <dd>
          <span v-if="insights && !connection.insightsLoading" class="num">{{ insights.ip }}</span>
          <span v-else-if="connection.insightsLoading" class="hint">{{ t('status.ipChecking') }}</span>
          <span v-else class="hint">{{ t('status.ipUnknown') }}</span>
        </dd>
      </div>
      <template v-if="state === 'connected'">
        <div class="row">
          <dt>{{ t('status.duration') }}</dt>
          <dd><span class="num">{{ formatDuration(connection.elapsedMs) }}</span></dd>
        </div>
        <div class="row">
          <dt>{{ t('status.down') }}</dt>
          <dd>
            <span class="hint num">{{ formatBytes(connection.stats?.rxBytes ?? 0, locale) }}</span>
            <span class="num"><span class="arrow" aria-hidden="true">↓</span>{{ formatRate(connection.rates.down, locale) }}</span>
          </dd>
        </div>
        <div class="row">
          <dt>{{ t('status.up') }}</dt>
          <dd>
            <span class="hint num">{{ formatBytes(connection.stats?.txBytes ?? 0, locale) }}</span>
            <span class="num"><span class="arrow" aria-hidden="true">↑</span>{{ formatRate(connection.rates.up, locale) }}</span>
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
  gap: var(--space-3);
  padding: var(--space-4);
}

.state-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  padding: var(--space-4);
}

.head {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.word {
  margin: 0;
  font-size: var(--text-state);
  line-height: 1.1;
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
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  margin: var(--space-1) 0 0;
  font-size: var(--text-lg);
  font-weight: 600;
  line-height: 1.3;
}

.towards {
  margin-right: 0.3em;
  font-weight: 400;
  color: var(--ink-2);
}

.country {
  font-weight: 400;
  color: var(--ink-2);
}

.star {
  width: 28px;
  min-height: 28px;
  margin-left: var(--space-1);
  color: var(--ink-2);
}

.star[aria-pressed='true'] {
  color: var(--balise-text);
}

.meta {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  margin: 0;
  font-size: var(--text-sm);
  color: var(--ink-2);
}

.meta.num {
  font-size: var(--text-xs);
}

.tag {
  padding: 0 6px;
  border-radius: var(--radius-pill);
  background: var(--panel-3);
  font-family: var(--font-ui);
  font-weight: 600;
}

.main {
  width: 100%;
  min-height: 42px;
  font-size: var(--text-lg);
}

.switch {
  width: 100%;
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
  border: 1px solid color-mix(in srgb, var(--carmine) 35%, var(--rule));
  border-radius: var(--radius-md);
  background: color-mix(in srgb, var(--carmine) 8%, var(--panel));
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
  font-weight: 600;
  text-decoration: underline;
  text-underline-offset: 3px;
}

.link:hover:not(:disabled) {
  background: none;
}

/* Readings: the name on the left (with its status), the value on the right. */
.readings {
  display: grid;
  gap: var(--space-2);
  margin: 0;
  padding: var(--space-3) var(--space-4);
}

.row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  min-height: 24px;
}

dt {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  font-size: var(--text-sm);
  color: var(--ink-2);
}

dd {
  display: flex;
  align-items: baseline;
  gap: var(--space-2);
  margin: 0;
  font-size: var(--text-md);
  text-align: right;
}

.hint {
  font-size: var(--text-xs);
  color: var(--ink-2);
}

.arrow {
  margin-right: 2px;
  color: var(--ink-2);
}
</style>
