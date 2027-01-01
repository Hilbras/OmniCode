<script setup lang="ts">
import type { DaemonClient } from '../../api/daemon';
import { useUiStore } from '../../stores/ui';
import ChatPane from '../chat/ChatPane.vue';
import Composer from '../composer/Composer.vue';
import InteractionHost from '../interactions/InteractionHost.vue';
import McpPanel from '../panels/McpPanel.vue';
import MemoryPanel from '../panels/MemoryPanel.vue';
import SearchPanel from '../panels/SearchPanel.vue';
import SkillsPanel from '../panels/SkillsPanel.vue';
import TerminalPanel from '../panels/TerminalPanel.vue';
import UsagePanel from '../panels/UsagePanel.vue';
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
        <TerminalPanel v-else-if="ui.panel === 'terminal'" :client="props.client" />
        <TasksPanel v-else-if="ui.panel === 'tasks'" />
        <SearchPanel v-else-if="ui.panel === 'search'" :client="props.client" />
        <UsagePanel v-else-if="ui.panel === 'usage'" :client="props.client" />
        <McpPanel v-else-if="ui.panel === 'mcp'" :client="props.client" />
        <SkillsPanel v-else-if="ui.panel === 'skills'" :client="props.client" />
        <MemoryPanel v-else-if="ui.panel === 'memory'" :client="props.client" />
        <SettingsPanel v-else />
        <Composer v-if="ui.panel === 'chat'" :client="props.client" />
      </template>
    </main>
    <InteractionHost :client="props.client" />
  </div>
</template>

<style scoped>
/* Dock layout: the shell is a padded canvas and the sidebar/main are dock
   surfaces with the reference's 12px radius and hairline border. */
.shell {
  display: grid;
  grid-template-columns: 264px minmax(0, 1fr);
  gap: 8px;
  height: 100vh;
  padding: 8px;
  background: var(--background-deep);
  box-sizing: border-box;
}
.shell.sidebar-collapsed {
  grid-template-columns: minmax(0, 1fr);
}
.main {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  border: 1px solid var(--border-muted);
  border-radius: var(--radius-dock);
  background: var(--background-base);
  box-shadow: var(--shadow-xs);
  overflow: clip;
}
.banner {
  margin: 12px;
  padding: 10px 12px;
  border: 1px solid var(--border-weak);
  border-left: 2px solid var(--palette-warning);
  border-radius: var(--radius-lg);
  background: var(--surface-base);
}
</style>
