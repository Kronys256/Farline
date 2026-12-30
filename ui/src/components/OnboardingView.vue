<script setup lang="ts">
import { platformKey } from '@/lib/platform';
import { ArrowLeft, ExternalLink, Eye, EyeOff, TriangleAlert } from '@lucide/vue';
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { useSession } from '@/stores/session';

const { t, te } = useI18n();
const session = useSession();
const app = __BRAND__.name;
const service = __BRAND__.id;

const token = ref('');
const reveal = ref(false);
// Offered first when signing in; a renewal keeps the choice made then.
const keepKey = ref(session.renewing ? session.account.keyKept : true);
const canSubmit = computed(() => token.value.trim().length >= 16 && !session.signingIn);

function submit() {
  if (!canSubmit.value) return;
  void session.signIn(token.value, keepKey.value);
}
</script>

<template>
  <main class="onboarding">
    <div class="column card">
      <template v-if="session.renewing">
        <button class="btn btn-quiet back" type="button" @click="session.cancelRenewal()">
          <ArrowLeft :size="16" aria-hidden="true" />
          {{ t('onboarding.back') }}
        </button>
        <h1>{{ t('onboarding.renewTitle') }}</h1>
        <p class="intro">{{ t('onboarding.renewIntro') }}</p>
      </template>
      <template v-else>
        <p class="eyebrow">{{ t('onboarding.eyebrow') }}</p>
        <h1>{{ t('onboarding.title', { app }) }}</h1>
        <p class="intro">{{ t(platformKey('onboarding.intro', te), { app }) }}</p>
      </template>

      <ol class="steps">
        <li>
          <span class="n num" aria-hidden="true">1</span>
          <fieldset class="keep">
            <legend>{{ t('onboarding.keepTitle') }}</legend>
            <label class="choice">
              <input v-model="keepKey" type="radio" name="keep" :value="true" />
              <span>
                {{ t('onboarding.keepKey') }}
                <span class="hint">{{ t('onboarding.keepKeyHint', { app }) }}</span>
              </span>
            </label>
            <label class="choice">
              <input v-model="keepKey" type="radio" name="keep" :value="false" />
              <span>
                {{ t('onboarding.tokenOnly') }}
                <span class="hint">{{ t('onboarding.tokenOnlyHint') }}</span>
              </span>
            </label>
          </fieldset>
        </li>
        <li>
          <span class="n num" aria-hidden="true">2</span>
          <div>
            <p>{{ t('onboarding.step1', { app }) }}</p>
            <button class="btn" type="button" @click="session.openTokenPage(() => keepKey)">
              {{ t('onboarding.step1Button') }}
              <ExternalLink :size="16" aria-hidden="true" />
            </button>
            <p v-if="session.watching" class="hint waiting" role="status">
              {{ session.signingIn ? t('onboarding.checking') : t('onboarding.waiting') }}
            </p>
          </div>
        </li>
        <li>
          <span class="n num" aria-hidden="true">3</span>
          <form class="token" @submit.prevent="submit">
            <label for="token">{{ t('onboarding.step3') }}</label>
            <div class="row">
              <input
                id="token"
                v-model="token"
                class="field mono"
                :type="reveal ? 'text' : 'password'"
                :placeholder="t('onboarding.tokenPlaceholder')"
                :aria-label="t('onboarding.tokenLabel')"
                :aria-invalid="!!session.signInError"
                :aria-describedby="session.signInError ? 'token-error' : undefined"
                autocomplete="off"
                spellcheck="false"
              />
              <button
                class="btn btn-icon reveal"
                type="button"
                :aria-label="reveal ? t('onboarding.hide') : t('onboarding.show')"
                :title="reveal ? t('onboarding.hide') : t('onboarding.show')"
                @click="reveal = !reveal"
              >
                <EyeOff v-if="reveal" :size="16" />
                <Eye v-else :size="16" />
              </button>
            </div>
            <p v-if="session.signInError" id="token-error" class="error" role="alert">
              <TriangleAlert :size="16" :stroke-width="2.2" aria-hidden="true" />
              {{ t(platformKey(`error.${session.signInError.code}`, te), { app, service }) }}
            </p>
            <button class="btn btn-primary submit" type="submit" :disabled="!canSubmit">
              {{ session.signingIn ? t('onboarding.checking') : t('onboarding.submit') }}
            </button>
          </form>
        </li>
      </ol>

      <p class="legal">{{ t('app.unofficial') }}</p>
    </div>
  </main>
</template>

<style scoped>
.onboarding {
  display: grid;
  place-items: center;
  height: 100%;
  overflow: auto;
  padding: var(--space-4) var(--space-5);
  background: var(--paper);
}

.column {
  width: min(500px, 100%);
  padding: var(--space-5);
  box-shadow: var(--shadow-sm);
}

.eyebrow {
  margin: 0;
}

h1 {
  margin: var(--space-2) 0 var(--space-3);
  font-family: var(--font-display);
  font-size: 1.625rem;
  font-weight: 400;
  line-height: 1.2;
}

.intro {
  margin: 0 0 var(--space-4);
  color: var(--ink-2);
  font-size: var(--text-md);
}

.back {
  margin: calc(-1 * var(--space-2)) 0 0 calc(-1 * var(--space-2));
  padding: 0 var(--space-2);
}

.keep {
  min-width: 0;
  margin: 0;
  padding: 0;
  border: 0;
}

.keep legend {
  margin: 2px 0 var(--space-2);
  padding: 0;
}

.choice {
  display: flex;
  gap: var(--space-2);
  align-items: flex-start;
  padding: var(--space-1) 0;
  cursor: pointer;
}

.choice input {
  flex: none;
  width: 16px;
  height: 16px;
  margin: 3px 0 0;
  accent-color: var(--accent-fill);
}

.hint {
  display: block;
  font-size: var(--text-sm);
  color: var(--ink-2);
}

.steps .waiting {
  margin: var(--space-2) 0 0;
}

.steps {
  display: grid;
  gap: var(--space-4);
  margin: 0;
  padding: var(--space-4) 0 0;
  border-top: 1px solid var(--rule);
  list-style: none;
}

.steps li {
  display: grid;
  grid-template-columns: 28px 1fr;
  gap: var(--space-3);
  align-items: start;
}

.steps p {
  margin: 2px 0 var(--space-2);
}

.n {
  display: grid;
  place-items: center;
  width: 24px;
  height: 24px;
  border-radius: 50%;
  background: var(--accent-soft);
  color: var(--balise-text);
  font-size: var(--text-xs);
  font-weight: 600;
}

.token label {
  display: block;
  margin: 2px 0 var(--space-2);
}

.row {
  display: flex;
  gap: var(--space-2);
}

.row .field {
  flex: 1;
  font-size: var(--text-sm);
}

.reveal {
  width: 36px;
  min-height: 36px;
}

.submit {
  width: 100%;
  min-height: 44px;
  margin-top: var(--space-3);
  font-size: var(--text-lg);
}

.error {
  display: flex;
  gap: var(--space-2);
  margin: var(--space-2) 0 0;
  color: var(--carmine);
  font-size: var(--text-sm);
}

.legal {
  margin: var(--space-5) 0 0;
  font-size: var(--text-xs);
  color: var(--ink-2);
}
</style>
