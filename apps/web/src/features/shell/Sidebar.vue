<script setup lang="ts">
// Sidebar (WEB-13): workspace-grouped sessions, open/done/workspace tabs,
// pins, session actions, search, panel launcher rail and connection status.

import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import type { models } from '../../api/generated';
import { t } from '../../i18n';
import { useChatStore } from '../../stores/chat';
import { useRuntimeStore } from '../../stores/runtime';
import { useSessionsStore } from '../../stores/sessions';
import { useToastsStore } from '../../stores/toasts';
import { DOCK_PANELS, type DockPanel, useUiStore } from '../../stores/ui';
import { useWorkspacesStore } from '../../stores/workspaces';
import AppIcon from '../ui/AppIcon.vue';
import type { IconName } from '../ui/icons';

const props = defineProps<{ client: DaemonClient }>();
const sessions = useSessionsStore();
const ui = useUiStore();
const chat = useChatStore();
const runtime = useRuntimeStore();
const workspaces = useWorkspacesStore();
const toasts = useToastsStore();
const creating = ref(false);
const tab = ref<'open' | 'done' | 'workspaces'>('open');
const menuFor = ref<string>();
const editingId = ref<string>();
const titleDraft = ref('');
const editingWorkspace = ref<string>();
const workspaceDraft = ref('');

const groups = computed(() => {
  const source =
    tab.value === 'done' ? sessions.sessions.filter((row) => row.archived) : sessions.openSessions;
  const rows = source
    .filter((row) => {
      const needle = sessions.filter.trim().toLowerCase();
      if (!needle) return true;
      return `${row.title ?? ''} ${row.work_dir ?? ''}`.toLowerCase().includes(needle);
    })
    .slice();
  const map = new Map<string, models.SessionSummary[]>();
  for (const row of rows) {
    const key = row.work_dir ?? '';
    const list = map.get(key) ?? [];
    list.push(row);
    map.set(key, list);
  }
  return Array.from(map.entries())
    .map(([workDir, list]) => ({
      workDir,
      label: workspaces.labelFor(workDir),
      sessions: list.sort((a, b) => {
        const pinDiff = Number(workspaces.isPinned(b.id)) - Number(workspaces.isPinned(a.id));
        if (pinDiff !== 0) return pinDiff;
        return (b.updated_at ?? '').localeCompare(a.updated_at ?? '');
      }),
    }))
    .sort((a, b) => a.label.localeCompare(b.label));
});

function panelIcon(panel: DockPanel): IconName {
  const map: Partial<Record<DockPanel, IconName>> = {
    chat: 'chat',
    terminal: 'terminal',
    tasks: 'tasks',
    cron: 'clock',
    files: 'files',
    diff: 'diff',
    history: 'history',
    search: 'search',
    usage: 'usage',
    mcp: 'mcp',
    skills: 'skill',
    plugins: 'plugin',
    memory: 'memory',
    btw: 'message',
    goal: 'target',
    debug: 'bug',
    browser: 'globe',
    settings: 'settings',
  };
  return map[panel] ?? 'circle';
}

async function createSession(workDir?: string) {
  if (creating.value) return;
  creating.value = true;
  try {
    const session = await sessions.create(
      props.client,
      `Chat ${new Date().toLocaleString()}`,
      workDir,
    );
    ui.openSession(session.id);
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  } finally {
    creating.value = false;
  }
}

function openSession(id: string) {
  menuFor.value = undefined;
  ui.openSession(id);
}

async function togglePin(event: Event, id: string) {
  event.stopPropagation();
  await workspaces.togglePin(props.client, id);
}

async function archive(event: Event, row: models.SessionSummary) {
  event.stopPropagation();
  menuFor.value = undefined;
  try {
    await sessions.archive(props.client, row.id, !row.archived);
    toasts.success(row.archived ? t('toast.restored') : t('toast.archived'));
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

async function remove(event: Event, row: models.SessionSummary) {
  event.stopPropagation();
  menuFor.value = undefined;
  if (typeof window !== 'undefined' && !window.confirm(t('sidebar.deleteBody'))) return;
  try {
    await sessions.remove(props.client, row.id);
    if (ui.currentSession === row.id) {
      ui.currentSession = undefined;
      chat.sessionId = undefined;
    }
    toasts.success(t('toast.deleted'));
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

function beginRename(event: Event, row: models.SessionSummary) {
  event.stopPropagation();
  menuFor.value = undefined;
  editingId.value = row.id;
  titleDraft.value = row.title;
}

async function saveRename(row: models.SessionSummary) {
  const next = titleDraft.value.trim();
  editingId.value = undefined;
  if (!next || next === row.title) return;
  try {
    await sessions.rename(props.client, row.id, next);
    toasts.success(t('toast.renamed'));
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

function beginWorkspaceRename(workDir: string) {
  editingWorkspace.value = workDir;
  workspaceDraft.value = workspaces.labelFor(workDir);
}

async function saveWorkspaceRename() {
  const workDir = editingWorkspace.value;
  if (!workDir) return;
  editingWorkspace.value = undefined;
  await workspaces.renameWorkspace(props.client, workDir, workspaceDraft.value);
}

function toggleMenu(event: Event, id: string) {
  event.stopPropagation();
  menuFor.value = menuFor.value === id ? undefined : id;
}

function closeMenu() {
  menuFor.value = undefined;
}

onMounted(() => {
  void workspaces.load(props.client);
  document.addEventListener('click', closeMenu);
});
onBeforeUnmount(() => document.removeEventListener('click', closeMenu));
</script>

<template>
  <aside class="sidebar" :aria-label="t('shell.panels')">
    <header class="side-head">
      <span class="brand">
        <span class="brand-mark">◆</span>
        <strong>OmniCode</strong>
      </span>
      <button
        type="button"
        class="ghost icon-btn"
        :aria-label="t('shell.hideSidebar')"
        :title="t('shell.hideSidebar')"
        @click="ui.toggleSidebar()"
      >
        <AppIcon name="panel-right" :size="15" />
      </button>
    </header>
    <div class="actions-row">
      <button type="button" class="primary new-chat" :disabled="creating" @click="createSession()">
        <AppIcon name="plus" :size="14" /> {{ t('sidebar.newChat') }}
      </button>
      <button
        type="button"
        class="ghost icon-btn"
        :aria-label="t('search.placeholder')"
        :title="t('search.placeholder')"
        @click="ui.setPanel('search')"
      >
        <AppIcon name="search" :size="15" />
      </button>
    </div>
    <input
      v-model="sessions.filter"
      type="search"
      :placeholder="t('sidebar.searchSessions')"
      :aria-label="t('sidebar.searchSessions')"
    />
    <div class="tabs" role="tablist" :aria-label="t('sidebar.searchSessions')">
      <button type="button" role="tab" :aria-selected="tab === 'open'" :class="{ active: tab === 'open' }" @click="tab = 'open'">{{ t('sidebar.tabOpen') }}</button>
      <button type="button" role="tab" :aria-selected="tab === 'done'" :class="{ active: tab === 'done' }" @click="tab = 'done'">{{ t('sidebar.tabDone') }}</button>
      <button type="button" role="tab" :aria-selected="tab === 'workspaces'" :class="{ active: tab === 'workspaces' }" @click="tab = 'workspaces'">{{ t('sidebar.tabWorkspaces') }}</button>
    </div>

    <nav class="sessions" :aria-label="t('sidebar.searchSessions')">
      <template v-if="tab === 'workspaces'">
        <div v-for="group in groups" :key="`ws-${group.workDir}`" class="workspace-block">
          <div class="workspace-head">
            <template v-if="editingWorkspace === group.workDir">
              <input v-model="workspaceDraft" type="text" :aria-label="t('sidebar.workspaceLabel')" @keydown.enter.prevent="saveWorkspaceRename" @blur="saveWorkspaceRename" />
            </template>
            <template v-else>
              <button type="button" class="ghost workspace-label" :title="group.workDir" @dblclick="beginWorkspaceRename(group.workDir)">
                <AppIcon name="folder" :size="13" /> {{ group.label }}
                <span class="meta">{{ group.sessions.length }}</span>
              </button>
            </template>
            <button type="button" class="ghost icon-btn" :title="t('sidebar.newChatIn', { name: group.label })" :aria-label="t('sidebar.newChatIn', { name: group.label })" @click="createSession(group.workDir)">
              <AppIcon name="plus" :size="13" />
            </button>
            <button type="button" class="ghost icon-btn" :title="t('sidebar.rename')" :aria-label="t('sidebar.rename')" @click="beginWorkspaceRename(group.workDir)">
              <AppIcon name="edit" :size="12" />
            </button>
          </div>
          <button
            v-for="session in group.sessions"
            :key="session.id"
            type="button"
            class="session"
            :class="{ active: ui.currentSession === session.id }"
            :aria-current="ui.currentSession === session.id ? 'true' : undefined"
            :data-testid="`session-${session.id}`"
            @click="openSession(session.id)"
          >
            <span class="title">{{ session.title || session.id }}</span>
            <span class="meta">{{ workspaces.isPinned(session.id) ? t('sidebar.pinned') : (session.archived ? t('sidebar.archived') : session.updated_at) }}</span>
          </button>
          <p v-if="!group.sessions.length" class="empty">{{ t('sidebar.noSessions') }}</p>
        </div>
        <p v-if="!groups.length" class="empty">{{ t('sidebar.noWorkspaces') }} / {{ t('sidebar.noSessions') }}</p>
      </template>
      <template v-else>
        <template v-for="group in groups" :key="group.workDir || 'root'">
          <div class="workspace-head">
            <span class="workspace-label static"><AppIcon name="folder" :size="12" /> {{ group.label }}</span>
          </div>
          <div
            v-for="session in group.sessions"
            :key="session.id"
            class="session-row"
            :class="{ active: ui.currentSession === session.id }"
          >
            <template v-if="editingId === session.id">
              <input v-model="titleDraft" type="text" :aria-label="t('sidebar.renamePlaceholder')" @keydown.enter.prevent="saveRename(session)" @keydown.esc.prevent="editingId = undefined" @blur="saveRename(session)" @click.stop />
            </template>
            <template v-else>
              <button
                type="button"
                class="session"
                :class="{ active: ui.currentSession === session.id }"
                :aria-current="ui.currentSession === session.id ? 'true' : undefined"
                :data-testid="`session-${session.id}`"
                @click="openSession(session.id)"
              >
                <span class="title">
                  <AppIcon v-if="workspaces.isPinned(session.id)" name="pin" :size="11" />
                  {{ session.title || session.id }}
                </span>
                <span class="meta">{{ session.archived ? t('sidebar.archived') : (session.last_prompt ? session.last_prompt.slice(0, 42) : '') }}</span>
              </button>
              <button type="button" class="ghost icon-btn row-menu" :aria-label="t('sidebar.sessionActions')" :title="t('sidebar.sessionActions')" @click="toggleMenu($event, session.id)">
                <AppIcon name="more" :size="14" />
              </button>
              <div v-if="menuFor === session.id" class="row-actions" @click.stop>
                <button type="button" class="ghost mini" @click="beginRename($event, session)">{{ t('sidebar.rename') }}</button>
                <button type="button" class="ghost mini" @click="togglePin($event, session.id)">{{ workspaces.isPinned(session.id) ? t('sidebar.unpin') : t('sidebar.pin') }}</button>
                <button type="button" class="ghost mini" @click="archive($event, session)">{{ session.archived ? t('sidebar.restore') : t('sidebar.archive') }}</button>
                <button type="button" class="ghost mini danger" @click="remove($event, session)">{{ t('sidebar.delete') }}</button>
              </div>
            </template>
          </div>
        </template>
        <p v-if="!groups.length" class="empty">{{ tab === 'done' ? t('settings.noArchived') : t('sidebar.noSessions') }}</p>
      </template>
    </nav>

    <footer class="side-foot">
      <nav class="rail" :aria-label="t('shell.panels')">
        <button
          v-for="panel in DOCK_PANELS"
          :key="panel"
          type="button"
          class="ghost rail-btn"
          :class="{ on: ui.panel === panel }"
          :aria-pressed="ui.panel === panel"
          :aria-label="t(`panel.${panel}`)"
          :title="t(`panel.${panel}`)"
          :data-testid="`panel-${panel}`"
          @click="ui.setPanel(panel)"
        >
          <AppIcon :name="panelIcon(panel)" :size="15" />
          <span class="rail-label">{{ t(`panel.${panel}`) }}</span>
        </button>
      </nav>
      <div class="status-row">
        <span
          class="status"
          :class="{ live: chat.connected }"
          role="status"
          aria-live="polite"
          :aria-label="t('shell.connection')"
          data-testid="connection-status"
        >
          <span class="dot" :class="{ live: chat.connected }" />
          {{ chat.connected ? t('shell.live') : t('shell.offline') }}
        </span>
        <button type="button" class="ghost icon-btn" :title="t('panel.settings')" :aria-label="t('panel.settings')" @click="ui.setPanel('settings')">
          <AppIcon name="settings" :size="15" />
        </button>
        <button type="button" class="ghost icon-btn" :title="ui.theme === 'dark' ? t('settings.theme.light') : t('settings.theme.dark')" :aria-label="ui.theme === 'dark' ? t('settings.theme.light') : t('settings.theme.dark')" @click="ui.setTheme(ui.theme === 'dark' ? 'light' : 'dark')">
          <AppIcon :name="ui.theme === 'dark' ? 'sun' : 'moon'" :size="15" />
        </button>
      </div>
      <p v-if="runtime.session?.permission_mode || runtime.session?.plan_mode" class="meta side-meta">
        {{ runtime.session?.permission_mode ?? 'manual' }} · {{ runtime.session?.plan_mode ? t('composer.planMode') : 'chat' }}
      </p>
    </footer>
  </aside>
</template>

<style scoped src="./sidebar.css"></style>
