<script setup lang="ts">
import type { DaemonClient } from '../../api/daemon';
import { useUiStore } from '../../stores/ui';
import ChatPane from '../chat/ChatPane.vue';
import Composer from '../composer/Composer.vue';
import InteractionHost from '../interactions/InteractionHost.vue';
import SettingsPanel from './SettingsPanel.vue';
import Sidebar from './Sidebar.vue';
import TasksPanel from './TasksPanel.vue';

const props = defineProps<{ client: DaemonClient; hasToken: boolean }>();
const ui = useUiStore();
</script>

<template>
  <div class="shell" :class="{ 'sidebar-collapsed': !ui.sidebarOpen }">
    <Sidebar v-if="ui.sidebarOpen" :client="props.client" />
    <main class="main">
      <p v-if="!props.hasToken" class="banner">
        Open the daemon's bootstrap URL (it carries the token in the URL fragment), or set
        <code>#token=…&amp;api=http://127.0.0.1:PORT</code>.
      </p>
      <template v-else>
        <ChatPane v-if="ui.panel === 'chat'" />
        <TasksPanel v-else-if="ui.panel === 'tasks'" />
        <SettingsPanel v-else />
        <Composer v-if="ui.panel === 'chat'" :client="props.client" />
      </template>
    </main>
    <InteractionHost :client="props.client" />
  </div>
</template>

<style scoped>
.shell {
  display: grid;
  grid-template-columns: 280px 1fr;
  height: 100vh;
}
.shell.sidebar-collapsed {
  grid-template-columns: 1fr;
}
.main {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.banner {
  margin: 12px;
  padding: 10px 12px;
  border: 1px solid var(--warn-border, #a97a1f);
  border-radius: 8px;
}
</style>
