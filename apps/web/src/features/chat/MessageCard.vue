<script setup lang="ts">
import { nextTick, onMounted, ref, watch } from 'vue';
import { t } from '../../i18n';
import type { TurnView } from '../../lib/events';
import { highlightCodeBlocks } from '../../lib/highlight';
import { markdownToText, renderMarkdown } from '../../lib/markdown';
import { useToastsStore } from '../../stores/toasts';
import { useUiStore } from '../../stores/ui';
import ToolCard from '../tools/ToolCard.vue';

const props = defineProps<{ entry: TurnView }>();
const emit = defineEmits<{ fork: [entry: TurnView]; edit: [entry: TurnView] }>();
const toasts = useToastsStore();
const ui = useUiStore();
const body = ref<HTMLElement>();
const html = ref('');

function render() {
  const parts: string[] = [];
  if (props.entry.thinking) {
    parts.push(
      `<details class="thinking"><summary>${t('chat.thinking')}</summary><div class="thinking-body">${renderMarkdown(props.entry.thinking)}</div></details>`,
    );
  }
  if (props.entry.text) parts.push(renderMarkdown(props.entry.text));
  html.value = parts.join('\n');
  void nextTick(() => {
    if (body.value) void highlightCodeBlocks(body.value);
  });
}

watch(() => [props.entry.text, props.entry.thinking], render, { immediate: true });

onMounted(() => {
  if (body.value) void highlightCodeBlocks(body.value);
});

async function copy() {
  const content = markdownToText(props.entry.text) || props.entry.text;
  try {
    await navigator.clipboard.writeText(content);
    toasts.success(t('toast.copied'));
  } catch {
    toasts.error(t('toast.copied'));
  }
}

function editPrompt() {
  ui.setDraft(props.entry.text);
  emit('edit', props.entry);
}

function forkHere() {
  emit('fork', props.entry);
}
</script>

<template>
  <ToolCard v-if="entry.role === 'tool' && entry.tool" :entry="entry" />
  <article v-else-if="entry.role === 'tool'" class="card tool" data-status="ok">
    <pre class="output">{{ entry.text }}</pre>
  </article>
  <article v-else class="card" :class="[entry.role, { hidden: entry.hidden, steered: entry.steered }]">
    <div class="card-head">
      <span class="role-label">
        {{ entry.role === 'user' ? (entry.steered ? t('chat.steer') : 'you') : 'omnicode' }}
        <span v-if="entry.hidden" class="badge">{{ t('chat.hiddenPrompt') }}</span>
        <span v-if="entry.model" class="badge">{{ entry.model }}</span>
      </span>
      <span v-if="entry.streaming" class="streaming-label">{{ t('chat.streaming') }}…</span>
      <span class="spacer" />
      <button v-if="entry.role === 'assistant' && entry.text" type="button" class="ghost mini" :title="t('chat.copyMessage')" @click="copy">
        {{ t('common.copy') }}
      </button>
      <button v-if="entry.role === 'user' && !entry.hidden" type="button" class="ghost mini" :title="t('chat.editPrompt')" @click="editPrompt">
        {{ t('common.edit') }}
      </button>
      <button v-if="entry.role === 'user' && !entry.steered" type="button" class="ghost mini" :title="t('chat.forkHere')" @click="forkHere">
        {{ t('chat.forkHere') }}
      </button>
    </div>
    <template v-if="entry.role === 'user'">
      <div class="user-text">{{ entry.text }}</div>
    </template>
    <template v-else>
      <div v-if="entry.text || entry.thinking" ref="body" class="markdown" v-html="html" />
      <span v-if="entry.streaming" class="caret" :aria-label="t('chat.streaming')">▍</span>
    </template>
  </article>
</template>

<style scoped>
.card {
  border: 1px solid var(--line);
  border-radius: var(--radius-lg);
  padding: 9px 12px;
  max-width: 920px;
  position: relative;
  min-width: 0;
}
.card.user {
  align-self: flex-end;
  background: var(--user-bubble);
  border-color: var(--line);
  max-width: min(760px, 92%);
}
.card.user.hidden {
  opacity: 0.7;
  border-style: dashed;
}
.card.assistant {
  align-self: flex-start;
  background: transparent;
  border-color: transparent;
  padding-left: 2px;
  padding-right: 2px;
  max-width: 920px;
  width: 100%;
}
.card-head {
  display: flex;
  align-items: center;
  gap: 6px;
  min-height: 20px;
  font-size: 11px;
  color: var(--text-muted);
}
.role-label {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-weight: var(--font-weight-medium);
  letter-spacing: 0.02em;
  text-transform: uppercase;
  font-size: 10px;
}
.spacer {
  flex: 1;
}
.mini {
  font-size: 11px;
  padding: 1px 6px;
  opacity: 0.75;
}
.mini:hover {
  opacity: 1;
}
.user-text {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  margin-top: 2px;
}
.streaming-label {
  color: var(--accent);
}
.card.assistant :deep(.thinking) {
  margin: 0 0 8px;
  padding: 6px 9px;
  border-left: 2px solid var(--line-strong);
  background: var(--surface-inset);
  border-radius: var(--radius-sm);
  font-size: 12px;
  color: var(--text-muted);
}
.card.assistant :deep(.thinking summary) {
  cursor: pointer;
  user-select: none;
  font-size: 11px;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}
.card.assistant :deep(.thinking-body) {
  margin-top: 6px;
}
.caret {
  display: inline-block;
  animation: blink 1s steps(2) infinite;
  opacity: 0.8;
  color: var(--accent);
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
