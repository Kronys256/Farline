<script setup lang="ts">
/*
 * Two dialogs over the window: a newer release with every change since this
 * version (install now or later), and "What's new" after an update, with
 * every release since the one last seen.
 */
import { DialogContent, DialogDescription, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from 'reka-ui';
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import type { Release } from '@/lib/changelog';
import { useUpdates } from '@/stores/updates';

const { t, te, locale } = useI18n();
const updates = useUpdates();
const app = __BRAND__.name;

const mode = computed<'offer' | 'news' | null>(() =>
  updates.offerOpen ? 'offer' : updates.newsOpen ? 'news' : null,
);
const releases = computed<Release[]>(() => (mode.value === 'offer' ? updates.offered : updates.news));

const open = computed({
  get: () => mode.value !== null,
  set: (v: boolean) => {
    if (v) return;
    if (mode.value === 'offer' && !updates.installing) updates.putOff();
    else if (mode.value === 'news') updates.closeNews();
  },
});

const GROUPS: Record<string, string> = {
  added: 'update.groups.added',
  changed: 'update.groups.changed',
  fixed: 'update.groups.fixed',
  removed: 'update.groups.removed',
  security: 'update.groups.security',
  deprecated: 'update.groups.deprecated',
  'known limitations': 'update.groups.known',
};

function groupTitle(title: string): string {
  const key = GROUPS[title.toLowerCase()];
  return key && te(key) ? t(key) : title;
}

function releaseDate(date?: string): string {
  if (!date || !/^\d{4}-\d{2}-\d{2}$/.test(date)) return '';
  return new Intl.DateTimeFormat(locale.value, { dateStyle: 'long' }).format(new Date(`${date}T12:00:00`));
}

const percent = computed(() => {
  const p = updates.progress;
  if (p?.kind !== 'downloading' || !p.total) return null;
  return Math.min(100, Math.round((p.done / p.total) * 100));
});

const progressText = computed(() => {
  const p = updates.progress;
  if (!p) return '';
  if (p.kind === 'installing') return t('update.installing');
  return percent.value === null ? t('update.downloadingUnknown') : t('update.downloading', { percent: `${percent.value} %` });
});
</script>

<template>
  <DialogRoot v-model:open="open">
    <DialogPortal>
      <DialogOverlay class="update-overlay" />
      <DialogContent
        class="update"
        @escape-key-down="(e) => updates.installing && e.preventDefault()"
        @pointer-down-outside="(e) => e.preventDefault()"
      >
        <header class="head">
          <p class="eyebrow">{{ mode === 'offer' ? t('update.eyebrow') : t('update.newsEyebrow') }}</p>
          <DialogTitle class="title">
            {{
              mode === 'offer'
                ? t('update.available', { version: updates.available?.version ?? '' })
                : t('update.newsTitle', { app, version: updates.current })
            }}
          </DialogTitle>
          <DialogDescription class="sub">
            {{
              mode === 'offer'
                ? t('update.current', { version: updates.available?.currentVersion || updates.current })
                : t('update.newsIntro', { n: releases.length })
            }}
          </DialogDescription>
        </header>

        <div class="releases">
          <section v-for="r in releases" :key="r.version" class="release">
            <h3 class="release-head">
              <span>{{ t('update.version', { version: r.version }) }}</span>
              <span v-if="releaseDate(r.date)" class="date">{{ releaseDate(r.date) }}</span>
            </h3>
            <template v-for="g in r.groups" :key="g.title">
              <h4 class="group">{{ groupTitle(g.title) }}</h4>
              <ul>
                <li v-for="(item, i) in g.items" :key="i">
                  <template v-for="(s, j) in item" :key="j">
                    <code v-if="s.code">{{ s.text }}</code>
                    <strong v-else-if="s.strong">{{ s.text }}</strong>
                    <template v-else>{{ s.text }}</template>
                  </template>
                </li>
              </ul>
            </template>
          </section>
          <p v-if="!releases.length" class="sub">{{ t('update.noNotes') }}</p>
        </div>

        <footer class="foot">
          <template v-if="mode === 'offer'">
            <p class="note">{{ t(updates.available?.installable ? 'update.note' : 'update.noteLinux') }}</p>
            <div v-if="updates.progress" class="progress" role="status">
              <div
                class="bar"
                role="progressbar"
                :aria-valuenow="percent ?? undefined"
                aria-valuemin="0"
                aria-valuemax="100"
                :aria-label="progressText"
              >
                <span :style="{ width: `${percent ?? 100}%` }" :class="{ busy: percent === null }" />
              </div>
              <span class="num">{{ progressText }}</span>
            </div>
            <p v-if="updates.failed" class="error" role="alert">{{ t('update.failed') }}</p>
            <div class="actions">
              <button class="btn btn-quiet" type="button" :disabled="updates.installing" @click="updates.putOff()">
                {{ t('update.later') }}
              </button>
              <button class="btn btn-primary" type="button" :disabled="updates.installing" @click="updates.install()">
                {{ t(updates.available?.installable ? 'update.install' : 'update.download') }}
              </button>
            </div>
          </template>
          <div v-else class="actions">
            <button class="btn btn-primary" type="button" @click="updates.closeNews()">{{ t('update.gotIt') }}</button>
          </div>
        </footer>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>

<style>
.update-overlay {
  position: fixed;
  inset: var(--titlebar-height) 0 0;
  z-index: 50;
  background: rgb(15 20 28 / 0.36);
  animation: fade var(--duration-base) var(--ease-out);
}

.update {
  position: fixed;
  top: calc(50% + var(--titlebar-height) / 2);
  left: 50%;
  z-index: 51;
  display: flex;
  flex-direction: column;
  width: min(560px, calc(100vw - 2 * var(--space-5)));
  max-height: calc(100vh - var(--titlebar-height) - 2 * var(--space-5));
  border: 1px solid var(--rule-2);
  border-radius: var(--radius-lg);
  background: var(--panel);
  color: var(--ink);
  font-family: var(--font-ui);
  box-shadow: var(--shadow);
  transform: translate(-50%, -50%);
}

.update:focus {
  outline: none;
}

.update .head {
  padding: var(--space-5) var(--space-5) var(--space-3);
  border-bottom: 1px solid var(--rule);
}

.update .eyebrow {
  margin: 0 0 var(--space-1);
}

.update .title {
  margin: 0;
  font-family: var(--font-display);
  font-size: var(--text-xl);
  font-weight: 400;
}

.update .sub {
  margin: var(--space-1) 0 0;
  color: var(--ink-2);
  font-size: var(--text-sm);
}

.update .releases {
  flex: 1;
  overflow: auto;
  padding: var(--space-2) var(--space-5) var(--space-4);
}

.update .release + .release {
  border-top: 1px solid var(--rule);
}

.update .release-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--space-3);
  margin: var(--space-4) 0 var(--space-2);
  font-family: var(--font-display);
  font-size: var(--text-lg);
  font-weight: 400;
}

.update .date {
  font-size: var(--text-sm);
  font-weight: 400;
  color: var(--ink-2);
}

.update .group {
  margin: var(--space-3) 0 var(--space-1);
  font-size: var(--text-sm);
  font-weight: 600;
  color: var(--ink-2);
}

.update ul {
  margin: 0;
  padding-left: 1.1em;
  font-size: var(--text-sm);
  line-height: 1.5;
}

.update li + li {
  margin-top: var(--space-1);
}

.update code {
  font-family: var(--font-mono);
  font-size: 0.92em;
}

.update .foot {
  padding: var(--space-3) var(--space-5) var(--space-4);
  border-top: 1px solid var(--rule);
}

.update .note {
  margin: 0 0 var(--space-3);
  font-size: var(--text-sm);
  color: var(--ink-2);
}

.update .progress {
  display: grid;
  gap: var(--space-1);
  margin-bottom: var(--space-3);
  font-size: var(--text-sm);
}

.update .bar {
  height: 4px;
  overflow: hidden;
  border-radius: 2px;
  background: var(--surface);
}

.update .bar span {
  display: block;
  height: 100%;
  background: var(--balise);
  transition: width var(--duration-base) var(--ease-out);
}

.update .bar span.busy {
  opacity: 0.6;
}

.update .error {
  margin: 0 0 var(--space-3);
  color: var(--carmine);
  font-size: var(--text-sm);
}

.update .actions {
  display: flex;
  justify-content: flex-end;
  gap: var(--space-2);
}
</style>
