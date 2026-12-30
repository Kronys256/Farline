<script setup lang="ts">
import { Monitor, Moon, Sun, X } from '@lucide/vue';
import {
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
  RadioGroupItem,
  RadioGroupRoot,
  SwitchRoot,
  SwitchThumb,
} from 'reka-ui';
import { computed, nextTick, onMounted, ref, watch, type Component } from 'vue';
import { useI18n } from 'vue-i18n';
import type { LaunchConnection, LocalePreference, PlaceKey, ShortcutKind, Shortcuts, ThemePreference } from '@/backend';
import { useBackend } from '@/backend/instance';
import { LANGUAGES } from '@/i18n';
import { parseDnsList } from '@/lib/dns';
import { PALETTES, type PaletteId } from '@/lib/palettes';
import { platformKey } from '@/lib/platform';
import type { Place } from '@/lib/search';
import { useCatalog } from '@/stores/catalog';
import { useSession } from '@/stores/session';
import { useSettings } from '@/stores/settings';
import { useUi } from '@/stores/ui';
import { useUpdates } from '@/stores/updates';

const { t, te, locale } = useI18n();
const ui = useUi();
const store = useSettings();
const session = useSession();
const catalog = useCatalog();
const updates = useUpdates();
const app = __BRAND__.name;
const version = __VERSION__;

const s = computed(() => store.settings);

// The choice shows at once; a custom choice is only saved with a valid
// address, and Nord's DNS stays in use until then.
const dnsKind = ref<'nord' | 'custom'>(s.value.dns.kind);
const dnsText = ref(s.value.dns.kind === 'custom' ? s.value.dns.servers.join(', ') : '');
const dnsError = ref('');
const dnsInput = ref<HTMLInputElement>();
const dnsPending = computed(() => dnsKind.value === 'custom' && s.value.dns.kind === 'nord');

watch(dnsKind, (kind) => {
  dnsError.value = '';
  if (kind === 'nord') void store.update({ dns: { kind: 'nord' } });
  else if (dnsText.value.trim()) commitDns();
  else void nextTick(() => dnsInput.value?.focus());
});

function commitDns() {
  const parsed = parseDnsList(dnsText.value);
  if (!parsed.ok) {
    dnsError.value = parsed.invalid ? t('settings.dnsInvalid', { value: parsed.invalid }) : '';
    return;
  }
  dnsError.value = '';
  void store.update({ dns: { kind: 'custom', servers: parsed.servers } });
}

const label = (p: Place) =>
  p.kind === 'country' ? p.label : `${p.label} (${catalog.index?.byKey.get(`country:${p.country.id}`)?.label ?? p.country.name})`;

/** Quick connect: the favourites (the way to choose a city), then every country. */
const preferredChoices = computed(() => {
  const places = (keys: PlaceKey[]) => keys.map((k) => catalog.place(k)).filter((p): p is Place => !!p);
  const { preferred, favorites } = s.value;
  const saved = preferred && !preferred.startsWith('country:') && !favorites.includes(preferred) ? [preferred] : [];
  return {
    favorites: places([...saved, ...favorites.filter((k) => !k.startsWith('country:'))]),
    countries: places((catalog.catalog?.countries ?? []).map((c): PlaceKey => `country:${c.id}`)).sort((a, b) =>
      a.label.localeCompare(b.label, locale.value),
    ),
  };
});

const keyBusy = ref(false);
const keyError = ref(false);

async function setKeyKept(keep: boolean) {
  keyError.value = false;
  keyBusy.value = true;
  try {
    await session.setKeyKept(keep);
  } catch {
    keyError.value = true;
  } finally {
    keyBusy.value = false;
  }
}

const confirmSignOut = ref(false);
watch(
  () => ui.settingsOpen,
  (open) => {
    if (!open) confirmSignOut.value = false;
  },
);

async function signOut() {
  if (!confirmSignOut.value) {
    confirmSignOut.value = true;
    return;
  }
  ui.settingsOpen = false;
  await session.signOut();
}

const themes: { value: ThemePreference; label: string; icon: Component }[] = [
  { value: 'system', label: 'settings.themeSystem', icon: Monitor },
  { value: 'light', label: 'settings.themeLight', icon: Sun },
  { value: 'dark', label: 'settings.themeDark', icon: Moon },
];
// Each language is named in itself, so anyone can find theirs.
const languages = LANGUAGES;

const launches: { value: LaunchConnection; label: string }[] = [
  { value: 'off', label: 'settings.launchOff' },
  { value: 'quick', label: 'settings.launchQuick' },
  { value: 'last', label: 'settings.launchLast' },
];

// The shortcuts are files of this Windows user, not settings: read them each
// time the sheet opens (the user may have deleted one by hand).
const shortcuts = ref<Shortcuts>();
const shortcutError = ref(false);

async function readShortcuts() {
  try {
    shortcuts.value = await useBackend().shortcuts();
  } catch {
    shortcuts.value = undefined;
  }
}

async function setShortcut(kind: ShortcutKind, enabled: boolean) {
  shortcutError.value = false;
  try {
    shortcuts.value = await useBackend().setShortcut(kind, enabled);
  } catch {
    shortcutError.value = true;
    await readShortcuts();
  }
}

onMounted(readShortcuts);
watch(
  () => ui.settingsOpen,
  (open) => {
    if (open) void readShortcuts();
  },
);
</script>

<template>
  <DialogRoot v-model:open="ui.settingsOpen">
    <DialogPortal>
      <DialogOverlay class="sheet-overlay" />
      <DialogContent class="sheet">
        <header class="sheet-head">
          <DialogTitle class="sheet-title">{{ t('settings.title') }}</DialogTitle>
          <DialogClose class="btn btn-quiet btn-icon" :aria-label="t('settings.close')">
            <X :size="16" />
          </DialogClose>
        </header>
        <DialogDescription class="sr-only">{{ t('settings.title') }}</DialogDescription>

        <div class="sheet-body">
          <section>
            <h2 class="section-title">{{ t('settings.protection') }}</h2>

            <div class="setting">
              <div class="text">
                <label for="kill-switch" class="label">{{ t('settings.killSwitch') }}</label>
                <p class="hint">{{ t('settings.killSwitchHint') }}</p>
              </div>
              <SwitchRoot
                id="kill-switch"
                class="switch"
                :model-value="s.killSwitch"
                @update:model-value="(v: boolean) => store.update({ killSwitch: v })"
              >
                <SwitchThumb class="thumb" />
              </SwitchRoot>
            </div>

            <div class="setting">
              <div class="text">
                <label for="allow-lan" class="label">{{ t('settings.allowLan') }}</label>
                <p class="hint">{{ t('settings.allowLanHint') }}</p>
              </div>
              <SwitchRoot
                id="allow-lan"
                class="switch"
                :model-value="s.allowLan"
                @update:model-value="(v: boolean) => store.update({ allowLan: v })"
              >
                <SwitchThumb class="thumb" />
              </SwitchRoot>
            </div>

            <fieldset class="setting stacked">
              <legend class="label">{{ t('settings.dns') }}</legend>
              <RadioGroupRoot v-model="dnsKind" class="radios" :aria-label="t('settings.dns')">
                <label class="radio">
                  <RadioGroupItem value="nord" class="dot" />
                  <span>
                    {{ t('settings.dnsNord') }}
                    <span class="hint block">{{ t('settings.dnsNordHint') }}</span>
                  </span>
                </label>
                <label class="radio">
                  <RadioGroupItem value="custom" class="dot" />
                  <span>
                    {{ t('settings.dnsCustom') }}
                    <span class="hint block">{{ t('settings.dnsCustomHint') }}</span>
                  </span>
                </label>
              </RadioGroupRoot>
              <input
                v-if="dnsKind === 'custom'"
                ref="dnsInput"
                v-model="dnsText"
                class="field mono dns"
                placeholder="9.9.9.9, 149.112.112.112"
                :aria-label="t('settings.dnsCustom')"
                :aria-invalid="!!dnsError"
                spellcheck="false"
                @change="commitDns"
              />
              <p v-if="dnsError" class="error" role="alert">{{ dnsError }}</p>
              <p v-else-if="dnsPending" class="hint">{{ t('settings.dnsPending') }}</p>
            </fieldset>
          </section>

          <section>
            <h2 class="section-title">{{ t('settings.servers') }}</h2>
            <div class="setting">
              <div class="text">
                <label for="preferred" class="label">{{ t('settings.preferred') }}</label>
                <p class="hint">{{ t('settings.preferredHint') }}</p>
              </div>
              <select
                id="preferred"
                class="field select"
                :value="catalog.preferred?.key ?? ''"
                @change="(e) => store.update({ preferred: ((e.target as HTMLSelectElement).value || null) as PlaceKey | null })"
              >
                <option value="">{{ t('settings.preferredFastest') }}</option>
                <optgroup v-if="preferredChoices.favorites.length" :label="t('place.favorites')">
                  <option v-for="p in preferredChoices.favorites" :key="p.key" :value="p.key">{{ label(p) }}</option>
                </optgroup>
                <optgroup :label="t('countries.title')">
                  <option v-for="p in preferredChoices.countries" :key="p.key" :value="p.key">{{ p.label }}</option>
                </optgroup>
              </select>
            </div>
            <div class="setting">
              <div class="text">
                <label for="hide-virtual" class="label">{{ t('settings.hideVirtual') }}</label>
                <p class="hint">{{ t('settings.hideVirtualHint') }}</p>
              </div>
              <SwitchRoot
                id="hide-virtual"
                class="switch"
                :model-value="s.hideVirtual"
                @update:model-value="(v: boolean) => store.update({ hideVirtual: v })"
              >
                <SwitchThumb class="thumb" />
              </SwitchRoot>
            </div>
          </section>

          <section>
            <h2 class="section-title">{{ t('settings.app') }}</h2>
            <div class="setting">
              <label for="autostart" class="label">{{ t(platformKey('settings.autostart', te)) }}</label>
              <SwitchRoot
                id="autostart"
                class="switch"
                :model-value="s.autostart"
                @update:model-value="(v: boolean) => store.update({ autostart: v })"
              >
                <SwitchThumb class="thumb" />
              </SwitchRoot>
            </div>
            <div v-if="s.autostart" class="setting sub">
              <label for="start-minimized">{{ t('settings.startMinimized') }}</label>
              <SwitchRoot
                id="start-minimized"
                class="switch"
                :model-value="s.startMinimized"
                @update:model-value="(v: boolean) => store.update({ startMinimized: v })"
              >
                <SwitchThumb class="thumb" />
              </SwitchRoot>
            </div>

            <div class="setting">
              <label for="launch" class="label">{{ t('settings.connectOnLaunch') }}</label>
              <select
                id="launch"
                class="field select"
                :value="s.connectOnLaunch"
                @change="(e) => store.update({ connectOnLaunch: (e.target as HTMLSelectElement).value as LaunchConnection })"
              >
                <option v-for="o in launches" :key="o.value" :value="o.value">{{ t(o.label) }}</option>
              </select>
            </div>

            <div class="setting">
              <div class="text">
                <label for="notifications" class="label">{{ t('settings.notifications') }}</label>
                <p class="hint">{{ t('settings.notificationsHint') }}</p>
              </div>
              <SwitchRoot
                id="notifications"
                class="switch"
                :model-value="s.notifications"
                @update:model-value="(v: boolean) => store.update({ notifications: v })"
              >
                <SwitchThumb class="thumb" />
              </SwitchRoot>
            </div>

            <div class="setting">
              <div class="text">
                <label for="check-updates" class="label">{{ t('settings.checkUpdates') }}</label>
                <p class="hint">{{ t('settings.checkUpdatesHint') }}</p>
              </div>
              <SwitchRoot
                id="check-updates"
                class="switch"
                :model-value="s.checkUpdates"
                @update:model-value="(v: boolean) => store.update({ checkUpdates: v })"
              >
                <SwitchThumb class="thumb" />
              </SwitchRoot>
            </div>
            <div class="setting sub">
              <button class="btn check" type="button" :disabled="updates.checking" @click="updates.check(true)">
                {{ updates.checking ? t('settings.checking') : t('settings.checkNow') }}
              </button>
              <span v-if="updates.lastCheck" class="hint" role="status">
                {{ updates.lastCheck === 'upToDate' ? t('settings.upToDate') : t('settings.checkFailed') }}
              </span>
            </div>

            <template v-if="shortcuts">
              <div class="setting">
                <label for="desktop-shortcut" class="label">{{ t('settings.desktopShortcut') }}</label>
                <SwitchRoot
                  id="desktop-shortcut"
                  class="switch"
                  :model-value="shortcuts.desktop"
                  @update:model-value="(v: boolean) => setShortcut('desktop', v)"
                >
                  <SwitchThumb class="thumb" />
                </SwitchRoot>
              </div>
              <div v-if="shortcuts.startMenu !== null" class="setting">
                <label for="start-menu-shortcut" class="label">{{ t('settings.startMenuShortcut') }}</label>
                <SwitchRoot
                  id="start-menu-shortcut"
                  class="switch"
                  :model-value="shortcuts.startMenu ?? false"
                  @update:model-value="(v: boolean) => setShortcut('startMenu', v)"
                >
                  <SwitchThumb class="thumb" />
                </SwitchRoot>
              </div>
              <p v-if="shortcutError" class="error" role="alert">{{ t('settings.shortcutFailed') }}</p>
            </template>

          </section>

          <section>
            <h2 class="section-title">{{ t('settings.appearance') }}</h2>
            <div class="setting">
              <span id="palette-label" class="label">{{ t('settings.palette') }}</span>
              <RadioGroupRoot
                class="swatches"
                aria-labelledby="palette-label"
                orientation="horizontal"
                :model-value="s.palette"
                @update:model-value="(v) => store.update({ palette: v as PaletteId })"
              >
                <RadioGroupItem
                  v-for="p in PALETTES"
                  :key="p.id"
                  :value="p.id"
                  class="swatch"
                  :style="{ '--swatch': p.swatch }"
                  :aria-label="t(`palette.${p.id}`)"
                  :title="t(`palette.${p.id}`)"
                />
              </RadioGroupRoot>
            </div>

            <div class="setting">
              <span id="theme-label" class="label">{{ t('settings.theme') }}</span>
              <RadioGroupRoot
                class="segments"
                aria-labelledby="theme-label"
                orientation="horizontal"
                :model-value="s.theme"
                @update:model-value="(v) => store.update({ theme: v as ThemePreference })"
              >
                <RadioGroupItem
                  v-for="o in themes"
                  :key="o.value"
                  :value="o.value"
                  class="segment"
                  :aria-label="t(o.label)"
                  :title="t(o.label)"
                >
                  <component :is="o.icon" :size="16" aria-hidden="true" />
                </RadioGroupItem>
              </RadioGroupRoot>
            </div>

            <div class="setting">
              <label for="locale" class="label">{{ t('settings.language') }}</label>
              <select
                id="locale"
                class="field select"
                :value="s.locale"
                @change="(e) => store.update({ locale: (e.target as HTMLSelectElement).value as LocalePreference })"
              >
                <option value="system">{{ t('settings.languageSystem') }}</option>
                <option v-for="l in languages" :key="l.code" :value="l.code" :lang="l.code">{{ l.name }}</option>
              </select>
            </div>
          </section>

          <section>
            <h2 class="section-title">{{ t('settings.account') }}</h2>
            <div class="setting">
              <div class="text">
                <label for="keep-key" class="label">{{ t('settings.keepKey') }}</label>
                <p class="hint">{{ t('settings.keepKeyHint') }}</p>
              </div>
              <SwitchRoot
                id="keep-key"
                class="switch"
                :disabled="keyBusy"
                :model-value="session.account.keyKept"
                @update:model-value="setKeyKept"
              >
                <SwitchThumb class="thumb" />
              </SwitchRoot>
            </div>
            <p v-if="keyError" class="error" role="alert">{{ t('settings.keepKeyFailed') }}</p>
            <div class="setting">
              <p class="hint">{{ t('settings.renewHint') }}</p>
              <button class="btn check" type="button" @click="session.renew()">{{ t('settings.renewToken') }}</button>
            </div>
            <p class="hint forget">{{ t('settings.signOutHint') }}</p>
            <p v-if="confirmSignOut" class="confirm">{{ t('settings.signOutConfirm') }}</p>
            <button class="btn" :class="{ 'btn-danger': confirmSignOut }" type="button" @click="signOut">
              {{ t('settings.signOut') }}
            </button>
          </section>

          <section class="about">
            <h2 class="section-title">{{ t('settings.about') }}</h2>
            <p>
              <strong>{{ app }}</strong>
              <span class="num version">{{ t('settings.version', { version }) }}</span>
            </p>
            <p class="hint">{{ t('app.unofficial') }}</p>
            <p class="hint">{{ t('settings.license') }} {{ t('settings.privacy') }}</p>
          </section>
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>

<style>
.sheet-overlay {
  position: fixed;
  inset: var(--titlebar-height) 0 0;
  z-index: 40;
  background: rgb(10 8 6 / 0.32);
  animation: fade var(--duration-base) var(--ease-out);
}

.sheet {
  position: fixed;
  top: var(--titlebar-height);
  right: 0;
  bottom: 0;
  z-index: 41;
  display: flex;
  flex-direction: column;
  width: min(440px, 100vw);
  border-left: 1px solid var(--rule);
  background: var(--paper);
  color: var(--ink);
  font-family: var(--font-ui);
  font-size: var(--text-md);
  box-shadow: var(--shadow);
  animation: slide-in var(--duration-base) var(--ease-out);
}

.sheet:focus {
  outline: none;
}

@keyframes fade {
  from {
    opacity: 0;
  }
}

@keyframes slide-in {
  from {
    transform: translateX(24px);
    opacity: 0;
  }
}

.sheet-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: var(--space-4) var(--space-5) var(--space-2);
}

.sheet-title {
  margin: 0;
  font-family: var(--font-display);
  font-size: 1.75rem;
  font-weight: 400;
}

.sheet-body {
  flex: 1;
  overflow: auto;
  padding: 0 var(--space-5) var(--space-6);
}

.sheet section {
  padding: var(--space-3) 0 var(--space-2);
}

/* Lasso's section titles: serif, with a line under them. */
.sheet .section-title {
  margin: var(--space-2) 0 0;
  padding-bottom: var(--space-2);
  border-bottom: 1px solid var(--rule);
  font-family: var(--font-display);
  font-size: var(--text-lg);
  font-weight: 400;
}

/* One row per setting: the name and its explanation, the control on the right. */
.sheet .setting {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-4);
  margin: 0;
  padding: var(--space-3) 0;
  border: 0;
  border-bottom: 1px solid var(--rule);
}

.sheet .setting.stacked {
  display: block;
}

/* Depends on the setting above it. */
.sheet .setting.sub {
  justify-content: flex-start;
  padding-left: var(--space-4);
}

.sheet .label {
  font-weight: 600;
}

.sheet legend {
  float: left;
  width: 100%;
  margin-bottom: var(--space-2);
  padding: 0;
}

.sheet .text label {
  display: block;
}

.sheet .hint {
  margin: 2px 0 0;
  font-size: var(--text-sm);
  color: var(--ink-2);
}

.sheet .hint.block {
  display: block;
  margin-top: 0;
}

/* Switch: a pill, the accent when on. */
.sheet .switch {
  position: relative;
  flex: none;
  width: 40px;
  height: 22px;
  padding: 0;
  border: 1px solid var(--rule-2);
  border-radius: var(--radius-pill);
  background: var(--panel-3);
  transition:
    background-color var(--duration-fast) var(--ease-out),
    border-color var(--duration-fast) var(--ease-out);
}

.sheet .switch[data-state='checked'] {
  border-color: var(--accent-fill);
  background: var(--accent-fill);
}

.sheet .thumb {
  display: block;
  width: 16px;
  height: 16px;
  margin-left: 2px;
  border-radius: 50%;
  background: var(--ink-2);
  transition: transform var(--duration-fast) var(--ease-out);
}

.sheet .thumb[data-state='checked'] {
  transform: translateX(18px);
  background: var(--on-accent);
}

html[data-palette='arcenciel'] .sheet .switch[data-state='checked'] {
  border-color: transparent;
  background: var(--rainbow);
}

.sheet .forget {
  margin-top: var(--space-3);
}

.sheet .radios {
  display: grid;
  clear: both;
}

.sheet .radio {
  display: flex;
  gap: var(--space-3);
  align-items: flex-start;
  padding: var(--space-2) 0;
  cursor: pointer;
}

.sheet .dot {
  flex: none;
  width: 18px;
  height: 18px;
  margin-top: 1px;
  padding: 0;
  border: 1.5px solid var(--ink-2);
  border-radius: 50%;
  background: var(--panel-2);
}

.sheet .dot[data-state='checked'] {
  border-color: var(--accent-fill);
  background: radial-gradient(var(--accent-fill) 0 4px, transparent 4.5px);
}

.sheet .dns {
  margin-top: var(--space-2);
  font-family: var(--font-mono);
  font-size: var(--text-sm);
}

/* Segmented control (Lasso's theme picker). */
.sheet .segments {
  display: inline-flex;
  gap: 2px;
  padding: 3px;
  border: 1px solid var(--rule);
  border-radius: var(--radius-md);
  background: var(--panel-2);
}

.sheet .segment {
  display: grid;
  place-items: center;
  min-width: 40px;
  min-height: 28px;
  padding: 0 var(--space-2);
  border: 1px solid transparent;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--ink-2);
}

.sheet .segment:hover {
  color: var(--ink);
}

.sheet .segment[data-state='checked'] {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--balise-text);
}

.sheet .swatches {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: var(--space-2);
}

.sheet .swatch {
  width: 24px;
  height: 24px;
  padding: 0;
  border: 2px solid var(--paper);
  border-radius: 50%;
  background: var(--swatch);
  box-shadow: 0 0 0 1px var(--rule-2);
  cursor: pointer;
}

.sheet .swatch:hover {
  box-shadow: 0 0 0 1px var(--ink-2);
}

.sheet .swatch[data-state='checked'] {
  box-shadow: 0 0 0 2px var(--ink);
}

.sheet .select {
  width: auto;
  min-width: 11rem;
  cursor: pointer;
}

.sheet .btn.check {
  min-height: 30px;
  font-size: var(--text-sm);
}

.sheet .confirm {
  margin: var(--space-3) 0 var(--space-2);
}

.sheet section > .btn {
  margin-top: var(--space-3);
}

.sheet .error {
  margin: var(--space-2) 0 0;
  color: var(--carmine);
  font-size: var(--text-sm);
}

.sheet .about p {
  margin: var(--space-2) 0 0;
}

.sheet .about strong {
  font-family: var(--font-display);
  font-size: var(--text-lg);
  font-weight: 400;
}

.sheet .version {
  margin-left: var(--space-2);
  font-size: var(--text-xs);
  color: var(--ink-2);
}
</style>
