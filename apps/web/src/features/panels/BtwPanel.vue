<script setup lang="ts">
// `/btw` side-question panel (WEB-17): read-only side conversation that does
// not interrupt the running main turn.

import { computed, ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import { renderMarkdown } from '../../lib/markdown';
import { useBtwStore } from '../../stores/btw';
import { useUiStore } from '../../stores/ui';

const props = defineProps<{ client: DaemonClient }>();
const btw = useBtwStore();
const ui = useUiStore();
const prompt = ref('');
const entries = computed(() => btw.forSession(ui.currentSession));

async function ask() {
  const id = ui.currentSession;
  const text = prompt.value.trim();
  if (!id || !text) return;
  prompt.value = '';
  await btw.ask(props.client, id, text);
}
</script>

<template>
  <section class="panel">
    <header class="panel-header">
      <h1>{{ t('btw.title') }}</h1>
      <span class="spacer" />
      <span class="meta">{{ t('btw.history') }} ({{ entries.length }})</span>
    </header>
    <div class="panel-body">
      <p v-if="!entries.length" class="empty">{{ t('btw.empty') }}</p>
      <div v-for="entry in entries" :key="entry.id" class="entry">
        <p class="prompt">{{ entry.prompt }}</p>
        <p v-if="entry.pending" class="meta">{{ t('btw.thinking') }}</p>
        <p v-else-if="entry.error" class="error" role="alert">{{ t('btw.failed', { error: entry.error }) }}</p>
        <template v-else>
          <details v-if="entry.thinking" class="thinking" open>
            <summary>{{ t('chat.thinking') }}</summary>
            <div class="markdown" v-html="renderMarkdown(entry.thinking)" />
          </details>
          <div class="markdown answer" v-html="renderMarkdown(entry.answer ?? '')" />
          <div v-if="entry.toolCalls?.length" class="tool-calls">
            <span v-for="(call, index) in entry.toolCalls" :key="`${call.name}-${index}`" class="badge">{{ call.name }}</span>
          </div>
        </template>
      </div>
      <form class="ask" @submit.prevent="ask">
        <textarea v-model="prompt" rows="2" :placeholder="t('btw.placeholder')" :aria-label="t('btw.placeholder')" />
        <button type="submit" class="primary" :disabled="!prompt.trim() || !ui.currentSession">{{ t('btw.ask') }}</button>
      </form>
    </div>
  </section>
</template>

<style scoped>
.spacer { flex: 1; }
.entry { border: 1px solid var(--line); border-radius: var(--radius-lg); padding: 8px 10px; margin-bottom: 8px; background: var(--surface-inset); }
.prompt { margin: 0 0 6px; font-weight: var(--font-weight-medium); color: var(--text-strong); white-space: pre-wrap; }
.thinking { font-size: 12px; color: var(--text-muted); margin-bottom: 6px; }
.thinking summary { cursor: pointer; font-size: 11px; text-transform: uppercase; }
.tool-calls { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 4px; }
.ask { display: flex; flex-direction: column; gap: 6px; margin-top: 8px; }
.ask textarea { width: 100%; resize: vertical; }
.ask button { align-self: flex-end; }
</style>
