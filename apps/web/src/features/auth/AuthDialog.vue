<script setup lang="ts">
// Server auth dialog (WEB-19): shown on 401 or explicit sign-in; exchanges a
// token/password for the HttpOnly daemon session cookie.

import { ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import { useToastsStore } from '../../stores/toasts';
import { useUiStore } from '../../stores/ui';
import BaseModal from '../ui/BaseModal.vue';

const props = defineProps<{ client: DaemonClient }>();
const ui = useUiStore();
const toasts = useToastsStore();
const token = ref('');
const error = ref<string>();
const busy = ref(false);

async function submit() {
  if (!token.value.trim()) return;
  busy.value = true;
  error.value = undefined;
  try {
    const response = await fetch(`${props.client.options.baseUrl}/api/v1/auth/exchange`, {
      method: 'POST',
      credentials: 'same-origin',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ token: token.value, grant: 'interactive' }),
    });
    const payload = (await response.json()) as { ok?: boolean; error?: { message?: string } };
    if (!response.ok || payload.ok !== true) {
      error.value = payload.error?.message ?? t('auth.failed');
      return;
    }
    props.client.useCookie();
    token.value = '';
    ui.openAuthDialog(false);
    toasts.success(t('settings.grant'));
    window.location.reload();
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <BaseModal :open="true" :title="t('auth.title')" @close="ui.openAuthDialog(false)">
    <form class="stack" @submit.prevent="submit">
      <p class="meta">{{ t('auth.hint') }}</p>
      <div class="field">
        <label>{{ t('auth.token') }}</label>
        <input v-model="token" type="password" autocomplete="off" :aria-label="t('auth.token')" />
      </div>
      <p v-if="error" class="error" role="alert">{{ error }}</p>
    </form>
    <template #footer>
      <button type="button" class="ghost" @click="ui.openAuthDialog(false)">{{ t('common.cancel') }}</button>
      <button type="button" class="primary" :disabled="busy || !token.trim()" @click="submit">{{ t('auth.submit') }}</button>
    </template>
  </BaseModal>
</template>
