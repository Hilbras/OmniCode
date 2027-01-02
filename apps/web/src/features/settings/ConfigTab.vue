<script setup lang="ts">
// Advanced config + experiments tab (WEB-18): redacted effective config,
// managed policy lock chips and experiment toggles persisted to config.toml.

import { onMounted, ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import type { models } from '../../api/generated';
import { t } from '../../i18n';
import { useToastsStore } from '../../stores/toasts';

const props = defineProps<{ client: DaemonClient }>();
const toasts = useToastsStore();
const config = ref<models.ConfigResponse>();
const error = ref<string>();
const busy = ref(false);

async function refresh() {
  try {
    config.value = await props.client.request<models.ConfigResponse>('GET', '/api/v1/config');
    error.value = undefined;
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function patchExperiments(patch: Record<string, unknown>) {
  busy.value = true;
  try {
    config.value = await props.client.request<models.ConfigResponse>('PUT', '/api/v1/config', {
      set: { experimental: patch },
    });
    toasts.success(t('experiments.saved'));
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    busy.value = false;
  }
}

function managed(section: string): boolean {
  return Boolean(config.value?.managed.includes(section));
}

onMounted(refresh);
</script>

<template>
  <div class="stack">
    <p v-if="error" class="error" role="alert">{{ error }}</p>
    <section class="block">
      <h2>{{ t('settings.tab.experiments') }}</h2>
      <p class="meta">{{ t('experiments.explainer') }}</p>
      <label class="toggle">
        <input type="checkbox" :checked="Boolean(config?.sections.experimental?.memory ?? true)" :disabled="busy || managed('experimental')" @change="patchExperiments({ memory: ($event.target as HTMLInputElement).checked })" />
        {{ t('experiments.memory') }}
      </label>
      <label class="toggle">
        <input type="checkbox" :checked="Boolean(config?.sections.experimental?.file_restore ?? false)" :disabled="busy || managed('experimental')" @change="patchExperiments({ file_restore: ($event.target as HTMLInputElement).checked })" />
        {{ t('experiments.fileRestore') }}
      </label>
    </section>
    <section class="block">
      <div class="row">
        <h2>{{ t('settings.configSections') }}</h2>
        <span class="spacer" />
        <button type="button" class="mini" @click="refresh">{{ t('common.refresh') }}</button>
      </div>
      <div v-if="config" class="managed">
        <span class="meta">{{ t('settings.managed') }}:</span>
        <span v-for="section in config.managed" :key="section" class="badge accent"><AppIconLock /> {{ section }}</span>
        <span v-if="!config.managed.length" class="meta">{{ t('common.none') }}</span>
      </div>
      <pre v-if="config" class="json">{{ JSON.stringify(config.sections, null, 2) }}</pre>
      <p v-if="config" class="meta">{{ config.user_path }}<template v-if="config.managed_path"> · {{ config.managed_path }}</template></p>
    </section>
  </div>
</template>


<style scoped>
.block { border: 1px solid var(--line); border-radius: var(--radius-lg); padding: 10px 12px; background: var(--surface-inset); }
.block h2 { margin: 0 0 8px; font-size: 14px; color: var(--text-strong); }
.toggle { display: flex; align-items: center; gap: 6px; font-size: 13px; margin: 4px 0; }
.spacer { flex: 1; }
.mini { font-size: 11px; padding: 2px 6px; }
.managed { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; margin-bottom: 6px; }
.json { font-size: 11px; max-height: 360px; overflow: auto; white-space: pre-wrap; }
</style>
