import { defineStore } from 'pinia';
import { computed, ref, shallowRef } from 'vue';
import { isAppError, type UpdateInfo, type UpdateProgress } from '@/backend';
import { useBackend } from '@/backend/instance';
import { parseChangelog, releasesBetween, type Release } from '@/lib/changelog';
import { compareVersions } from '@/lib/version';
import { useSettings } from '@/stores/settings';

const CHECK_EVERY_MS = 6 * 60 * 60 * 1000;
// Out of the way of the start; right away in the browser mock.
const FIRST_CHECK_MS = __MOCK__ ? 300 : 8_000;

/**
 * Updates: the dialog offering a newer release (with every change since this
 * version), and "What's new" once the app runs a version the user has not
 * seen yet (every release since the last one seen).
 */
export const useUpdates = defineStore('updates', () => {
  const settings = useSettings();
  const current = __VERSION__;

  const available = shallowRef<UpdateInfo>();
  /** Versions the user put off during this run: not offered again until restart. */
  const later = new Set<string>();
  const offerOpen = ref(false);
  const progress = shallowRef<UpdateProgress>();
  const installing = ref(false);
  const failed = ref(false);
  const checking = ref(false);
  /** Result of the last check asked from the settings. */
  const lastCheck = ref<'upToDate' | 'failed' | null>(null);

  const newsOpen = ref(false);
  const news = shallowRef<Release[]>([]);

  const offered = computed<Release[]>(() => {
    const info = available.value;
    if (!info) return [];
    return releasesBetween(parseChangelog(info.notes ?? ''), info.currentVersion || current, info.version);
  });

  async function check(manual = false): Promise<void> {
    if (checking.value || (!manual && !settings.settings.checkUpdates)) return;
    checking.value = true;
    lastCheck.value = null;
    try {
      const info = await useBackend().checkUpdate();
      available.value = info ?? undefined;
      if (info && (manual || !later.has(info.version))) {
        failed.value = false;
        offerOpen.value = true;
      } else if (manual) {
        lastCheck.value = 'upToDate';
      }
    } catch {
      if (manual) lastCheck.value = 'failed';
    } finally {
      checking.value = false;
    }
  }

  function putOff() {
    if (available.value) later.add(available.value.version);
    offerOpen.value = false;
  }

  async function install() {
    if (installing.value) return;
    if (available.value && !available.value.installable) {
      failed.value = false;
      try {
        await useBackend().openReleasePage();
        putOff();
      } catch {
        failed.value = true;
      }
      return;
    }
    installing.value = true;
    failed.value = false;
    try {
      await useBackend().installUpdate((p) => (progress.value = p));
      // On Windows the installer closes the app; nothing else happens here.
    } catch (e) {
      failed.value = true;
      if (!isAppError(e)) console.warn(e);
    } finally {
      installing.value = false;
      progress.value = undefined;
    }
  }

  /** Called once settings are loaded. */
  function start() {
    const seen = settings.settings.lastSeenVersion;
    if (!seen) {
      // First run: nothing is new yet.
      void settings.update({ lastSeenVersion: current });
    } else if (compareVersions(current, seen) > 0) {
      news.value = releasesBetween(parseChangelog(__CHANGELOG__), seen, current);
      if (news.value.length) newsOpen.value = true;
      else void settings.update({ lastSeenVersion: current });
    }
    setTimeout(() => void check(), FIRST_CHECK_MS);
    setInterval(() => void check(), CHECK_EVERY_MS);
  }

  function closeNews() {
    newsOpen.value = false;
    void settings.update({ lastSeenVersion: current });
  }

  return {
    current,
    available,
    offered,
    offerOpen,
    progress,
    installing,
    failed,
    checking,
    lastCheck,
    news,
    newsOpen,
    check,
    putOff,
    install,
    start,
    closeNews,
  };
});
