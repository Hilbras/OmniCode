<script setup lang="ts">
// Compact goal/todo dock above the transcript (WEB-11/14): live todo list,
// goal state with pause/resume/cancel controls.

import { computed } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import { useChatStore } from '../../stores/chat';
import { useRuntimeStore } from '../../stores/runtime';
import { useToastsStore } from '../../stores/toasts';
import { useUiStore } from '../../stores/ui';
import AppIcon from '../ui/AppIcon.vue';

const props = defineProps<{ client: DaemonClient }>();
const chat = useChatStore();
const runtime = useRuntimeStore();
const ui = useUiStore();
const toasts = useToastsStore();

const goal = computed(() => runtime.goal);
const todos = computed(() => chat.chat.todos);
const doneCount = computed(() => todos.value.filter((todo) => todo.status === 'done').length);

async function goalAction(action: 'pause' | 'resume' | 'cancel') {
  const id = ui.currentSession;
  if (!id) return;
  try {
    await runtime.goalAction(props.client, id, action);
  } catch (cause) {
    toasts.error(
      t('goal.failed', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}
</script>

<template>
  <section v-if="goal || todos.length" class="gt-dock" :aria-label="t('panel.goal')">
    <div v-if="goal" class="goal-row">
      <AppIcon name="target" :size="14" />
      <span class="badge accent">{{ t(`goal.status.${goal.status}`) }}</span>
      <span class="goal-objective">{{ goal.objective }}</span>
      <span class="meta">{{ goal.turnsUsed ?? 0 }} {{ t('goal.turns').toLowerCase() }} · {{ goal.tokensUsed ?? 0 }} {{ t('goal.tokens').toLowerCase() }}</span>
      <span class="spacer" />
      <button v-if="goal.status === 'active'" type="button" class="ghost mini" @click="goalAction('pause')">{{ t('goal.pause') }}</button>
      <button v-else-if="goal.status === 'paused' || goal.status === 'blocked'" type="button" class="ghost mini" @click="goalAction('resume')">{{ t('goal.resume') }}</button>
      <button v-if="goal.status !== 'complete'" type="button" class="ghost mini" @click="goalAction('cancel')">{{ t('goal.cancel') }}</button>
    </div>
    <div v-if="todos.length" class="todo-row">
      <span class="todo-title">{{ t('chat.todos') }} {{ doneCount }}/{{ todos.length }}</span>
      <span v-for="(todo, index) in todos.slice(0, 5)" :key="`${index}-${todo.title}`" class="todo-item" :data-status="todo.status">
        <AppIcon :name="todo.status === 'done' ? 'check' : 'circle'" :size="11" />
        {{ todo.title }}
      </span>
      <button type="button" class="ghost mini" @click="ui.setPanel('tasks')">{{ t('common.more') }}</button>
    </div>
  </section>
</template>

<style scoped>
.gt-dock {
  margin: 8px 16px 0;
  padding: 7px 10px;
  border: 1px solid var(--line);
  border-radius: var(--radius-lg);
  background: var(--surface-inset);
  display: flex;
  flex-direction: column;
  gap: 5px;
  font-size: 12px;
}
.goal-row,
.todo-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 7px;
}
.goal-objective {
  color: var(--text-strong);
  font-weight: var(--font-weight-medium);
  max-width: 520px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.spacer {
  flex: 1;
}
.todo-title {
  color: var(--text-muted);
  font-size: 11px;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}
.todo-item {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  color: var(--text-muted);
}
.todo-item[data-status='done'] {
  text-decoration: line-through;
  opacity: 0.65;
}
.todo-item[data-status='in_progress'] {
  color: var(--accent);
}
.mini {
  font-size: 11px;
  padding: 1px 6px;
}
</style>
