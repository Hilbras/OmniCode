<script setup lang="ts">
// Read-only debug inspector (WEB-17): gated admin routes with honest error
// display when debugging is disabled.

import { onMounted, ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';

const props = defineProps<{ client: DaemonClient }>();
const data = ref<Record<string, unknown>>({});
const error = ref<string>();
const loading = ref(false);

async function refresh() {
  loading.value = true;
  error.value = undefined;
  const result: Record<string, unknown> = {};
  try {
    for (const [key, path] of [
      ['subsystems', '/api/v1/debug/subsystems'],
      ['paths', '/api/v1/debug/paths'],
      ['interactions', '/api/v1/debug/interactions'],
    ] as const) {
      result[key] = await props.client.request<unknown>('GET', path);
    }
    data.value = result;
  } catch (cause) {
    error.value = `${t('debug.disabled')} (${cause instanceof Error ? cause.message : String(cause)})`;
  } finally {
    loading.value = false;
  }
}

onMounted(refresh);
</script>

<template>
  <section class="panel">
    <header class="panel-header">
      <h1>{{ t('debug.title') }}</h1>
      <span class="spacer" />
      <button type="button" :disabled="loading" @click="refresh">{{ t('debug.refresh') }}</button>
    </header>
    <div class="panel-body">
      <p v-if="error" class="error" role="alert">{{ error }}</p>
      <template v-else>
        <h2 v-for="(value, key) in data" :key="key">{{ key }}</h2>
        <pre v-if="Object.keys(data).length" class="json">{{ JSON.stringify(data, null, 2) }}</pre>
      </template>
    </div>
  </section>
</template>

<style scoped>
.spacer { flex: 1; }
.json { font-size: 11px; overflow: auto; max-height: 70vh; white-space: pre-wrap; }
</style>
