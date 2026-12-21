import { defineStore } from 'pinia';
import { ref } from 'vue';
import { isAppError, type AppError } from '@/backend';
import { useBackend } from '@/backend/instance';
import { useCatalog } from './catalog';
import { useConnection } from './connection';
import { useSettings } from './settings';
import { useUpdates } from './updates';

export type Phase = 'loading' | 'onboarding' | 'ready';

export const useSession = defineStore('session', () => {
  const phase = ref<Phase>('loading');
  const signInError = ref<AppError | null>(null);
  const signingIn = ref(false);

  async function start() {
    const settings = useSettings();
    await settings.load();
    useUpdates().start();
    if (!(await useBackend().hasToken())) {
      phase.value = 'onboarding';
      return;
    }
    await enter();
  }

  async function enter() {
    phase.value = 'ready';
    await Promise.all([useCatalog().load(), useConnection().init()]);
  }

  async function signIn(token: string) {
    signInError.value = null;
    signingIn.value = true;
    try {
      await useBackend().signIn(token);
      await enter();
    } catch (e) {
      signInError.value = isAppError(e) ? e : { code: 'internal', message: String(e) };
    } finally {
      signingIn.value = false;
    }
  }

  async function signOut() {
    const connection = useConnection();
    if (connection.isActive) await connection.disconnect();
    await useBackend().signOut();
    await useSettings().load();
    phase.value = 'onboarding';
  }

  return { phase, signInError, signingIn, start, signIn, signOut };
});
