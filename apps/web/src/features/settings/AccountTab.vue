<script setup lang="ts">
// Managed account settings (WEB-19): status, device-code login with polling,
// API-key login, logout, profile and plan usage.

import { onBeforeUnmount, onMounted, ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import type { models } from '../../api/generated';
import { t } from '../../i18n';
import { useToastsStore } from '../../stores/toasts';

const props = defineProps<{ client: DaemonClient }>();
const toasts = useToastsStore();
const status = ref<models.AccountStatusResponse>();
const login = ref<models.AccountLoginView>();
const profile = ref<models.AccountUserInfoResponse>();
const usage = ref<models.AccountUsageResponse>();
const apiKey = ref('');
const error = ref<string>();
const busy = ref(false);
let pollTimer: ReturnType<typeof setTimeout> | undefined;

async function refresh() {
  try {
    status.value = await props.client.request<models.AccountStatusResponse>(
      'GET',
      '/api/v1/account',
    );
    error.value = undefined;
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

function stopPolling() {
  if (pollTimer) {
    clearTimeout(pollTimer);
    pollTimer = undefined;
  }
}

async function poll(id: string) {
  try {
    const result = await props.client.request<models.AccountLoginView>(
      'GET',
      `/api/v1/account/login/${encodeURIComponent(id)}`,
    );
    login.value = result;
    if (result.user_code) {
      login.value = { ...result };
    }
    if (result.status === 'pending') {
      pollTimer = setTimeout(() => void poll(id), 1500);
      return;
    }
    stopPolling();
    if (result.status === 'complete') {
      toasts.success(t('settings.account.complete'));
      await refresh();
    } else if (result.error) {
      error.value = t('settings.account.failed', { error: result.error });
    }
  } catch (cause) {
    stopPolling();
    error.value = t('settings.account.failed', {
      error: cause instanceof Error ? cause.message : String(cause),
    });
  }
}

async function startDevice() {
  stopPolling();
  error.value = undefined;
  try {
    const started = await props.client.request<models.AccountLoginView>(
      'POST',
      '/api/v1/account/login/device',
    );
    login.value = started;
    toasts.success(t('settings.account.loginStarted'));
    void poll(started.login_id);
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function loginWithApiKey() {
  if (!apiKey.value.trim()) return;
  busy.value = true;
  error.value = undefined;
  try {
    status.value = await props.client.request<models.AccountStatusResponse>(
      'POST',
      '/api/v1/account/login/api-key',
      { api_key: apiKey.value.trim() },
    );
    apiKey.value = '';
    toasts.success(t('settings.account.complete'));
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    busy.value = false;
  }
}

async function logout() {
  try {
    await props.client.request('POST', '/api/v1/account/logout');
    status.value = undefined;
    profile.value = undefined;
    usage.value = undefined;
    toasts.success(t('settings.account.loggedOut'));
    await refresh();
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function loadProfile() {
  try {
    profile.value = await props.client.request<models.AccountUserInfoResponse>(
      'GET',
      '/api/v1/account/userinfo',
    );
    error.value = undefined;
  } catch (cause) {
    profile.value = undefined;
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function loadUsage() {
  try {
    usage.value = await props.client.request<models.AccountUsageResponse>(
      'GET',
      '/api/v1/account/usage',
    );
    error.value = undefined;
  } catch (cause) {
    usage.value = undefined;
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

onMounted(refresh);
onBeforeUnmount(stopPolling);
</script>

<template>
  <div class="stack">
    <p v-if="error" class="error" role="alert">{{ error }}</p>
    <section v-if="status" class="block">
      <h2>{{ t('settings.account.status') }}</h2>
      <dl>
        <dt>{{ t('settings.account.region') }}</dt><dd>{{ status.region }}</dd>
        <dt>{{ t('settings.account.oauthHost') }}</dt><dd><code>{{ status.oauth_host }}</code></dd>
        <dt>{{ t('settings.account.baseUrl') }}</dt><dd><code>{{ status.base_url }}</code></dd>
        <dt>{{ t('settings.account.hasToken') }}</dt><dd>{{ status.has_token ? t('common.yes') : t('common.no') }}</dd>
        <dt>{{ t('settings.account.hasApiKey') }}</dt><dd>{{ status.has_api_key ? t('common.yes') : t('common.no') }}</dd>
      </dl>
      <div class="row">
        <button type="button" @click="refresh">{{ t('settings.account.refresh') }}</button>
        <button type="button" @click="loadProfile">{{ t('settings.account.userInfo') }}</button>
        <button type="button" @click="loadUsage">{{ t('settings.account.usage') }}</button>
        <button type="button" class="danger" @click="logout">{{ t('settings.account.logout') }}</button>
      </div>
    </section>

    <section class="block">
      <h2>{{ t('settings.account.loginDevice') }}</h2>
      <button type="button" class="primary" @click="startDevice">{{ t('settings.account.loginDevice') }}</button>
      <div v-if="login" class="device-box">
        <p v-if="login.status === 'pending'">
          <strong v-if="login.user_code">{{ t('settings.account.deviceCode', { code: login.user_code }) }}</strong>
          <span class="meta">{{ t('settings.account.waiting') }}</span>
        </p>
        <p v-if="login.verification_uri || login.verification_uri_complete">
          <a :href="login.verification_uri_complete || login.verification_uri || '#'" target="_blank" rel="noopener noreferrer">{{ t('settings.account.openUrl') }}</a>
          <code class="url">{{ login.verification_uri_complete || login.verification_uri }}</code>
        </p>
        <p v-if="login.status === 'complete'" class="badge ok">{{ t('settings.account.complete') }}</p>
        <p v-if="login.status === 'failed'" class="error">{{ login.error }}</p>
      </div>
    </section>

    <section class="block">
      <h2>{{ t('settings.account.loginApiKey') }}</h2>
      <form class="row" @submit.prevent="loginWithApiKey">
        <input v-model="apiKey" type="password" class="grow" :placeholder="t('settings.apiKey')" :aria-label="t('settings.apiKey')" autocomplete="off" />
        <button type="submit" class="primary" :disabled="busy || !apiKey.trim()">{{ t('settings.account.loginApiKey') }}</button>
      </form>
    </section>

    <section v-if="profile" class="block">
      <h2>{{ t('settings.account.userInfo') }}</h2>
      <dl>
        <dt>{{ t('settings.account.nickname') }}</dt><dd>{{ profile.nickname || profile.user_id }}</dd>
        <dt>{{ t('settings.account.email') }}</dt><dd>{{ profile.email ?? '—' }}</dd>
        <dt>{{ t('settings.account.level') }}</dt><dd>{{ profile.user_level_name || profile.user_level }}</dd>
        <dt>{{ t('settings.account.region') }}</dt><dd>{{ profile.region || '—' }}</dd>
      </dl>
    </section>
    <section v-if="usage" class="block">
      <h2>{{ t('settings.account.usage') }}</h2>
      <pre class="json">{{ JSON.stringify(usage, null, 2) }}</pre>
    </section>
  </div>
</template>

<style scoped>
.block { border: 1px solid var(--line); border-radius: var(--radius-lg); padding: 10px 12px; background: var(--surface-inset); }
.block h2 { margin: 0 0 8px; font-size: 14px; color: var(--text-strong); }
dl { display: grid; grid-template-columns: 160px 1fr; gap: 4px 10px; font-size: 12px; margin: 0 0 8px; }
dt { color: var(--text-muted); }
dd { margin: 0; overflow-wrap: anywhere; }
.grow { flex: 1; min-width: 180px; }
.device-box { margin-top: 8px; padding: 8px; border: 1px dashed var(--line-strong); border-radius: var(--radius-md); }
.url { display: block; margin-top: 4px; font-size: 11px; overflow-wrap: anywhere; }
.json { font-size: 11px; max-height: 260px; overflow: auto; white-space: pre-wrap; }
</style>
