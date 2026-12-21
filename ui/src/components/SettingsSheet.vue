<script setup lang="ts">
import { PhX } from '@phosphor-icons/vue';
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
import { computed, nextTick, onMounted, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import type { LaunchConnection, LocalePreference, ShortcutKind, Shortcuts, ThemePreference } from '@/backend';
import { useBackend } from '@/backend/instance';
import { LANGUAGES } from '@/i18n';
import { parseDnsList } from '@/lib/dns';
import { PALETTES, type PaletteId } from '@/lib/palettes';
import { useSession } from '@/stores/session';
import { useSettings } from '@/stores/settings';
import { useUi } from '@/stores/ui';
import { useUpdates } from '@/stores/updates';

const { t } = useI18n();
const ui = useUi();
const store = useSettings();
const session = useSession();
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

const themes: { value: ThemePreference; label: string }[] = [
  { value: 'system', label: 'settings.themeSystem' },
  { value: 'light', label: 'settings.themeLight' },
  { value: 'dark', label: 'settings.themeDark' },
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
            <PhX :size="16" />
          </DialogClose>
        </header>
        <DialogDescription class="sr-only">{{ t('settings.title') }}</DialogDescription>

        <div class="sheet-body">
          <section>
            <h2 class="eyebrow">{{ t('settings.protection') }}</h2>

            <div class="setting">
              <div class="text">
                <label for="kill-switch">{{ t('settings.killSwitch') }}</label>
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
                <label for="allow-lan">{{ t('settings.allowLan') }}</label>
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
              <legend>{{ t('settings.dns') }}</legend>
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
            <h2 class="eyebrow">{{ t('settings.servers') }}</h2>
            <div class="setting">
              <div class="text">
                <label for="hide-virtual">{{ t('settings.hideVirtual') }}</label>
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
            <h2 class="eyebrow">{{ t('settings.app') }}</h2>
            <div class="setting">
              <label for="autostart">{{ t('settings.autostart') }}</label>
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
              <label for="launch">{{ t('settings.connectOnLaunch') }}</label>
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
                <label for="notifications">{{ t('settings.notifications') }}</label>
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
                <label for="check-updates">{{ t('settings.checkUpdates') }}</label>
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
              <button class="btn btn-quiet check" type="button" :disabled="updates.checking" @click="updates.check(true)">
                {{ updates.checking ? t('settings.checking') : t('settings.checkNow') }}
              </button>
              <span v-if="updates.lastCheck" class="hint" role="status">
                {{ updates.lastCheck === 'upToDate' ? t('settings.upToDate') : t('settings.checkFailed') }}
              </span>
            </div>

            <template v-if="shortcuts">
              <div class="setting">
                <label for="desktop-shortcut">{{ t('settings.desktopShortcut') }}</label>
                <SwitchRoot
                  id="desktop-shortcut"
                  class="switch"
                  :model-value="shortcuts.desktop"
                  @update:model-value="(v: boolean) => setShortcut('desktop', v)"
                >
                  <SwitchThumb class="thumb" />
                </SwitchRoot>
              </div>
              <div class="setting">
                <label for="start-menu-shortcut">{{ t('settings.startMenuShortcut') }}</label>
                <SwitchRoot
                  id="start-menu-shortcut"
                  class="switch"
                  :model-value="shortcuts.startMenu"
                  @update:model-value="(v: boolean) => setShortcut('startMenu', v)"
                >
                  <SwitchThumb class="thumb" />
                </SwitchRoot>
              </div>
              <p v-if="shortcutError" class="error" role="alert">{{ t('settings.shortcutFailed') }}</p>
            </template>

            <div class="setting">
              <span id="theme-label">{{ t('settings.theme') }}</span>
              <RadioGroupRoot
                class="segments"
                aria-labelledby="theme-label"
                orientation="horizontal"
                :model-value="s.theme"
                @update:model-value="(v) => store.update({ theme: v as ThemePreference })"
              >
                <RadioGroupItem v-for="o in themes" :key="o.value" :value="o.value" class="segment">
                  {{ t(o.label) }}
                </RadioGroupItem>
              </RadioGroupRoot>
            </div>

            <div class="setting">
              <span id="palette-label">{{ t('settings.palette') }}</span>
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
              <label for="locale">{{ t('settings.language') }}</label>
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
            <h2 class="eyebrow">{{ t('settings.account') }}</h2>
            <p class="hint">{{ t('settings.signOutHint') }}</p>
            <p v-if="confirmSignOut" class="confirm">{{ t('settings.signOutConfirm') }}</p>
            <button class="btn" :class="{ danger: confirmSignOut }" type="button" @click="signOut">
              {{ t('settings.signOut') }}
            </button>
          </section>

          <section class="about">
            <h2 class="eyebrow">{{ t('settings.about') }}</h2>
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
  background: rgb(15 20 28 / 0.28);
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
  width: min(400px, 100vw);
  border-left: 1px solid var(--rule-2);
  background: var(--paper);
  color: var(--ink);
  font-family: var(--font-serif);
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
  font-size: var(--text-xl);
  font-weight: 500;
}

.sheet-body {
  flex: 1;
  overflow: auto;
  padding: 0 var(--space-5) var(--space-6);
}

.sheet section {
  padding: var(--space-4) 0;
  border-bottom: 1px solid var(--rule);
}

.sheet section:last-child {
  border-bottom: 0;
}

.sheet h2 {
  margin: 0 0 var(--space-3);
  font-weight: 400;
}

.sheet .setting {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-4);
  margin: 0 0 var(--space-3);
  padding: 0;
  border: 0;
}

.sheet .setting.stacked {
  display: block;
}

/* Depends on the setting above it. */
.sheet .setting.sub {
  margin-top: calc(-1 * var(--space-1));
  padding-left: var(--space-4);
  border-left: 1px solid var(--rule-2);
  font-size: var(--text-sm);
}

.sheet legend {
  margin-bottom: var(--space-2);
  padding: 0;
}

.sheet .text label {
  display: block;
}

.sheet .hint {
  margin: var(--space-1) 0 0;
  font-size: var(--text-sm);
  color: var(--ink-2);
}

.sheet .hint.block {
  display: block;
  margin-top: 0;
}

.sheet .switch {
  position: relative;
  flex: none;
  width: 40px;
  height: 22px;
  padding: 0;
  border: 1px solid var(--ink-2);
  border-radius: 11px;
  background: var(--surface);
  transition: background-color var(--duration-fast) var(--ease-out);
}

.sheet .switch[data-state='checked'] {
  border-color: var(--ink);
  background: var(--ink);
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
  background: var(--paper);
}

.sheet .radios {
  display: grid;
  gap: var(--space-2);
}

.sheet .radio {
  display: flex;
  gap: var(--space-3);
  align-items: flex-start;
  cursor: pointer;
}

.sheet .dot {
  flex: none;
  width: 18px;
  height: 18px;
  margin-top: 2px;
  padding: 0;
  border: 1.5px solid var(--ink-2);
  border-radius: 50%;
  background: var(--paper);
}

.sheet .dot[data-state='checked'] {
  border-color: var(--ink);
  background: radial-gradient(var(--ink) 0 4px, transparent 4.5px);
}

.sheet .dns {
  margin-top: var(--space-3);
  font-size: var(--text-sm);
}

.sheet .segments {
  display: inline-flex;
  border: 1px solid var(--rule-2);
  border-radius: var(--radius-sm);
  overflow: hidden;
}

.sheet .segment {
  min-height: 30px;
  padding: 0 var(--space-3);
  border: 0;
  background: transparent;
  font-size: var(--text-sm);
}

.sheet .segment + .segment {
  border-left: 1px solid var(--rule-2);
}

.sheet .segment[data-state='checked'] {
  background: var(--ink);
  color: var(--paper);
}

.sheet .select {
  width: auto;
  min-width: 11rem;
  min-height: 30px;
  padding: 0 var(--space-2);
  font-size: var(--text-sm);
  cursor: pointer;
}

.sheet .swatches {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: var(--space-2);
}

.sheet .swatch {
  width: 22px;
  height: 22px;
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

.sheet .btn.check {
  margin-top: 0;
  min-height: 28px;
  padding: 0;
  text-decoration: underline;
  text-underline-offset: 3px;
}

.sheet .confirm {
  margin: var(--space-3) 0 var(--space-2);
  font-size: var(--text-sm);
}

.sheet .btn.danger {
  border-color: var(--carmine);
  background: var(--carmine);
  color: var(--on-carmine);
}

.sheet .btn {
  margin-top: var(--space-3);
}

.sheet .error {
  margin: var(--space-2) 0 0;
  color: var(--carmine);
  font-size: var(--text-sm);
}

.sheet .about p {
  margin: 0 0 var(--space-2);
}

.sheet .version {
  margin-left: var(--space-2);
  font-size: var(--text-sm);
  color: var(--ink-2);
}
</style>
