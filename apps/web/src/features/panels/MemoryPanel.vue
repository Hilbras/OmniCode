<script setup lang="ts">
// Memory panel (WEB-17): list by status, inspect one record, confirm or
// forget with a reason through the typed routes.

import { onMounted, ref, watch } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import type { models } from '../../api/generated';
import { t } from '../../i18n';
import { useToastsStore } from '../../stores/toasts';
import { useUiStore } from '../../stores/ui';

const props = defineProps<{ client: DaemonClient }>();
const ui = useUiStore();
const toasts = useToastsStore();
const records = ref<models.MemoryRecord[]>([]);
const selected = ref<models.MemoryRecord>();
const enabled = ref(true);
const status = ref('active');
const reason = ref('');
const error = ref<string>();
const statuses = ['active', 'superseded', 'invalidated', 'all'];

async function refresh() {
  const id = ui.currentSession;
  if (!id) return;
  try {
    const data = await props.client.request<models.MemoryListResponse>(
      'GET',
      `/api/v1/sessions/${encodeURIComponent(id)}/memory?status=${status.value}`,
    );
    enabled.value = data.enabled ?? true;
    records.value = Array.isArray(data.records) ? data.records : [];
    if (selected.value) {
      selected.value = records.value.find((row) => row.id === selected.value?.id) ?? selected.value;
    }
    error.value = undefined;
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function open(record: models.MemoryRecord) {
  selected.value = record;
  const id = ui.currentSession;
  if (!id) return;
  try {
    const data = await props.client.request<models.MemoryRecordResponse>(
      'GET',
      `/api/v1/sessions/${encodeURIComponent(id)}/memory/${encodeURIComponent(record.id)}`,
    );
    if (data?.record) selected.value = data.record;
  } catch {
    /* fall back to the list row */
  }
}

async function confirm(record: models.MemoryRecord) {
  const id = ui.currentSession;
  if (!id) return;
  try {
    await props.client.request(
      'POST',
      `/api/v1/sessions/${encodeURIComponent(id)}/memory/${encodeURIComponent(record.id)}/confirm`,
      {},
    );
    toasts.success(t('memory.confirmed'));
    await refresh();
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

async function forget(record: models.MemoryRecord) {
  const id = ui.currentSession;
  if (!id) return;
  try {
    await props.client.request(
      'POST',
      `/api/v1/sessions/${encodeURIComponent(id)}/memory/${encodeURIComponent(record.id)}/forget`,
      { reason: reason.value.trim() || 'forgotten from the web UI' },
    );
    reason.value = '';
    toasts.success(t('memory.forgotten'));
    await refresh();
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

onMounted(refresh);
watch(() => ui.currentSession, refresh);
</script>

<template>
  <section class="panel">
    <header class="panel-header">
      <h1>{{ t('memory.title') }}</h1>
      <select v-model="status" :aria-label="t('memory.status.active')" @change="refresh">
        <option v-for="option in statuses" :key="option" :value="option">{{ t(`memory.status.${option}`) }}</option>
      </select>
      <span class="spacer" />
      <span class="meta">{{ t('memory.loaded', { count: records.length }) }}</span>
      <button type="button" @click="refresh">{{ t('common.refresh') }}</button>
    </header>
    <div class="panel-body">
      <p v-if="!enabled" class="meta">{{ t('memory.disabled') }}</p>
      <p v-if="error" class="error" role="alert">{{ error }}</p>
      <div class="split">
        <ul class="records">
          <li v-for="record in records" :key="record.id" :class="{ active: selected?.id === record.id }">
            <button type="button" class="record-row" @click="open(record)">
              <span class="content">{{ record.content }}</span>
              <span class="meta">{{ record.trust }} · {{ record.status }}</span>
            </button>
            <div class="actions">
              <button v-if="record.trust !== 'trusted' && record.trust !== 'verified'" type="button" class="mini" @click="confirm(record)">{{ t('memory.confirm') }}</button>
              <button v-if="record.status === 'active'" type="button" class="danger mini" @click="forget(record)">{{ t('memory.forget') }}</button>
            </div>
          </li>
          <li v-if="!records.length" class="empty">{{ t('memory.empty') }}</li>
        </ul>
        <aside class="detail">
          <template v-if="selected">
            <h2>{{ t('memory.detail') }}</h2>
            <p class="detail-content">{{ selected.content }}</p>
            <dl>
              <dt>{{ t('memory.trust') }}</dt><dd>{{ selected.trust }}</dd>
              <dt>{{ t('memory.sensitivity') }}</dt><dd>{{ selected.sensitivity }}</dd>
              <dt>{{ t('memory.scope') }}</dt><dd><code>{{ selected.scope_key }}</code></dd>
              <dt>{{ t('memory.created') }}</dt><dd>{{ new Date(selected.created_at).toLocaleString() }}</dd>
              <dt>{{ t('memory.updated') }}</dt><dd>{{ new Date(selected.updated_at).toLocaleString() }}</dd>
              <dt>{{ t('memory.tags') }}</dt><dd>{{ selected.tags.join(', ') || '—' }}</dd>
            </dl>
            <div class="field">
              <label>{{ t('memory.forgetReason') }}</label>
              <input v-model="reason" type="text" />
            </div>
          </template>
          <p v-else class="empty">{{ t('memory.noSelection') }}</p>
        </aside>
      </div>
    </div>
  </section>
</template>

<style scoped>
.spacer { flex: 1; }
.split { display: grid; grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr); gap: 12px; }
.records { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; }
.records li { border: 1px solid var(--line); border-radius: var(--radius-lg); padding: 6px; background: var(--surface-inset); }
.records li.active { border-color: var(--accent); }
.record-row { display: flex; flex-direction: column; align-items: flex-start; width: 100%; text-align: left; border: none; background: transparent; padding: 2px; }
.content { font-size: 13px; }
.actions { display: flex; gap: 4px; margin-top: 4px; }
.mini { font-size: 11px; padding: 2px 6px; }
.detail { border-left: 1px solid var(--line); padding-left: 12px; }
.detail h2 { margin: 0 0 6px; font-size: 14px; }
.detail-content { white-space: pre-wrap; }
dl { display: grid; grid-template-columns: 100px 1fr; gap: 4px 8px; font-size: 12px; }
dt { color: var(--text-muted); }
dd { margin: 0; overflow-wrap: anywhere; }
@media (max-width: 860px) { .split { grid-template-columns: 1fr; } .detail { border-left: none; padding-left: 0; } }
</style>
