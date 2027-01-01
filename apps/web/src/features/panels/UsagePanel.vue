<script setup lang="ts">
// Usage/context panel (spec 0026b): token counter, seq cursor and the session
// runtime flags from the daemon.

import { onMounted, ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import { useChatStore } from '../../stores/chat';
import { useUiStore } from '../../stores/ui';

interface RuntimeView {
  session_id: string;
  prompt_running: boolean;
  permission_mode?: string | null;
  plan_mode: boolean;
  last_seq: number | null;
}

const props = defineProps<{ client: DaemonClient }>();
const chat = useChatStore();
const ui = useUiStore();
const runtime = ref<RuntimeView>();
const error = ref<string>();

onMounted(async () => {
  const id = ui.currentSession;
  if (!id) return;
  try {
    runtime.value = await props.client.request<RuntimeView>(
      'GET',
      `/api/v1/sessions/${encodeURIComponent(id)}/runtime`,
    );
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
});
</script>

<template>
  <section class="usage-panel">
    <h1>{{ t('usage.title') }}</h1>
    <dl>
      <dt>{{ t('usage.session') }}</dt>
      <dd><code>{{ ui.currentSession ?? '—' }}</code></dd>
      <dt>{{ t('usage.eventsApplied') }}</dt>
      <dd>{{ chat.chat.lastSeq }}</dd>
      <dt>{{ t('usage.contextTokens') }}</dt>
      <dd>{{ chat.chat.contextTokens?.toLocaleString() ?? t('usage.unknown') }}</dd>
      <dt>{{ t('usage.promptRunning') }}</dt>
      <dd>{{ runtime?.prompt_running ? t('common.yes') : t('common.no') }}</dd>
      <dt>{{ t('usage.permissionMode') }}</dt>
      <dd>{{ runtime?.permission_mode ?? '—' }}</dd>
      <dt>{{ t('usage.planMode') }}</dt>
      <dd>{{ runtime?.plan_mode ? t('usage.on') : t('usage.off') }}</dd>
    </dl>
    <p v-if="error" class="error">{{ error }}</p>
  </section>
</template>

<style scoped>
.usage-panel {
  padding: 12px 16px;
  overflow-y: auto;
}
h1 {
  font-size: var(--font-size-large);
  font-weight: var(--font-weight-medium);
}
dl {
  display: grid;
  grid-template-columns: 160px 1fr;
  gap: 6px 12px;
  font-size: var(--font-size-small);
}
dt {
  color: var(--text-muted);
}
dd {
  margin: 0;
}
.error {
  color: var(--palette-error);
}
</style>
