<script setup lang="ts">
// Usage/context/runtime panel (WEB-17): live flags, token counter, goal and
// writer lease summary with a manual refresh.

import { computed, onMounted, ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import type { models } from '../../api/generated';
import { t } from '../../i18n';
import { useChatStore } from '../../stores/chat';
import { useRuntimeStore } from '../../stores/runtime';
import { useUiStore } from '../../stores/ui';

const props = defineProps<{ client: DaemonClient }>();
const chat = useChatStore();
const runtime = useRuntimeStore();
const ui = useUiStore();
const fallback = ref<models.RuntimeView>();
const error = ref<string>();

const view = computed(() => runtime.runtime ?? fallback.value);
const usage = computed(() => chat.chat.usage);
const goalLabel = computed(() => {
  const goal = runtime.goal;
  if (!goal) return '—';
  const labelKey = `goal.status.${goal.status}`;
  return `${goal.objective} (${t(labelKey)})`;
});

async function refresh() {
  const id = ui.currentSession;
  if (!id) return;
  try {
    fallback.value = await props.client.request<models.RuntimeView>(
      'GET',
      `/api/v1/sessions/${encodeURIComponent(id)}/runtime`,
    );
    await runtime.refreshGoal(props.client, id);
    error.value = undefined;
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

onMounted(refresh);
</script>

<template>
  <section class="panel">
    <header class="panel-header">
      <h1>{{ t('usage.title') }}</h1>
      <span class="spacer" />
      <button type="button" @click="refresh">{{ t('common.refresh') }}</button>
    </header>
    <div class="panel-body">
      <p v-if="error" class="error" role="alert">{{ error }}</p>
      <dl>
        <dt>{{ t('usage.session') }}</dt>
        <dd><code>{{ ui.currentSession ?? '—' }}</code></dd>
        <dt>{{ t('usage.eventsApplied') }}</dt>
        <dd>{{ chat.chat.lastSeq }}</dd>
        <dt>{{ t('usage.contextTokens') }}</dt>
        <dd>{{ chat.chat.contextTokens?.toLocaleString() ?? t('usage.unknown') }}</dd>
        <template v-if="usage">
          <dt>{{ t('chat.tokens') }} (in/out/cache)</dt>
          <dd>{{ usage.input.toLocaleString() }} / {{ usage.output.toLocaleString() }} / {{ (usage.cacheRead + usage.cacheWrite).toLocaleString() }}</dd>
        </template>
        <dt>{{ t('usage.promptRunning') }}</dt>
        <dd>{{ view?.prompt_running ? t('common.yes') : t('common.no') }}</dd>
        <dt>{{ t('usage.permissionMode') }}</dt>
        <dd>{{ view?.permission_mode ?? t('composer.permission.manual') }}</dd>
        <dt>{{ t('usage.planMode') }}</dt>
        <dd>{{ view?.plan_mode ? t('usage.on') : t('usage.off') }}</dd>
        <dt>{{ t('chat.goal') }}</dt>
        <dd>{{ goalLabel }}</dd>
        <dt>{{ t('chat.todos') }}</dt>
        <dd>{{ chat.chat.todos.length }}</dd>
        <dt>{{ t('terminal.role') }}</dt>
        <dd>{{ runtime.session?.lease ? t('terminal.controller') : t('terminal.observer') }}</dd>
      </dl>
      <p class="meta">{{ t('composer.slashHint') }}</p>
    </div>
  </section>
</template>

<style scoped>
.spacer { flex: 1; }
dl { display: grid; grid-template-columns: 180px 1fr; gap: 7px 12px; font-size: var(--font-size-small); }
dt { color: var(--text-muted); }
dd { margin: 0; overflow-wrap: anywhere; }
</style>
