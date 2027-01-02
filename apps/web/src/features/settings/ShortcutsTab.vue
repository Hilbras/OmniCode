<script setup lang="ts">
// Shortcut editor (WEB-08): shows resolved bindings, captures new key combos,
// validates conflicts and persists overrides in localStorage.

import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { t } from '../../i18n';
import {
  bindingFromEvent,
  bindingLabel,
  type KeyEventLike,
  loadOverrides,
  resolvedBindings,
  SHORTCUT_ACTIONS,
  saveOverrides,
  validateBinding,
} from '../../lib/keymap';
import { useToastsStore } from '../../stores/toasts';

const toasts = useToastsStore();
const overrides = ref<Record<string, string>>(loadOverrides());
const listening = ref<string>();
const bindings = computed(() => resolvedBindings(overrides.value));

function begin(actionId: string) {
  listening.value = actionId;
}

function onKeydown(event: KeyboardEvent) {
  const actionId = listening.value;
  if (!actionId) return;
  event.preventDefault();
  event.stopPropagation();
  if (event.key === 'Escape') {
    listening.value = undefined;
    return;
  }
  const action = SHORTCUT_ACTIONS.find((item) => item.id === actionId);
  if (!action) return;
  const like: KeyEventLike = {
    key: event.key,
    code: event.code,
    metaKey: event.metaKey,
    ctrlKey: event.ctrlKey,
    altKey: event.altKey,
    shiftKey: event.shiftKey,
  };
  const binding = bindingFromEvent(like);
  if (!binding || !validateBinding(action.scope, binding)) return;
  const conflict = SHORTCUT_ACTIONS.find(
    (item) => item.id !== actionId && bindings.value[item.id] === binding,
  );
  if (conflict) {
    toasts.warn(`${t(conflict.labelKey)}`);
    return;
  }
  overrides.value = { ...overrides.value, [actionId]: binding };
  saveOverrides(overrides.value);
  listening.value = undefined;
}

function reset(actionId: string) {
  const next = { ...overrides.value };
  delete next[actionId];
  overrides.value = next;
  saveOverrides(next);
}

function resetAll() {
  overrides.value = {};
  saveOverrides({});
}

onMounted(() => document.addEventListener('keydown', onKeydown, true));
onBeforeUnmount(() => document.removeEventListener('keydown', onKeydown, true));
</script>

<template>
  <div class="stack">
    <header class="row">
      <h2>{{ t('shortcuts.title') }}</h2>
      <span class="spacer" />
      <button type="button" @click="resetAll">{{ t('shortcuts.resetAll') }}</button>
    </header>
    <table class="data">
      <thead><tr><th>{{ t('shortcuts.action') }}</th><th>{{ t('settings.tab.shortcuts') }}</th><th>{{ t('shortcuts.binding') }}</th><th /></tr></thead>
      <tbody>
        <tr v-for="action in SHORTCUT_ACTIONS" :key="action.id">
          <td>{{ t(action.labelKey) }}</td>
          <td><span class="badge">{{ t(`shortcuts.scope.${action.scope}`) }}</span></td>
          <td>
            <kbd v-if="listening !== action.id">{{ bindingLabel(bindings[action.id] ?? '') }}</kbd>
            <span v-else class="badge accent">{{ t('shortcuts.pressKeys') }}</span>
          </td>
          <td class="actions">
            <button type="button" class="mini" @click="begin(action.id)">{{ t('shortcuts.edit') }}</button>
            <button type="button" class="ghost mini" @click="reset(action.id)">{{ t('shortcuts.reset') }}</button>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>

<style scoped>
.spacer { flex: 1; }
.mini { font-size: 11px; padding: 2px 6px; }
.actions { display: flex; gap: 3px; }
</style>
