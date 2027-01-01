<script setup lang="ts">
import { ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { useChatStore } from '../../stores/chat';
import { useSessionsStore } from '../../stores/sessions';
import { useUiStore } from '../../stores/ui';

const props = defineProps<{ client: DaemonClient }>();
const sessions = useSessionsStore();
const ui = useUiStore();
const chat = useChatStore();
const creating = ref(false);

function open(id: string) {
  ui.openSession(id);
}

async function createSession() {
  if (creating.value) return;
  creating.value = true;
  try {
    const session = await sessions.create(props.client, `Chat ${new Date().toLocaleString()}`);
    ui.openSession(session.id);
  } finally {
    creating.value = false;
  }
}
</script>

<template>
  <aside class="sidebar">
    <header>
      <strong>OmniCode</strong>
      <button type="button" class="ghost" @click="ui.toggleSidebar()">‹</button>
    </header>
    <button type="button" class="primary" :disabled="creating" @click="createSession">
      New chat
    </button>
    <input v-model="sessions.filter" type="search" placeholder="Search sessions" />
    <nav class="sessions">
      <button
        v-for="session in sessions.visible"
        :key="session.id"
        type="button"
        class="session"
        :class="{ active: ui.currentSession === session.id }"
        @click="open(session.id)"
      >
        <span class="title">{{ session.title || session.id }}</span>
        <span class="meta">{{ session.last_seq }} events</span>
      </button>
      <p v-if="!sessions.visible.length" class="empty">No sessions yet.</p>
    </nav>
    <footer>
      <nav class="rail">
        <button type="button" class="ghost" :class="{ on: ui.panel === 'chat' }" @click="ui.setPanel('chat')">
          Chat
        </button>
        <button type="button" class="ghost" :class="{ on: ui.panel === 'terminal' }" @click="ui.setPanel('terminal')">
          Terminal
        </button>
        <button type="button" class="ghost" :class="{ on: ui.panel === 'tasks' }" @click="ui.setPanel('tasks')">
          Tasks
        </button>
        <button type="button" class="ghost" :class="{ on: ui.panel === 'search' }" @click="ui.setPanel('search')">
          Search
        </button>
        <button type="button" class="ghost" :class="{ on: ui.panel === 'usage' }" @click="ui.setPanel('usage')">
          Usage
        </button>
        <button type="button" class="ghost" :class="{ on: ui.panel === 'mcp' }" @click="ui.setPanel('mcp')">MCP</button>
        <button type="button" class="ghost" :class="{ on: ui.panel === 'skills' }" @click="ui.setPanel('skills')">
          Skills
        </button>
        <button type="button" class="ghost" :class="{ on: ui.panel === 'memory' }" @click="ui.setPanel('memory')">
          Memory
        </button>
        <button type="button" class="ghost" :class="{ on: ui.panel === 'settings' }" @click="ui.setPanel('settings')">
          Settings
        </button>
      </nav>
      <span class="status" :class="{ live: chat.connected }">
        {{ chat.connected ? 'live' : 'offline' }}
      </span>
    </footer>
  </aside>
</template>

<style scoped>
.sidebar {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px;
  min-height: 0;
  border: 1px solid var(--border-muted);
  border-radius: var(--radius-dock);
  background: var(--background-layer-01);
  box-shadow: var(--shadow-xs);
}
header,
footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
footer {
  flex-direction: column;
  align-items: stretch;
}
.rail {
  display: flex;
  flex-wrap: wrap;
  gap: 2px;
}
.rail button {
  font-size: var(--font-size-small);
  padding: 4px 8px;
}
.rail button.on {
  background: var(--surface-raised);
  border-color: var(--border-weak);
}
.sessions {
  display: flex;
  flex-direction: column;
  gap: 4px;
  overflow-y: auto;
  flex: 1;
  min-height: 0;
}
.session {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  padding: 8px;
  border: 1px solid transparent;
  border-radius: 6px;
  background: transparent;
  text-align: left;
}
.session:hover {
  background: var(--surface-raised);
}
.session.active {
  border-color: var(--border-focus);
  background: var(--surface-raised);
}
.title {
  font-size: var(--font-size-small);
  font-weight: var(--font-weight-medium);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 220px;
}
.meta,
.empty,
.status {
  font-size: 11px;
  opacity: 0.65;
}
.status.live {
  color: var(--ok, #4caf50);
  opacity: 1;
}
</style>
