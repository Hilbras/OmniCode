<script setup lang="ts">
// App shell (WEB-06/07): three-region desktop layout — resizable sidebar,
// main view with chat/composer, tabbed right dock, bottom terminal dock —
// plus session routing, global shortcuts, auth/onboarding hosts and toasts.

import { onBeforeUnmount, onMounted, watch } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import { matchAction } from '../../lib/keymap';
import { useChatStore } from '../../stores/chat';
import { usePanelsStore } from '../../stores/panels';
import { useRuntimeStore } from '../../stores/runtime';
import { useSessionsStore } from '../../stores/sessions';
import { useUiStore } from '../../stores/ui';
import AuthDialog from '../auth/AuthDialog.vue';
import ChatPane from '../chat/ChatPane.vue';
import Composer from '../composer/Composer.vue';
import InteractionHost from '../interactions/InteractionHost.vue';
import OnboardingWizard from '../onboarding/OnboardingWizard.vue';
import PanelDock from '../panel/PanelDock.vue';
import PanelHost from '../panel/PanelHost.vue';
import TerminalDock from '../panels/TerminalDock.vue';
import AppIcon from '../ui/AppIcon.vue';
import ToastHost from '../ui/ToastHost.vue';
import Sidebar from './Sidebar.vue';

const props = defineProps<{ client: DaemonClient; hasToken: boolean; bootError?: string }>();
const ui = useUiStore();
const sessions = useSessionsStore();
const chat = useChatStore();
const runtime = useRuntimeStore();
const panels = usePanelsStore();

let unauthorizedOff: (() => void) | undefined;

function syncUrl(sessionId: string) {
  try {
    const url = new URL(window.location.href);
    url.searchParams.set('session', sessionId);
    window.history.replaceState(null, '', `${url.pathname}${url.search}`);
  } catch {
    /* history may be unavailable */
  }
}

function urlSession(): string | null {
  try {
    return new URLSearchParams(window.location.search).get('session');
  } catch {
    return null;
  }
}

async function newSession() {
  try {
    const session = await sessions.create(props.client, `Chat ${new Date().toLocaleString()}`);
    ui.openSession(session.id);
  } catch {
    /* surfaced by the toast in Sidebar when relevant */
  }
}

async function cancelTurn() {
  const id = ui.currentSession;
  if (!id) return;
  try {
    await props.client.cancel(id);
  } catch {
    /* ignore */
  }
}

function onGlobalKeydown(event: KeyboardEvent) {
  if (!props.hasToken) return;
  const target = event.target as HTMLElement | null;
  const tag = target?.tagName ?? '';
  const typing =
    tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || Boolean(target?.isContentEditable);
  if (matchAction(event, 'newSession')) {
    event.preventDefault();
    void newSession();
    return;
  }
  if (matchAction(event, 'searchSessions')) {
    event.preventDefault();
    ui.setPanel('search');
    return;
  }
  if (matchAction(event, 'toggleSidebar')) {
    event.preventDefault();
    ui.toggleSidebar();
    return;
  }
  if (matchAction(event, 'toggleDock')) {
    if (!ui.currentSession) return;
    event.preventDefault();
    if (panels.tabs.length) panels.setOpen(!panels.open);
    else panels.openPanel('files', t('panel.files'));
    return;
  }
  if (matchAction(event, 'toggleTerminal')) {
    if (!ui.currentSession) return;
    event.preventDefault();
    panels.setTerminalOpen(!panels.terminalOpen);
    return;
  }
  if (matchAction(event, 'openSettings')) {
    event.preventDefault();
    ui.setPanel('settings');
    return;
  }
  if (matchAction(event, 'openFiles')) {
    if (!ui.currentSession) return;
    event.preventDefault();
    panels.openPanel('files', t('panel.files'));
    return;
  }
  if (matchAction(event, 'openDiff')) {
    if (!ui.currentSession) return;
    event.preventDefault();
    panels.openPanel('diff', t('panel.diff'));
    return;
  }
  if (matchAction(event, 'nextPanelTab') || matchAction(event, 'previousPanelTab')) {
    if (!panels.open || panels.tabs.length < 2) return;
    event.preventDefault();
    const index = panels.tabs.findIndex((tab) => tab.id === panels.activeId);
    const delta = matchAction(event, 'nextPanelTab') ? 1 : -1;
    const next = panels.tabs[(index + delta + panels.tabs.length) % panels.tabs.length];
    if (next) panels.activateTab(next.id);
    return;
  }
  if (matchAction(event, 'cancelTurn') && chat.chat.promptRunning && !typing) {
    event.preventDefault();
    void cancelTurn();
  }
}

function startSidebarResize(event: MouseEvent) {
  event.preventDefault();
  const onMove = (move: MouseEvent) => ui.setSidebarWidth(move.clientX - 8);
  const onUp = () => {
    document.removeEventListener('mousemove', onMove);
    document.removeEventListener('mouseup', onUp);
  };
  document.addEventListener('mousemove', onMove);
  document.addEventListener('mouseup', onUp);
}

watch(
  () => ui.currentSession,
  (id) => {
    if (!id) return;
    syncUrl(id);
    if (chat.sessionId !== id) void chat.open(props.client, id);
    void runtime.load(props.client, id);
    void panels.switchSession(props.client, id);
  },
  { immediate: true },
);

watch(
  () => sessions.sessions.length,
  () => {
    if (ui.currentSession) return;
    const wanted = urlSession();
    if (wanted && sessions.sessions.some((row) => row.id === wanted)) {
      ui.openSession(wanted);
    }
  },
  { immediate: true },
);

onMounted(() => {
  window.addEventListener('keydown', onGlobalKeydown);
  if (props.hasToken) {
    void runtime.loadMeta(props.client);
    void panels.load(props.client, ui.currentSession);
    if (typeof props.client.onUnauthorized === 'function') {
      unauthorizedOff = props.client.onUnauthorized(() => ui.openAuthDialog(true));
    }
  }
});

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onGlobalKeydown);
  unauthorizedOff?.();
});
</script>

<template>
  <div
    class="shell"
    :class="{ 'sidebar-collapsed': !ui.sidebarOpen }"
    :style="{ gridTemplateColumns: ui.sidebarOpen ? `${ui.sidebarWidth}px 5px minmax(0, 1fr)` : 'minmax(0, 1fr)' }"
  >
    <Sidebar v-if="ui.sidebarOpen" :client="props.client" />
    <div
      v-if="ui.sidebarOpen"
      class="sidebar-resizer"
      role="separator"
      aria-orientation="vertical"
      :aria-label="t('shell.hideSidebar')"
      @mousedown="startSidebarResize"
    />
    <div class="work">
      <div class="work-top">
        <main class="main" :aria-label="t('shell.main')">
          <button
            v-if="!ui.sidebarOpen"
            type="button"
            class="ghost show-sidebar"
            data-testid="show-sidebar"
            :aria-label="t('shell.showSidebar')"
            :title="t('shell.showSidebar')"
            @click="ui.toggleSidebar()"
          >
            <AppIcon name="menu" :size="16" />
          </button>
          <p v-if="props.bootError" class="banner" role="alert">{{ props.bootError }}</p>
          <p v-else-if="!props.hasToken" class="banner" role="status">
            {{ t('shell.noToken') }}
            <code>#token=…&amp;api=http://127.0.0.1:PORT</code>.
          </p>
          <template v-else>
            <template v-if="ui.panel === 'chat'">
              <ChatPane :client="props.client" />
              <Composer :client="props.client" />
            </template>
            <PanelHost v-else :client="props.client" :type="ui.panel" />
          </template>
        </main>
        <PanelDock v-if="props.hasToken" :client="props.client" />
      </div>
      <TerminalDock v-if="props.hasToken && panels.terminalOpen && ui.currentSession" :client="props.client" />
    </div>
    <InteractionHost v-if="props.hasToken" :client="props.client" />
    <ToastHost />
    <AuthDialog v-if="ui.authDialogOpen" :client="props.client" />
    <OnboardingWizard v-if="ui.onboardingOpen && props.hasToken" :client="props.client" />
  </div>
</template>

<style scoped>
.shell {
  display: grid;
  height: 100vh;
  padding: 8px;
  gap: 0;
  background: var(--background-deep);
  box-sizing: border-box;
  overflow: hidden;
}
.sidebar-resizer {
  cursor: col-resize;
  background: transparent;
  border-radius: 3px;
  margin: 0 1px;
}
.sidebar-resizer:hover {
  background: var(--accent-soft);
}
.work {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
  min-height: 0;
}
.work-top {
  display: flex;
  gap: 8px;
  flex: 1;
  min-height: 0;
  min-width: 0;
}
.main {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
  min-height: 0;
  border: 1px solid var(--line);
  border-radius: var(--radius-dock);
  background: var(--bg);
  overflow: hidden;
  position: relative;
}
.show-sidebar {
  position: absolute;
  left: 6px;
  top: 8px;
  z-index: 15;
  padding: 5px 7px;
}
.banner {
  margin: 12px;
  padding: 10px 12px;
  border: 1px solid var(--line);
  border-left: 2px solid var(--warn);
  border-radius: var(--radius-lg);
  background: var(--surface);
  font-size: 13px;
}
.web-embed .main {
  min-height: 0;
}
@media (max-width: 1024px) {
  .shell {
    padding: 5px;
  }
  .work {
    gap: 5px;
  }
  .work-top {
    gap: 5px;
  }
}
@media (max-width: 860px) {
  .work-top {
    flex-direction: column;
  }
  .dock {
    width: 100% !important;
    max-width: none;
    max-height: 45vh;
  }
}
</style>
