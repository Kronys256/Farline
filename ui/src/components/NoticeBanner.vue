<script setup lang="ts">
import { PhWarningCircle } from '@phosphor-icons/vue';
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { useConnection } from '@/stores/connection';

/* One line above the map when something outside the app prevents connecting. */
const { t } = useI18n();
const connection = useConnection();
const app = __BRAND__.name;

const message = computed(() => {
  if (connection.serviceError) return t(`error.${connection.serviceError.code}`, { app });
  const conflict = connection.report.conflict;
  if (conflict) return t(`conflict.${conflict}`, { app });
  return '';
});
</script>

<template>
  <div v-if="message" class="notice" role="status">
    <PhWarningCircle :size="18" aria-hidden="true" />
    <p>{{ message }}</p>
  </div>
</template>

<style scoped>
.notice {
  display: flex;
  gap: var(--space-3);
  align-items: flex-start;
  margin: var(--space-3) var(--space-3) 0;
  padding: var(--space-3) var(--space-4);
  border: 1px solid color-mix(in srgb, var(--carmine) 35%, var(--rule));
  border-radius: var(--radius-md);
  background: color-mix(in srgb, var(--carmine) 8%, var(--panel));
  font-size: var(--text-sm);
}

.notice :deep(svg) {
  flex: none;
  margin-top: 1px;
  color: var(--carmine);
}

.notice p {
  margin: 0;
  max-width: 72ch;
}
</style>
