<script setup lang="ts">
// Goal panel (WEB-17): current durable goal, create/replace and lifecycle
// controls coming from the goal routes.

import { onMounted, ref, watch } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import { useRuntimeStore } from '../../stores/runtime';
import { useToastsStore } from '../../stores/toasts';
import { useUiStore } from '../../stores/ui';

const props = defineProps<{ client: DaemonClient }>();
const runtime = useRuntimeStore();
const ui = useUiStore();
const toasts = useToastsStore();
const objective = ref('');
const criterion = ref('');
const replace = ref(false);
const busy = ref(false);
const error = ref<string>();

async function refresh() {
  const id = ui.currentSession;
  if (!id) return;
  await runtime.refreshGoal(props.client, id);
}

async function create() {
  const id = ui.currentSession;
  if (!id || !objective.value.trim()) return;
  busy.value = true;
  try {
    await props.client.request('POST', `/api/v1/sessions/${encodeURIComponent(id)}/goal`, {
      objective: objective.value.trim(),
      completionCriterion: criterion.value.trim() || undefined,
      replace: replace.value,
    });
    objective.value = '';
    criterion.value = '';
    await refresh();
    toasts.success(t('goal.created'));
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    busy.value = false;
  }
}

async function act(action: 'pause' | 'resume' | 'cancel' | 'block') {
  const id = ui.currentSession;
  if (!id) return;
  try {
    await runtime.goalAction(props.client, id, action);
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

onMounted(refresh);
watch(() => ui.currentSession, refresh);
</script>

<template>
  <section class="panel">
    <header class="panel-header">
      <h1>{{ t('goal.title') }}</h1>
      <span class="spacer" />
      <button type="button" @click="refresh">{{ t('common.refresh') }}</button>
    </header>
    <div class="panel-body">
      <p v-if="error" class="error" role="alert">{{ error }}</p>
      <div v-if="runtime.goal" class="goal-card">
        <div class="row">
          <span class="badge accent">{{ t(`goal.status.${runtime.goal.status}`) }}</span>
          <code class="meta">{{ runtime.goal.goalId }}</code>
        </div>
        <h2>{{ runtime.goal.objective }}</h2>
        <p v-if="runtime.goal.completionCriterion" class="meta">{{ runtime.goal.completionCriterion }}</p>
        <dl>
          <dt>{{ t('goal.turns') }}</dt><dd>{{ runtime.goal.turnsUsed }}</dd>
          <dt>{{ t('goal.tokens') }}</dt><dd>{{ runtime.goal.tokensUsed }}</dd>
          <dt>{{ t('goal.status') }}</dt><dd>{{ t(`goal.status.${runtime.goal.status}`) }}</dd>
        </dl>
        <div class="row">
          <button v-if="runtime.goal.status === 'active'" type="button" @click="act('pause')">{{ t('goal.pause') }}</button>
          <button v-if="runtime.goal.status === 'paused' || runtime.goal.status === 'blocked'" type="button" @click="act('resume')">{{ t('goal.resume') }}</button>
          <button v-if="runtime.goal.status === 'active'" type="button" @click="act('block')">{{ t('goal.block') }}</button>
          <button v-if="runtime.goal.status !== 'complete'" type="button" class="danger" @click="act('cancel')">{{ t('goal.cancel') }}</button>
        </div>
      </div>
      <p v-else class="empty">{{ t('goal.empty') }}</p>
      <form class="create" @submit.prevent="create">
        <h2>{{ t('goal.create') }}</h2>
        <div class="field">
          <label>{{ t('goal.objective') }}</label>
          <textarea v-model="objective" rows="3" :placeholder="t('goal.placeholder')" :disabled="!ui.currentSession" />
        </div>
        <div class="field">
          <label>{{ t('goal.status') }} · {{ t('common.none') }}</label>
          <input v-model="criterion" type="text" />
        </div>
        <label class="check"><input v-model="replace" type="checkbox" /> replace</label>
        <button type="submit" class="primary" :disabled="busy || !ui.currentSession || !objective.trim()">{{ t('goal.create') }}</button>
      </form>
    </div>
  </section>
</template>

<style scoped>
.spacer { flex: 1; }
.goal-card { border: 1px solid var(--line); border-radius: var(--radius-lg); padding: 10px; background: var(--surface-inset); margin-bottom: 12px; }
.goal-card h2 { margin: 6px 0; font-size: 15px; color: var(--text-strong); }
dl { display: grid; grid-template-columns: 100px 1fr; gap: 4px 8px; font-size: 12px; }
dt { color: var(--text-muted); }
dd { margin: 0; }
.create { display: flex; flex-direction: column; gap: 8px; border-top: 1px solid var(--line); padding-top: 10px; }
.create h2 { margin: 0; font-size: 14px; }
.check { display: inline-flex; align-items: center; gap: 4px; font-size: 12px; color: var(--text-muted); }
</style>
