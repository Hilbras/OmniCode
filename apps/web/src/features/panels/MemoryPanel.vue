<script setup lang="ts">
// Memory panel (spec 0026b): list, confirm and forget memories of the open
// session's workspace.

import { onMounted, ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import { useUiStore } from '../../stores/ui';

interface MemoryRecord {
  id: string;
  content: string;
  trust: string;
  status: string;
  tags?: string[];
}

const props = defineProps<{ client: DaemonClient }>();
const ui = useUiStore();
const records = ref<MemoryRecord[]>([]);
const enabled = ref(true);
const status = ref('active');
const error = ref<string>();
const statuses = ['active', 'superseded', 'invalidated', 'all'];

async function refresh() {
  const id = ui.currentSession;
  if (!id) return;
  try {
    const data = await props.client.request<{
      enabled: boolean;
      records: MemoryRecord[];
    }>('GET', `/api/v1/sessions/${encodeURIComponent(id)}/memory?status=${status.value}`);
    enabled.value = data.enabled;
    records.value = data.records;
    error.value = undefined;
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function confirm(record: MemoryRecord) {
  const id = ui.currentSession;
  if (!id) return;
  await props.client.request(
    'POST',
    `/api/v1/sessions/${encodeURIComponent(id)}/memory/${encodeURIComponent(record.id)}/confirm`,
    {},
  );
  await refresh();
}

async function forget(record: MemoryRecord) {
  const id = ui.currentSession;
  if (!id) return;
  await props.client.request(
    'POST',
    `/api/v1/sessions/${encodeURIComponent(id)}/memory/${encodeURIComponent(record.id)}/forget`,
    { reason: 'forgotten from the web UI' },
  );
  await refresh();
}

onMounted(refresh);
</script>

<template>
  <section class="memory-panel">
    <header>
      <h1>{{ t('memory.title') }}</h1>
      <select v-model="status" :aria-label="t('memory.status.active')" @change="refresh">
        <option v-for="option in statuses" :key="option" :value="option">
          {{ t(`memory.status.${option}`) }}
        </option>
      </select>
    </header>
    <p v-if="!enabled" class="meta">{{ t('memory.disabled') }}</p>
    <p v-if="error" class="error" role="alert">{{ error }}</p>
    <ul>
      <li v-for="record in records" :key="record.id">
        <div class="content">{{ record.content }}</div>
        <div class="meta">
          <span>{{ record.trust }}</span>
          <span>{{ record.status }}</span>
          <span v-for="tag in record.tags ?? []" :key="tag" class="tag">{{ tag }}</span>
        </div>
        <div class="actions">
          <button v-if="record.trust !== 'trusted'" type="button" @click="confirm(record)">
            {{ t('memory.confirm') }}
          </button>
          <button v-if="record.status === 'active'" type="button" class="danger" @click="forget(record)">
            {{ t('memory.forget') }}
          </button>
        </div>
      </li>
      <li v-if="!records.length" class="empty">{{ t('memory.empty') }}</li>
    </ul>
  </section>
</template>

<style scoped>
.memory-panel {
  padding: 12px 16px;
  overflow-y: auto;
}
header {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
}
h1 {
  font-size: var(--font-size-large);
  font-weight: var(--font-weight-medium);
}
select {
  background: var(--surface-base);
  color: inherit;
  border: 1px solid var(--border-muted);
  border-radius: var(--radius-md);
  padding: 4px 8px;
  font: inherit;
}
ul {
  list-style: none;
  padding: 0;
  margin: 12px 0 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
li {
  border: 1px solid var(--border-muted);
  border-radius: var(--radius-lg);
  padding: 8px 10px;
  background: var(--surface-base);
}
.content {
  font-size: var(--font-size-base);
}
.meta {
  display: flex;
  gap: 8px;
  font-size: 11px;
  color: var(--text-muted);
  margin-top: 4px;
}
.tag {
  border: 1px solid var(--border-muted);
  border-radius: 999px;
  padding: 0 6px;
}
.actions {
  display: flex;
  gap: 6px;
  margin-top: 6px;
}
button.danger {
  border-color: var(--palette-error);
  color: var(--palette-error);
}
.empty {
  opacity: 0.6;
  border: none;
}
.error {
  color: var(--palette-error);
}
</style>
