<script setup lang="ts">
// First-run onboarding (WEB-19): language, appearance, provider reminder and
// first workspace/session. Skippable and remembered locally.

import { computed, ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { isLocale, LOCALES, locale, setLocale, t } from '../../i18n';
import { PREF_ONBOARDING, writePref } from '../../lib/prefs';
import { useChatStore } from '../../stores/chat';
import { useSessionsStore } from '../../stores/sessions';
import { useToastsStore } from '../../stores/toasts';
import { useUiStore } from '../../stores/ui';
import BaseModal from '../ui/BaseModal.vue';

const props = defineProps<{ client: DaemonClient }>();
const ui = useUiStore();
const sessions = useSessionsStore();
const chat = useChatStore();
const toasts = useToastsStore();
const step = ref(0);
const workspace = ref('');
const creating = ref(false);
const steps = ['language', 'theme', 'provider', 'workspace'] as const;
const current = computed(() => steps[step.value] ?? 'language');

function finish() {
  writePref(PREF_ONBOARDING, '1');
  ui.openOnboarding(false);
}

async function complete() {
  if (creating.value) return;
  creating.value = true;
  try {
    const session = await sessions.create(
      props.client,
      'New Session',
      workspace.value.trim() || undefined,
    );
    writePref(PREF_ONBOARDING, '1');
    ui.openOnboarding(false);
    ui.openSession(session.id);
    void chat.open(props.client, session.id);
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  } finally {
    creating.value = false;
  }
}

function onLocale(value: string) {
  if (isLocale(value)) setLocale(value);
}

function skip() {
  finish();
}
</script>

<template>
  <BaseModal :open="true" :title="t('onboarding.title')" @close="skip">
    <div class="onboard stack">
      <p class="meta">{{ t('onboarding.subtitle') }}</p>
      <div class="steps">
        <span v-for="(item, index) in steps" :key="item" class="step-dot" :class="{ active: index === step, done: index < step }" />
      </div>
      <template v-if="current === 'language'">
        <div class="field">
          <label>{{ t('onboarding.language') }}</label>
          <select :value="locale" :aria-label="t('onboarding.language')" @change="onLocale(($event.target as HTMLSelectElement).value)">
            <option v-for="code in LOCALES" :key="code" :value="code">{{ t(`settings.language.${code}`) }}</option>
          </select>
        </div>
      </template>
      <template v-else-if="current === 'theme'">
        <div class="field">
          <label>{{ t('onboarding.theme') }}</label>
          <div class="row">
            <button type="button" :class="{ primary: ui.theme === 'dark' }" @click="ui.setTheme('dark')">{{ t('settings.theme.dark') }}</button>
            <button type="button" :class="{ primary: ui.theme === 'light' }" @click="ui.setTheme('light')">{{ t('settings.theme.light') }}</button>
          </div>
        </div>
        <div class="field">
          <label>{{ t('settings.style') }}</label>
          <div class="row">
            <button type="button" :class="{ primary: ui.style === 'studio' }" @click="ui.setStyle('studio')">{{ t('settings.style.studio') }}</button>
            <button type="button" :class="{ primary: ui.style === 'oc2' }" @click="ui.setStyle('oc2')">{{ t('settings.style.oc2') }}</button>
          </div>
        </div>
      </template>
      <template v-else-if="current === 'provider'">
        <p class="meta">{{ t('onboarding.providerHint') }}</p>
        <div class="row">
          <button type="button" @click="ui.setPanel('settings')">{{ t('settings.tab.providers') }}</button>
          <button type="button" @click="ui.setPanel('settings'); ui.openOnboarding(false)">{{ t('settings.tab.account') }}</button>
        </div>
      </template>
      <template v-else>
        <p class="meta">{{ t('onboarding.workspaceHint') }}</p>
        <div class="field">
          <label>{{ t('onboarding.workspacePath') }}</label>
          <input v-model="workspace" type="text" :aria-label="t('onboarding.workspacePath')" placeholder="/path/to/project" />
        </div>
      </template>
    </div>
    <template #footer>
      <button type="button" class="ghost" @click="skip">{{ t('onboarding.skip') }}</button>
      <button v-if="step > 0" type="button" @click="step -= 1">{{ t('onboarding.back') }}</button>
      <button v-if="step < steps.length - 1" type="button" class="primary" @click="step += 1">{{ t('onboarding.continue') }}</button>
      <button v-else type="button" class="primary" :disabled="creating" @click="complete">{{ t('onboarding.finish') }}</button>
    </template>
  </BaseModal>
</template>

<style scoped>
.steps { display: flex; gap: 6px; margin: 4px 0 8px; }
.step-dot { width: 24px; height: 4px; border-radius: 999px; background: var(--line-strong); }
.step-dot.active { background: var(--accent); }
.step-dot.done { background: var(--accent-hover); opacity: 0.7; }
</style>
