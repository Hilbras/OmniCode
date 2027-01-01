<script setup lang="ts">
import { ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import { useChatStore } from '../../stores/chat';
import { useUiStore } from '../../stores/ui';

const props = defineProps<{ client: DaemonClient }>();
const ui = useUiStore();
const chat = useChatStore();
const busy = ref(false);
const error = ref<string>();

async function send() {
  const sessionId = ui.currentSession;
  const text = ui.draft.trim();
  if (!sessionId || !text || busy.value) return;
  busy.value = true;
  error.value = undefined;
  try {
    await props.client.prompt(sessionId, text);
    ui.draft = '';
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    busy.value = false;
  }
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Enter' && !event.shiftKey) {
    event.preventDefault();
    void send();
  }
}
</script>

<template>
  <form class="composer" @submit.prevent="send">
    <textarea
      v-model="ui.draft"
      rows="3"
      :placeholder="t('composer.placeholder')"
      :aria-label="t('composer.label')"
      @keydown="onKeydown"
    />
    <div class="row">
      <button type="submit" class="primary" :disabled="busy || !ui.draft.trim()">
        {{ t('composer.send') }}
      </button>
      <span v-if="error" class="error" role="alert">{{ error }}</span>
      <span v-else-if="chat.chat.lastSeq" class="meta">
        {{ t('composer.seq', { seq: chat.chat.lastSeq }) }}
      </span>
    </div>
  </form>
</template>

<style scoped>
.composer {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 10px 16px 14px;
  border-top: 1px solid var(--border, #2a2a2a);
}
textarea {
  resize: vertical;
  min-height: 64px;
  padding: 8px;
  border-radius: 8px;
  border: 1px solid var(--border, #2a2a2a);
  background: transparent;
  color: inherit;
  font: inherit;
}
.row {
  display: flex;
  align-items: center;
  gap: 10px;
}
.error {
  color: var(--err, #b23a48);
  font-size: 12px;
}
.meta {
  font-size: 11px;
  opacity: 0.6;
}
</style>
