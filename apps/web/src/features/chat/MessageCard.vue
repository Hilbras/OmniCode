<script setup lang="ts">
import { computed } from 'vue';
import { t } from '../../i18n';
import type { TurnView } from '../../lib/events';
import { renderMarkdown } from '../../lib/markdown';

const props = defineProps<{ entry: TurnView }>();
const html = computed(() => {
  const parts: string[] = [];
  if (props.entry.thinking) {
    parts.push(
      `<details class="thinking"><summary>${t('chat.thinking')}</summary>${renderMarkdown(props.entry.thinking)}</details>`,
    );
  }
  if (props.entry.text) parts.push(renderMarkdown(props.entry.text));
  return parts.join('\n');
});
</script>

<template>
  <article v-if="entry.role === 'tool' && entry.tool" class="card tool" :data-status="entry.tool.status">
    <header>
      <span class="name">{{ entry.tool.name || t('chat.tool') }}</span>
      <span class="badge">{{ entry.tool.status }}</span>
    </header>
    <pre v-if="entry.tool.args" class="args">{{ JSON.stringify(entry.tool.args) }}</pre>
    <pre v-if="entry.tool.output" class="output">{{ entry.tool.output }}</pre>
  </article>
  <article v-else class="card" :class="entry.role">
    <div class="markdown" v-html="html" />
    <span v-if="entry.streaming" class="caret" :aria-label="t('chat.streaming')">▍</span>
  </article>
</template>

<style scoped>
.card {
  border: 1px solid var(--border, #2a2a2a);
  border-radius: 8px;
  padding: 8px 12px;
  max-width: 900px;
}
.card.user {
  align-self: flex-end;
  background: color-mix(in srgb, var(--accent, #c9a227) 10%, transparent);
}
.card.tool[data-status='running'] {
  border-style: dashed;
}
.card.tool[data-status='error'] {
  border-color: var(--err, #b23a48);
}
.card header {
  display: flex;
  gap: 8px;
  align-items: center;
  font-size: 12px;
}
.badge {
  font-size: 10px;
  text-transform: uppercase;
  opacity: 0.7;
}
.args,
.output {
  margin: 6px 0 0;
  max-height: 200px;
  overflow: auto;
  font-size: 12px;
  white-space: pre-wrap;
}
.caret {
  display: inline-block;
  animation: blink 1s steps(2) infinite;
  opacity: 0.7;
}
@keyframes blink {
  50% {
    opacity: 0;
  }
}
@media (prefers-reduced-motion: reduce) {
  .caret {
    animation: none;
  }
}
</style>
