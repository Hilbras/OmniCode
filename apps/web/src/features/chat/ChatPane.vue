<script setup lang="ts">
import { computed } from 'vue';
import { t } from '../../i18n';
import { useChatStore } from '../../stores/chat';
import { useUiStore } from '../../stores/ui';
import MessageCard from './MessageCard.vue';

const chat = useChatStore();
const ui = useUiStore();
const entries = computed(() => chat.chat.entries);
</script>

<template>
  <section class="chat">
    <header class="head">
      <h1>{{ ui.currentSession ?? t('chat.noSession') }}</h1>
      <span v-if="chat.chat.contextTokens !== undefined" class="tokens">
        {{ t('chat.tokens', { count: chat.chat.contextTokens.toLocaleString() }) }}
      </span>
    </header>
    <p v-if="chat.chat.notice" class="notice">{{ chat.chat.notice }}</p>
    <div class="transcript" role="log" :aria-label="t('chat.transcript')">
      <MessageCard v-for="(entry, index) in entries" :key="`${entry.seq}-${index}`" :entry="entry" />
      <p v-if="!entries.length" class="empty">{{ t('chat.empty') }}</p>
    </div>
  </section>
</template>

<style scoped>
.chat {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
}
.head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  padding: 12px 16px 0;
}
h1 {
  font-size: 15px;
  margin: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tokens {
  font-size: 11px;
  opacity: 0.65;
}
.notice {
  margin: 8px 16px 0;
  padding: 6px 10px;
  border-left: 2px solid var(--accent, #c9a227);
  font-size: 12px;
  opacity: 0.85;
}
.transcript {
  flex: 1;
  overflow-y: auto;
  padding: 12px 16px 16px;
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-height: 0;
}
.empty {
  opacity: 0.5;
  font-size: 13px;
}
</style>
