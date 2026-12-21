<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch, watchEffect } from 'vue';
import { useI18n } from 'vue-i18n';
import MapView from '@/components/MapView.vue';
import NoticeBanner from '@/components/NoticeBanner.vue';
import OnboardingView from '@/components/OnboardingView.vue';
import PlaceBar from '@/components/PlaceBar.vue';
import SettingsSheet from '@/components/SettingsSheet.vue';
import StatusPanel from '@/components/StatusPanel.vue';
import TitleBar from '@/components/TitleBar.vue';
import UpdateDialog from '@/components/UpdateDialog.vue';
import { useBackend } from '@/backend/instance';
import { DEFAULT_PALETTE, isPalette } from '@/lib/palettes';
import { isLocale, resolveLocale, setLocale } from '@/i18n';
import { useConnection } from '@/stores/connection';
import { useSession } from '@/stores/session';
import { useSettings } from '@/stores/settings';
import { useUi } from '@/stores/ui';

const { t } = useI18n();
const session = useSession();
const settings = useSettings();
const connection = useConnection();
const ui = useUi();

// The mock accepts ?theme= and ?locale= so screenshots can pin both.
const params = new URLSearchParams(window.location.search);
const forcedTheme = __MOCK__ ? params.get('theme') : null;
const forcedLocale = __MOCK__ ? params.get('locale') : null;
const forcedPalette = __MOCK__ ? params.get('palette') : null;

const media = window.matchMedia('(prefers-color-scheme: dark)');
const systemDark = ref(media.matches);
const onMedia = (e: MediaQueryListEvent) => (systemDark.value = e.matches);

const theme = computed(() => {
  if (forcedTheme === 'light' || forcedTheme === 'dark') return forcedTheme;
  const pref = settings.settings.theme;
  return pref === 'system' ? (systemDark.value ? 'dark' : 'light') : pref;
});

watchEffect(() => {
  document.documentElement.dataset.theme = theme.value;
});

watchEffect(() => {
  const palette = isPalette(forcedPalette) ? forcedPalette : settings.settings.palette;
  // The default palette is the plain tokens: no attribute.
  if (palette === DEFAULT_PALETTE) delete document.documentElement.dataset.palette;
  else document.documentElement.dataset.palette = palette;
});

// The Mica backdrop and the window frame follow the chosen theme, not only Windows'.
watch(
  () => settings.settings.theme,
  (pref) => void useBackend().window.setTheme(pref === 'system' ? null : pref).catch(() => {}),
  { immediate: true },
);

watchEffect(() => {
  setLocale(isLocale(forcedLocale) ? forcedLocale : resolveLocale(settings.settings.locale));
});

onMounted(() => {
  media.addEventListener('change', onMedia);
  void session.start();
});

onBeforeUnmount(() => {
  media.removeEventListener('change', onMedia);
  connection.dispose();
});
</script>

<template>
  <div class="window">
    <TitleBar :show-settings="session.phase === 'ready'" @settings="ui.settingsOpen = true" />

    <OnboardingView v-if="session.phase === 'onboarding'" />

    <main v-else-if="session.phase === 'ready'" class="main">
      <div class="chart">
        <NoticeBanner />
        <MapView class="map-area" />
        <PlaceBar />
      </div>
      <StatusPanel class="panel" />
    </main>

    <p v-else class="loading" role="status">{{ t('app.loading') }}</p>

    <SettingsSheet v-if="session.phase === 'ready'" />
    <UpdateDialog v-if="session.phase !== 'loading'" />
  </div>
</template>

<style scoped>
.window {
  display: grid;
  grid-template-rows: var(--titlebar-height) 1fr;
  height: 100%;
}

.main {
  display: grid;
  grid-template-columns: minmax(0, 1fr) var(--panel-width);
  min-height: 0;
}

.chart {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}

.map-area {
  flex: 1;
}

.panel {
  min-height: 0;
  overflow: auto;
  border-left: 1px solid var(--rule);
  background: var(--paper);
}

.loading {
  display: grid;
  place-items: center;
  margin: 0;
  color: var(--ink-2);
  font-style: italic;
  background: var(--paper);
}

@media (max-width: 820px) {
  .main {
    grid-template-columns: minmax(0, 1fr) 280px;
  }
}
</style>
