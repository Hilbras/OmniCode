<script setup lang="ts">
// Providers & models settings (WEB-19): add/edit/remove providers, write-only
// API keys, check/discover/refresh models and set the default model.

import { computed, onMounted, reactive, ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import type { models } from '../../api/generated';
import { t } from '../../i18n';
import { useConfigStore } from '../../stores/config';
import { useToastsStore } from '../../stores/toasts';

const props = defineProps<{ client: DaemonClient }>();
const config = useConfigStore();
const toasts = useToastsStore();
const editingId = ref<string>();
const busy = ref(false);
const error = ref<string>();
const checkResult = ref<string>();
const form = reactive({
  id: '',
  base_url: '',
  wire: 'openai-chat',
  auth: 'bearer',
  header: '',
  api_key_env: '',
  api_key: '',
  models: '',
  allow_private_network: false,
});

const wires = ['openai-chat', 'openai-responses', 'anthropic', 'google-genai', 'vertex-ai'];
const auths = ['api_key', 'bearer', 'custom_header', 'none'];
const aliases = computed(() => config.models.map((model) => model.alias));

function resetForm() {
  editingId.value = undefined;
  Object.assign(form, {
    id: '',
    base_url: '',
    wire: 'openai-chat',
    auth: 'bearer',
    header: '',
    api_key_env: '',
    api_key: '',
    models: '',
    allow_private_network: false,
  });
}

function edit(provider: models.ProviderView) {
  editingId.value = provider.id;
  Object.assign(form, {
    id: provider.id,
    base_url: provider.base_url,
    wire: provider.wire,
    auth: provider.auth,
    header: provider.header ?? '',
    api_key_env: provider.api_key_env ?? '',
    api_key: '',
    models: provider.models.join(', '),
    allow_private_network: false,
  });
}

async function save() {
  error.value = undefined;
  if (!form.base_url.trim()) {
    error.value = t('settings.baseUrl');
    return;
  }
  busy.value = true;
  const modelList = form.models
    .split(',')
    .map((m) => m.trim())
    .filter(Boolean);
  try {
    if (editingId.value) {
      const patch: Record<string, unknown> = {
        base_url: form.base_url.trim(),
        wire: form.wire,
        auth: form.auth,
        header: form.header.trim() || null,
        api_key_env: form.api_key_env.trim() || null,
        models: modelList,
        allow_private_network: form.allow_private_network,
      };
      if (form.api_key.trim()) patch.api_key = form.api_key.trim();
      await props.client.request(
        'PATCH',
        `/api/v1/providers/${encodeURIComponent(editingId.value)}`,
        patch,
      );
    } else {
      const body: Record<string, unknown> = {
        base_url: form.base_url.trim(),
        wire: form.wire,
        auth: form.auth,
        header: form.header.trim() || undefined,
        api_key_env: form.api_key_env.trim() || undefined,
        models: modelList,
        allow_private_network: form.allow_private_network,
      };
      if (form.id.trim()) body.id = form.id.trim();
      if (form.api_key.trim()) body.api_key = form.api_key.trim();
      await props.client.request('POST', '/api/v1/providers', body);
    }
    toasts.success(t('settings.providerSaved'));
    resetForm();
    await config.refresh(props.client);
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    busy.value = false;
  }
}

async function remove(provider: models.ProviderView) {
  try {
    await props.client.request('DELETE', `/api/v1/providers/${encodeURIComponent(provider.id)}`);
    toasts.success(t('settings.providerRemoved'));
    await config.refresh(props.client);
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

async function check(provider: models.ProviderView) {
  try {
    const result = await props.client.request<models.ProviderCheck>(
      'POST',
      `/api/v1/providers/${encodeURIComponent(provider.id)}/check`,
      {},
    );
    checkResult.value = result.ok
      ? t('settings.checkOk', { id: provider.id, model: result.model ?? '—' })
      : t('settings.checkFailed', { id: provider.id, error: result.error ?? 'failed' });
  } catch (cause) {
    checkResult.value = t('settings.checkFailed', {
      id: provider.id,
      error: cause instanceof Error ? cause.message : String(cause),
    });
  }
}

async function discover(provider: models.ProviderView) {
  try {
    const result = await props.client.request<models.DiscoveredModels>(
      'POST',
      `/api/v1/providers/${encodeURIComponent(provider.id)}/models`,
      { save: true },
    );
    toasts.success(
      t('settings.discovered', { count: result.models?.length ?? 0, id: provider.id }),
    );
    await config.refresh(props.client);
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

async function refreshAll() {
  try {
    const result = await props.client.request<models.RefreshSummary>(
      'POST',
      '/api/v1/models/refresh',
    );
    toasts.success(`${(result.refreshed ?? []).length} ok, ${(result.failed ?? []).length} failed`);
    await config.refresh(props.client);
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

async function setDefault(alias: string) {
  try {
    await props.client.request('PUT', '/api/v1/config', { set: { model: { model: alias } } });
    toasts.success(t('settings.defaultSaved', { model: alias || t('settings.unset') }));
    await config.refresh(props.client);
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

onMounted(() => void config.refresh(props.client));
</script>

<template>
  <div class="stack">
    <p v-if="config.error" class="error" role="alert">{{ config.error }}</p>
    <section class="block">
      <h2>{{ t('settings.defaultModel') }}</h2>
      <div class="row">
        <code>{{ config.defaultModel ?? t('settings.unset') }}</code>
        <select :value="config.defaultModel ?? ''" :aria-label="t('settings.defaultModel')" @change="setDefault(($event.target as HTMLSelectElement).value)">
          <option value="">{{ t('settings.unset') }}</option>
          <option v-for="alias in aliases" :key="alias" :value="alias">{{ alias }}</option>
        </select>
        <button type="button" class="mini" @click="refreshAll">{{ t('settings.refreshModels') }}</button>
        <span class="meta">{{ t('settings.providersConfigured', { count: config.configuredCount }) }}</span>
      </div>
    </section>

    <section class="block">
      <h2>{{ editingId ? t('settings.editProvider') : t('settings.addProvider') }}</h2>
      <form class="provider-form" @submit.prevent="save">
        <div class="field">
          <label>{{ t('settings.providerId') }}</label>
          <input v-model="form.id" type="text" :disabled="Boolean(editingId)" placeholder="acme" />
        </div>
        <div class="field grow">
          <label>{{ t('settings.baseUrl') }}</label>
          <input v-model="form.base_url" type="text" placeholder="https://api.example.com/v1" required />
        </div>
        <div class="field">
          <label>{{ t('settings.wire') }}</label>
          <select v-model="form.wire">
            <option v-for="wire in wires" :key="wire" :value="wire">{{ wire }}</option>
          </select>
        </div>
        <div class="field">
          <label>{{ t('settings.auth') }}</label>
          <select v-model="form.auth">
            <option v-for="auth in auths" :key="auth" :value="auth">{{ auth }}</option>
          </select>
        </div>
        <div class="field">
          <label>{{ t('settings.header') }}</label>
          <input v-model="form.header" type="text" placeholder="x-api-key" />
        </div>
        <div class="field">
          <label>{{ t('settings.apiKeyEnv') }}</label>
          <input v-model="form.api_key_env" type="text" placeholder="ACME_API_KEY" />
        </div>
        <div class="field grow">
          <label>{{ t('settings.apiKey') }}</label>
          <input v-model="form.api_key" type="password" :placeholder="t('settings.keyPlaceholder')" autocomplete="off" />
        </div>
        <div class="field grow">
          <label>{{ t('settings.modelsList') }}</label>
          <input v-model="form.models" type="text" placeholder="model-a, model-b" />
        </div>
        <label class="check"><input v-model="form.allow_private_network" type="checkbox" /> {{ t('settings.privateNetwork') }}</label>
        <div class="row full">
          <button type="submit" class="primary" :disabled="busy || !form.base_url.trim()">{{ t('common.save') }}</button>
          <button v-if="editingId" type="button" class="ghost" @click="resetForm">{{ t('common.cancel') }}</button>
          <span class="meta">{{ t('settings.keyClearHint') }}</span>
        </div>
      </form>
      <p v-if="error" class="error" role="alert">{{ error }}</p>
    </section>

    <section class="block">
      <h2>{{ t('settings.tab.providers') }} ({{ config.providers.length }})</h2>
      <p v-if="checkResult" class="meta" role="status">{{ checkResult }}</p>
      <table class="data">
        <thead><tr><th>{{ t('settings.provider') }}</th><th>{{ t('settings.wire') }}</th><th>{{ t('settings.key') }}</th><th>{{ t('settings.models') }}</th><th /></tr></thead>
        <tbody>
          <tr v-for="provider in config.providers" :key="provider.id">
            <td>
              <strong>{{ provider.label }}</strong> <code>{{ provider.id }}</code>
              <div class="badges">
                <span v-if="provider.preset" class="badge">{{ t('settings.preset') }}</span>
                <span v-if="provider.configured" class="badge">{{ t('settings.configured') }}</span>
                <span v-if="provider.has_key" class="badge ok">{{ t('settings.hasKey') }}</span>
                <span v-if="provider.denied" class="badge err">{{ t('settings.denied') }}</span>
              </div>
              <div class="meta">{{ provider.base_url }}</div>
            </td>
            <td><code>{{ provider.wire }}</code></td>
            <td>{{ provider.has_key ? t('common.yes') : '—' }}</td>
            <td>{{ provider.models.length }}</td>
            <td class="actions">
              <button type="button" class="mini" @click="check(provider)">{{ t('settings.check') }}</button>
              <button type="button" class="mini" @click="discover(provider)">{{ t('settings.discover') }}</button>
              <button type="button" class="mini" @click="edit(provider)">{{ t('common.edit') }}</button>
              <button type="button" class="danger mini" @click="remove(provider)">{{ t('common.remove') }}</button>
            </td>
          </tr>
          <tr v-if="!config.providers.length"><td colspan="5" class="empty">{{ t('settings.noProviders') }}</td></tr>
        </tbody>
      </table>
    </section>
  </div>
</template>

<style scoped>
.block { border: 1px solid var(--line); border-radius: var(--radius-lg); padding: 10px 12px; background: var(--surface-inset); }
.block h2 { margin: 0 0 8px; font-size: 14px; color: var(--text-strong); }
.provider-form { display: flex; flex-wrap: wrap; gap: 8px; align-items: flex-end; }
.provider-form .field { min-width: 120px; }
.grow { flex: 1; min-width: 160px; }
.full { width: 100%; }
.check { font-size: 12px; color: var(--text-muted); display: inline-flex; align-items: center; gap: 4px; }
.badges { display: flex; flex-wrap: wrap; gap: 3px; margin: 3px 0; }
.actions { display: flex; flex-wrap: wrap; gap: 3px; }
.mini { font-size: 11px; padding: 2px 6px; }
</style>
