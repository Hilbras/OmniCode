<script setup lang="ts">
// Chat pane (WEB-10/14): session header, notices, goal/todo dock, virtualized
// transcript, local find and follow-end/jump-to-bottom behaviour.

import { computed, nextTick, onMounted, ref, watch } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import type { TurnView } from '../../lib/events';
import { useChatStore } from '../../stores/chat';
import { useRuntimeStore } from '../../stores/runtime';
import { useToastsStore } from '../../stores/toasts';
import { useUiStore } from '../../stores/ui';
import AppIcon from '../ui/AppIcon.vue';
import GoalTodoDock from './GoalTodoDock.vue';
import MessageCard from './MessageCard.vue';
import SessionHeader from './SessionHeader.vue';
import VirtualList from './VirtualList.vue';

const props = defineProps<{ client: DaemonClient }>();
const chat = useChatStore();
const ui = useUiStore();
const runtime = useRuntimeStore();
const toasts = useToastsStore();
const scroller = ref<HTMLElement>();
const following = ref(true);
const scrollTop = ref(0);
const viewport = ref(640);
const findOpen = ref(false);
const findText = ref('');

const entries = computed(() => chat.chat.entries);
const matches = computed(() => {
  const needle = findText.value.trim().toLowerCase();
  if (!needle) return 0;
  return entries.value.filter((entry) => entryText(entry).toLowerCase().includes(needle)).length;
});

function entryText(entry: TurnView): string {
  return `${entry.text} ${entry.thinking ?? ''} ${entry.tool?.name ?? ''} ${entry.tool?.output ?? ''}`;
}

function isNearBottom(el: HTMLElement): boolean {
  return el.scrollHeight - el.scrollTop - el.clientHeight < 80;
}

function onScroll() {
  const el = scroller.value;
  if (!el) return;
  scrollTop.value = el.scrollTop;
  viewport.value = el.clientHeight || 640;
  following.value = isNearBottom(el);
}

function scrollToBottom() {
  const el = scroller.value;
  if (!el) return;
  el.scrollTop = el.scrollHeight;
  following.value = true;
  scrollTop.value = el.scrollTop;
}

watch(
  () => [
    entries.value.length,
    entries.value.at(-1)?.text,
    entries.value.at(-1)?.thinking,
    entries.value.at(-1)?.tool?.status,
  ],
  async () => {
    if (!following.value) return;
    await nextTick();
    scrollToBottom();
  },
);

onMounted(() => {
  const el = scroller.value;
  if (el) {
    viewport.value = el.clientHeight || 640;
    scrollToBottom();
  }
});

function onEdit(entry: TurnView) {
  ui.setDraft(entry.text);
  toasts.push(t('chat.editPrompt'), 'info', 2000);
  document.querySelector<HTMLTextAreaElement>('form.composer textarea')?.focus();
}

async function onFork(entry: TurnView) {
  const id = ui.currentSession;
  if (!id) return;
  try {
    const data = await props.client.request<{ session: { id: string } }>(
      'POST',
      `/api/v1/sessions/${encodeURIComponent(id)}/fork`,
      entry.seq ? { at_seq: entry.seq } : {},
    );
    if (data?.session?.id) {
      ui.openSession(data.session.id);
      void chat.open(props.client, data.session.id);
      void runtime.load(props.client, data.session.id);
    }
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

async function copyConversation() {
  const text = entries.value
    .map(
      (entry) =>
        `${entry.role === 'user' ? 'User' : entry.role === 'tool' ? `Tool ${entry.tool?.name ?? ''}` : 'Assistant'}:\n${entry.text}`,
    )
    .join('\n\n');
  try {
    await navigator.clipboard.writeText(text);
    toasts.success(t('toast.copiedConversation'));
  } catch {
    toasts.error(t('toast.copiedConversation'));
  }
}
</script>

<template>
  <section class="chat">
    <SessionHeader :client="props.client" />
    <div class="chat-tools">
      <span v-if="chat.chat.promptRunning" class="badge accent"><AppIcon name="sparkles" :size="11" />{{ t('chat.running') }}</span>
      <span v-if="chat.loading" class="meta">{{ t('common.loading') }}</span>
      <span v-if="!chat.connected && ui.currentSession" class="badge">{{ t('shell.offline') }}</span>
      <span class="spacer" />
      <button v-if="entries.length" type="button" class="ghost mini" @click="copyConversation">{{ t('chat.copyConversation') }}</button>
      <button type="button" class="ghost mini" :aria-expanded="findOpen" @click="findOpen = !findOpen">
        <AppIcon name="search" :size="13" /> {{ t('chat.transcriptSearch') }}
      </button>
      <input
        v-if="findOpen"
        v-model="findText"
        type="search"
        class="find-input"
        :placeholder="t('chat.transcriptSearchPlaceholder')"
        :aria-label="t('chat.transcriptSearch')"
      />
      <span v-if="findOpen && findText" class="meta">
        {{ matches ? t('chat.searchMatches', { count: matches }) : t('chat.noMatches') }}
      </span>
    </div>
    <p v-if="chat.chat.notice" class="notice" role="status">{{ chat.chat.notice }}</p>
    <p v-if="chat.error" class="notice error" role="alert">{{ chat.error }}</p>
    <div v-if="runtime.queue.length" class="queue-strip">
      <span class="meta">{{ t('chat.queued') }} ({{ runtime.queue.length }})</span>
      <span v-for="item in runtime.queue.slice(0, 4)" :key="item.item_id" class="badge">{{ item.text ?? item.kind }}</span>
    </div>
    <GoalTodoDock :client="props.client" />
    <div ref="scroller" class="transcript" role="log" :aria-label="t('chat.transcript')" @scroll="onScroll">
      <VirtualList
        :items="entries"
        :key-fn="(_, index) => `${entries[index]?.seq ?? index}-${index}`"
        :scroll-top="scrollTop"
        :viewport="viewport"
      >
        <template #default="{ item }">
          <MessageCard :entry="item as TurnView" @edit="onEdit" @fork="onFork" />
        </template>
      </VirtualList>
      <div v-if="!entries.length && !chat.loading" class="empty-state">
        <h2>{{ t('chat.emptyTitle') }}</h2>
        <p class="meta">{{ t('chat.emptyHint') }}</p>
      </div>
    </div>
    <button v-if="!following" type="button" class="jump-bottom" @click="scrollToBottom">
      <AppIcon name="chevron-down" :size="13" /> {{ t('chat.jumpToBottom') }}
    </button>
  </section>
</template>

<style scoped>
.chat {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  position: relative;
}
.chat-tools {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  padding: 6px 16px 0;
}
.spacer {
  flex: 1;
}
.mini {
  font-size: 11px;
  padding: 2px 6px;
  color: var(--text-muted);
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
.find-input {
  width: 190px;
  padding: 3px 7px;
  font-size: 12px;
}
.notice {
  margin: 8px 16px 0;
  padding: 6px 10px;
  border-left: 2px solid var(--accent);
  border-radius: var(--radius-sm);
  background: var(--accent-soft);
  font-size: 12px;
  white-space: pre-wrap;
}
.notice.error {
  border-left-color: var(--err);
  background: color-mix(in srgb, var(--err) 12%, transparent);
  color: var(--err);
}
.queue-strip {
  margin: 6px 16px 0;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 5px;
}
.transcript {
  flex: 1;
  overflow-y: auto;
  padding: 12px 16px 18px;
  min-height: 0;
  scroll-behavior: smooth;
}
.empty-state {
  margin: 12vh auto 0;
  text-align: center;
  max-width: 460px;
}
.empty-state h2 {
  font-size: 18px;
  margin: 0 0 6px;
  color: var(--text-strong);
}
.jump-bottom {
  position: absolute;
  right: 20px;
  bottom: 14px;
  z-index: 5;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 11px;
  padding: 4px 9px;
  border-radius: 999px;
  background: var(--surface-2);
  border-color: var(--line-strong);
  box-shadow: var(--shadow-xs);
}
@media (prefers-reduced-motion: reduce) {
  .transcript {
    scroll-behavior: auto;
  }
}
</style>
