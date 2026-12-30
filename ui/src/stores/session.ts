import { defineStore } from 'pinia';
import { ref } from 'vue';
import { isAppError, type Account, type AppError } from '@/backend';
import { useBackend } from '@/backend/instance';
import { useCatalog } from './catalog';
import { useConnection } from './connection';
import { useSettings } from './settings';
import { useUi } from './ui';
import { useUpdates } from './updates';

export type Phase = 'loading' | 'onboarding' | 'ready';

export const useSession = defineStore('session', () => {
  const phase = ref<Phase>('loading');
  const signInError = ref<AppError | null>(null);
  const signingIn = ref(false);
  const account = ref<Account>({ signedIn: false, keyKept: false });
  /** Signing in again with a new token, without losing anything. */
  const renewing = ref(false);
  /** Waiting for the user to copy a token. */
  const watching = ref(false);

  async function start() {
    const settings = useSettings();
    await settings.load();
    useUpdates().start();
    await useBackend().listen({
      onSettingsChanged: () => void settings.load(),
      onOpenSettings: () => {
        if (phase.value === 'ready') useUi().settingsOpen = true;
      },
    });
    account.value = await useBackend().account();
    if (!account.value.signedIn) {
      phase.value = 'onboarding';
      return;
    }
    await enter();
  }

  async function enter() {
    phase.value = 'ready';
    await Promise.all([useCatalog().load(), useConnection().init()]);
  }

  async function attempt(signIn: () => Promise<void>) {
    if (signingIn.value) return;
    signInError.value = null;
    signingIn.value = true;
    try {
      await signIn();
      watching.value = false;
      account.value = await useBackend().account();
      if (renewing.value) {
        renewing.value = false;
        useConnection().actionError = null;
        phase.value = 'ready';
      } else {
        await enter();
      }
    } catch (e) {
      signInError.value = isAppError(e) ? e : { code: 'internal', message: String(e) };
    } finally {
      signingIn.value = false;
    }
  }

  const signIn = (token: string, keepKey: boolean) => attempt(() => useBackend().signIn(token, keepKey));

  /** Opens Nord Account, then signs in as soon as a token is copied there. */
  async function openTokenPage(keepKey: () => boolean) {
    signInError.value = null;
    try {
      await useBackend().openTokenPage((w) => {
        if (phase.value !== 'onboarding') return;
        watching.value = w !== 'ended';
        if (w === 'copied') void attempt(() => useBackend().signInCopied(keepKey()));
      });
    } catch (e) {
      signInError.value = isAppError(e) ? e : { code: 'internal', message: String(e) };
    }
  }

  function renew() {
    signInError.value = null;
    renewing.value = true;
    useUi().settingsOpen = false;
    phase.value = 'onboarding';
  }

  function cancelRenewal() {
    void useBackend().stopTokenWatch();
    watching.value = false;
    renewing.value = false;
    phase.value = 'ready';
  }

  async function setKeyKept(keep: boolean) {
    await useBackend().setKeyKept(keep);
    account.value = await useBackend().account();
  }

  async function signOut() {
    const connection = useConnection();
    if (connection.isActive) await connection.disconnect();
    await useBackend().signOut();
    account.value = { signedIn: false, keyKept: false };
    await useSettings().load();
    phase.value = 'onboarding';
  }

  return {
    phase,
    signInError,
    signingIn,
    account,
    renewing,
    watching,
    start,
    signIn,
    openTokenPage,
    renew,
    cancelRenewal,
    setKeyKept,
    signOut,
  };
});
