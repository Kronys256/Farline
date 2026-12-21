<script setup lang="ts">
import { PhGearSix } from '@phosphor-icons/vue';
import { useI18n } from 'vue-i18n';
import { useBackend } from '@/backend/instance';

defineProps<{ showSettings: boolean }>();
defineEmits<{ settings: [] }>();

const { t } = useI18n();
const win = useBackend().window;
const app = __BRAND__.name;
</script>

<template>
  <header class="titlebar" data-tauri-drag-region>
    <div class="brand" data-tauri-drag-region>
      <svg class="mark" width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
        <circle cx="8" cy="8" r="4.6" />
        <path d="M8 0.5v15M0.5 8h15" />
      </svg>
      <span class="name" data-tauri-drag-region>{{ app }}</span>
    </div>

    <div class="actions">
      <button
        v-if="showSettings"
        class="chrome-btn"
        type="button"
        :aria-label="t('titlebar.settings')"
        :title="t('titlebar.settings')"
        @click="$emit('settings')"
      >
        <PhGearSix :size="16" />
      </button>
      <span v-if="showSettings" class="sep" aria-hidden="true" />
      <button class="chrome-btn" type="button" :aria-label="t('titlebar.minimize')" :title="t('titlebar.minimize')" @click="win.minimize()">
        <svg class="glyph" width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5.5h10" /></svg>
      </button>
      <button class="chrome-btn" type="button" :aria-label="t('titlebar.maximize')" :title="t('titlebar.maximize')" @click="win.toggleMaximize()">
        <svg class="glyph" width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><rect x="0.5" y="0.5" width="9" height="9" /></svg>
      </button>
      <button class="chrome-btn close" type="button" :aria-label="t('titlebar.close')" :title="t('titlebar.close')" @click="win.close()">
        <svg class="glyph" width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M0.5 0.5l9 9M9.5 0.5l-9 9" /></svg>
      </button>
    </div>
  </header>
</template>

<style scoped>
.titlebar {
  display: flex;
  align-items: stretch;
  justify-content: space-between;
  height: var(--titlebar-height);
  border-bottom: 1px solid var(--rule);
  background: var(--chrome);
  -webkit-app-region: drag;
}

.brand {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding-left: var(--space-3);
}

.name {
  font-family: var(--font-display);
  font-size: var(--text-lg);
  line-height: 1;
}

.mark {
  fill: none;
  stroke: var(--balise-text);
  stroke-width: 1.6;
}

.actions {
  display: flex;
  align-items: stretch;
  -webkit-app-region: no-drag;
}

.chrome-btn {
  display: grid;
  place-items: center;
  width: 46px;
  border: 0;
  background: transparent;
  color: var(--ink);
}

.chrome-btn .glyph {
  fill: none;
  stroke: currentColor;
  stroke-width: 1;
}

.chrome-btn:hover {
  background: color-mix(in srgb, var(--ink) 9%, transparent);
}

.chrome-btn.close:hover {
  background: #c42b1c;
  color: #fff;
}

.chrome-btn:focus-visible {
  outline-offset: -2px;
}

.sep {
  width: 1px;
  margin: 8px 4px;
  background: var(--rule-2);
}
</style>
