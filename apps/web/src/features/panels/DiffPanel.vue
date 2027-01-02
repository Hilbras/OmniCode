<script setup lang="ts">
// Diff panel (WEB-15): last recorded turn diff from the live transcript state
// or the history route, rendered with line-level coloring.

import { computed, ref, watch } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import type { models } from '../../api/generated';
import { t } from '../../i18n';
import { parsePatch } from '../../lib/diff';
import { useChatStore } from '../../stores/chat';
import { useRuntimeStore } from '../../stores/runtime';
import { useUiStore } from '../../stores/ui';
import DiffView from '../tools/DiffView.vue';

const props = defineProps<{ client: DaemonClient; payload?: string }>();
const ui = useUiStore();
const chat = useChatStore();
const runtime = useRuntimeStore();
const turn = ref<number | undefined>(props.payload ? Number(props.payload) : undefined);
const diff = ref('');
const turns = ref<models.TurnRecord[]>([]);
const error = ref<string>();

async function load() {
  const id = ui.currentSession;
  if (!id) return;
  try {
    const history = await props.client.request<models.HistoryResponse>(
      'GET',
      `/api/v1/sessions/${encodeURIComponent(id)}/history?limit=50`,
    );
    turns.value = history.turns ?? [];
    const target = turn.value ?? turns.value.at(-1)?.turn_seq;
    if (target !== undefined) {
      turn.value = target;
      const data = await props.client.request<models.HistoryTurnResponse>(
        'GET',
        `/api/v1/sessions/${encodeURIComponent(id)}/history/${target}`,
      );
      diff.value = data.diff ?? '';
    }
    error.value = undefined;
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

watch(() => [ui.currentSession, props.payload], load, { immediate: true });
</script>

<template>
  <section class="panel">
    <header class="panel-header">
      <h1>{{ t('diff.title') }}</h1>
      <select v-if="turns.length" v-model.number="turn" :aria-label="t('diff.turn', { turn: 0 })" @change="load">
        <option v-for="row in turns" :key="row.turn_seq" :value="row.turn_seq">{{ t('history.turn', { turn: row.turn_seq }) }}</option>
      </select>
      <span class="spacer" />
      <button type="button" @click="load">{{ t('common.refresh') }}</button>
    </header>
    <div class="panel-body">
      <p v-if="error" class="error" role="alert">{{ error }}</p>
      <p v-if="runtime.session?.prompt_running" class="meta">{{ t('chat.running') }}…</p>
      <DiffView v-if="diff" :lines="parsePatch(diff, 1200)" />
      <p v-else class="empty">{{ turn !== undefined ? t('diff.noDiff') : t('diff.selectTurn') }}</p>
      <p v-if="Object.keys(chat.chat.turnDiffs).length" class="meta">
        {{ t('history.filesCount', { count: chat.chat.fileChanges.length }) }}
      </p>
    </div>
  </section>
</template>

<style scoped>
.spacer { flex: 1; }
</style>
