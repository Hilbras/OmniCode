<script setup lang="ts">
// Open-session header (WEB-14): editable title, workspace path, model/mode
// pills, token counter, info/fork/undo/export actions and a leases indicator.

import { computed, ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import { useChatStore } from '../../stores/chat';
import { useConfigStore } from '../../stores/config';
import { useRuntimeStore } from '../../stores/runtime';
import { useSessionsStore } from '../../stores/sessions';
import { useToastsStore } from '../../stores/toasts';
import { useUiStore } from '../../stores/ui';
import AppIcon from '../ui/AppIcon.vue';

const props = defineProps<{ client: DaemonClient }>();
const ui = useUiStore();
const sessions = useSessionsStore();
const runtime = useRuntimeStore();
const chat = useChatStore();
const config = useConfigStore();
const toasts = useToastsStore();
const editing = ref(false);
const titleDraft = ref('');

const session = computed(() => sessions.sessions.find((row) => row.id === ui.currentSession));
const title = computed(
  () => runtime.session?.title ?? session.value?.title ?? ui.currentSession ?? t('chat.noSession'),
);
const workDir = computed(() => runtime.session?.work_dir ?? session.value?.work_dir ?? '');
const modelLabel = computed(() => config.defaultModel ?? 'default');
const permission = computed(
  () => runtime.session?.permission_mode ?? runtime.runtime?.permission_mode ?? 'manual',
);
const planMode = computed(() => runtime.session?.plan_mode ?? runtime.runtime?.plan_mode ?? false);

function startRename() {
  titleDraft.value = title.value;
  editing.value = true;
}

async function saveRename() {
  const id = ui.currentSession;
  if (!id) return;
  const next = titleDraft.value.trim();
  editing.value = false;
  if (!next || next === title.value) return;
  try {
    const data = await props.client.request<{ session: { id: string; title: string } }>(
      'PATCH',
      `/api/v1/sessions/${encodeURIComponent(id)}`,
      { title: next },
    );
    if (data?.session) {
      sessions.upsert({ ...(session.value ?? { id }), ...data.session } as never);
      if (runtime.session) runtime.session = { ...runtime.session, title: next };
      toasts.success(t('toast.renamed'));
    }
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

async function forkHere() {
  const id = ui.currentSession;
  if (!id) return;
  try {
    const data = await props.client.request<{ session: { id: string } }>(
      'POST',
      `/api/v1/sessions/${encodeURIComponent(id)}/fork`,
      {},
    );
    if (data?.session?.id) {
      await sessions.refresh(props.client);
      ui.openSession(data.session.id);
      void chat.open(props.client, data.session.id);
      void runtime.load(props.client, data.session.id);
      toasts.success(t('toast.forked'));
    }
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

async function undoLast() {
  const id = ui.currentSession;
  if (!id) return;
  try {
    await props.client.request('POST', `/api/v1/sessions/${encodeURIComponent(id)}/undo`);
    await chat.open(props.client, id);
    void runtime.refreshRuntime(props.client, id);
    toasts.success(t('chat.undoLast'));
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

async function exportSession() {
  const id = ui.currentSession;
  if (!id) return;
  try {
    const data = await props.client.request<{ document: unknown }>(
      'GET',
      `/api/v1/sessions/${encodeURIComponent(id)}/export?include_history=true`,
    );
    const blob = new Blob([JSON.stringify(data.document ?? data, null, 2)], {
      type: 'application/json',
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `omnicode-${id}.json`;
    a.click();
    URL.revokeObjectURL(url);
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}
</script>

<template>
  <header class="session-head">
    <div class="title-row">
      <template v-if="editing">
        <input
          v-model="titleDraft"
          type="text"
          :aria-label="t('sidebar.renamePlaceholder')"
          @keydown.enter.prevent="saveRename"
          @keydown.esc.prevent="editing = false"
          @blur="saveRename"
        />
      </template>
      <template v-else>
        <h1 :title="title">{{ title }}</h1>
        <button type="button" class="ghost icon-btn" :aria-label="t('sidebar.rename')" :title="t('sidebar.rename')" @click="startRename">
          <AppIcon name="edit" :size="14" />
        </button>
      </template>
      <span class="spacer" />
      <span v-if="chat.chat.contextTokens !== undefined" class="tokens">
        {{ t('chat.tokens', { count: chat.chat.contextTokens.toLocaleString() }) }}
      </span>
      <button type="button" class="ghost icon-btn" :title="t('chat.sessionInfo')" :aria-label="t('chat.sessionInfo')" @click="ui.setPanel('usage')">
        <AppIcon name="info" :size="15" />
      </button>
    </div>
    <div class="meta-row">
      <span v-if="workDir" class="pill" :title="workDir"><AppIcon name="folder" :size="12" />{{ workDir }}</span>
      <span class="pill"><AppIcon name="bot" :size="12" />{{ modelLabel }}</span>
      <button type="button" class="pill clickable" :title="t('composer.permission')" @click="ui.setPanel('usage')">
        {{ t(`composer.permission.${permission}`) }}
      </button>
      <span v-if="planMode" class="badge accent">{{ t('composer.planMode') }}</span>
      <span v-if="runtime.session?.lease" class="badge">{{ t('terminal.controller') }}</span>
      <span class="spacer" />
      <button type="button" class="ghost mini" @click="forkHere">{{ t('sidebar.fork') }}</button>
      <button type="button" class="ghost mini" @click="undoLast">{{ t('chat.undoLast') }}</button>
      <button type="button" class="ghost mini" @click="exportSession">{{ t('sidebar.export') }}</button>
    </div>
  </header>
</template>

<style scoped>
.session-head {
  padding: 10px 16px 6px;
  display: flex;
  flex-direction: column;
  gap: 6px;
  border-bottom: 1px solid var(--line);
  background: color-mix(in srgb, var(--bg) 85%, transparent);
}
.title-row {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
h1 {
  font-size: 15px;
  margin: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text-strong);
}
.title-row input {
  flex: 1;
  min-width: 0;
}
.spacer {
  flex: 1;
}
.meta-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 5px;
  min-width: 0;
}
.pill {
  max-width: 320px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11px;
  padding: 1px 7px;
}
.pill.clickable {
  cursor: pointer;
}
.tokens {
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
}
.icon-btn {
  padding: 3px 5px;
  color: var(--text-muted);
}
.mini {
  font-size: 11px;
  padding: 1px 6px;
  color: var(--text-muted);
}
</style>
