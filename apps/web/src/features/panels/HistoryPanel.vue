<script setup lang="ts">
// File history panel (WEB-15): recorded turns, per-turn diff and restore.

import { onMounted, ref, watch } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import type { models } from '../../api/generated';
import { t } from '../../i18n';
import { parsePatch } from '../../lib/diff';
import { useToastsStore } from '../../stores/toasts';
import { useUiStore } from '../../stores/ui';
import DiffView from '../tools/DiffView.vue';

const props = defineProps<{ client: DaemonClient }>();
const ui = useUiStore();
const toasts = useToastsStore();
const history = ref<models.HistoryResponse>();
const selectedTurn = ref<number>();
const diff = ref('');
const error = ref<string>();
const busy = ref(false);

async function refresh() {
  const id = ui.currentSession;
  if (!id) return;
  try {
    history.value = await props.client.request<models.HistoryResponse>(
      'GET',
      `/api/v1/sessions/${encodeURIComponent(id)}/history?limit=100`,
    );
    error.value = undefined;
    if (history.value?.turns.length && selectedTurn.value === undefined) {
      const latest = history.value.turns.at(-1);
      if (latest) await loadTurn(latest.turn_seq);
    }
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function loadTurn(turn: number) {
  const id = ui.currentSession;
  if (!id) return;
  selectedTurn.value = turn;
  try {
    const data = await props.client.request<models.HistoryTurnResponse>(
      'GET',
      `/api/v1/sessions/${encodeURIComponent(id)}/history/${turn}`,
    );
    diff.value = data.diff ?? '';
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

async function restore(turn: number) {
  const id = ui.currentSession;
  if (!id) return;
  busy.value = true;
  try {
    const data = await props.client.request<models.HistoryRestoreResponse>(
      'POST',
      `/api/v1/sessions/${encodeURIComponent(id)}/history/${turn}/restore`,
    );
    toasts.success(t('history.restored', { count: data.files ?? 0 }));
    await refresh();
  } catch (cause) {
    toasts.error(
      t('history.restoreFailed', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  } finally {
    busy.value = false;
  }
}

onMounted(refresh);
watch(
  () => ui.currentSession,
  () => {
    selectedTurn.value = undefined;
    diff.value = '';
    void refresh();
  },
);
</script>

<template>
  <section class="panel">
    <header class="panel-header">
      <h1>{{ t('history.title') }}</h1>
      <span v-if="history" class="meta">{{ t('history.root', { path: history.status ? 'recorded' : 'workspace' }) }}</span>
      <span class="spacer" />
      <button type="button" @click="refresh">{{ t('common.refresh') }}</button>
    </header>
    <div class="panel-body">
      <p v-if="error" class="error" role="alert">{{ error }}</p>
      <div class="split">
        <ul class="turns">
          <li v-for="turn in history?.turns ?? []" :key="turn.turn_seq" :class="{ active: selectedTurn === turn.turn_seq }">
            <button type="button" class="turn-row" @click="loadTurn(turn.turn_seq)">
              <strong>{{ t('history.turn', { turn: turn.turn_seq }) }}</strong>
              <span class="meta">{{ t('history.filesCount', { count: (turn.files ?? []).length }) }}</span>
              <span v-for="file in (turn.files ?? []).slice(0, 4)" :key="file.path" class="file-chip" :class="file.op">{{ file.path }}</span>
            </button>
            <button type="button" class="mini" :disabled="busy" @click="restore(turn.turn_seq)">{{ t('history.restore') }}</button>
          </li>
          <li v-if="!(history?.turns.length)" class="empty">{{ t('history.noTurns') }}</li>
        </ul>
        <div class="diff-pane">
          <p v-if="!selectedTurn" class="empty">{{ t('diff.selectTurn') }}</p>
          <DiffView v-else-if="diff" :lines="parsePatch(diff, 1200)" />
          <p v-else class="empty">{{ t('diff.noDiff') }}</p>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.spacer { flex: 1; }
.split { display: grid; grid-template-columns: minmax(200px, 0.8fr) minmax(0, 2fr); gap: 12px; }
.turns { list-style: none; padding: 0; margin: 0; display: flex; flex-direction: column; gap: 6px; }
.turns li { border: 1px solid var(--line); border-radius: var(--radius-lg); padding: 6px; background: var(--surface-inset); display: flex; flex-direction: column; gap: 4px; }
.turns li.active { border-color: var(--accent); }
.turn-row { display: flex; flex-wrap: wrap; gap: 5px; align-items: center; border: none; background: transparent; text-align: left; padding: 2px; }
.file-chip { font-family: var(--font-family-mono); font-size: 10px; padding: 0 5px; border-radius: 999px; border: 1px solid var(--line); }
.file-chip.added { color: var(--ok); }
.file-chip.deleted { color: var(--err); }
.mini { font-size: 11px; padding: 2px 6px; align-self: flex-start; }
.diff-pane { min-width: 0; overflow: auto; max-height: 62vh; }
@media (max-width: 860px) { .split { grid-template-columns: 1fr; } }
</style>
