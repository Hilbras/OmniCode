<script setup lang="ts">
import { defineAsyncComponent } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import { useUiStore } from '../../stores/ui';
import ChatPane from '../chat/ChatPane.vue';
import Composer from '../composer/Composer.vue';
import InteractionHost from '../interactions/InteractionHost.vue';
import FilesPanel from '../panels/FilesPanel.vue';
import McpPanel from '../panels/McpPanel.vue';
import MemoryPanel from '../panels/MemoryPanel.vue';
import SearchPanel from '../panels/SearchPanel.vue';
import SkillsPanel from '../panels/SkillsPanel.vue';
import UsagePanel from '../panels/UsagePanel.vue';
import SettingsPanel from './SettingsPanel.vue';
import Sidebar from './Sidebar.vue';
import TasksPanel from './TasksPanel.vue';

// xterm.js is the bulk of the bundle; load the terminal panel (and xterm)
// on demand so the initial chat shell stays small (spec 0026c).
const TerminalPanel = defineAsyncComponent(() => import('../panels/TerminalPanel.vue'));

const props = defineProps<{ client: DaemonClient; hasToken: boolean }>();
const ui = useUiStore();
</script>

<template>
  <div class="shell" :class="{ 'sidebar-collapsed': !ui.sidebarOpen }">
    <Sidebar v-if="ui.sidebarOpen" :client="props.client" />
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
        ☰
      </button>
      <p v-if="!props.hasToken" class="banner" role="status">
        {{ t('shell.noToken') }}
        <code>#token=…&amp;api=http://127.0.0.1:PORT</code>.
      </p>
      <template v-else>
        <ChatPane v-if="ui.panel === 'chat'" />
        <TerminalPanel v-else-if="ui.panel === 'terminal'" :client="props.client" />
        <TasksPanel v-else-if="ui.panel === 'tasks'" />
        <FilesPanel v-else-if="ui.panel === 'files'" :client="props.client" />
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
.show-sidebar {
  align-self: flex-start;
  margin: 8px 8px 0;
  padding: 4px 8px;
}
.banner {
  margin: 12px;
  padding: 10px 12px;
  border: 1px solid var(--border-weak);
  border-left: 2px solid var(--palette-warning);
  border-radius: var(--radius-lg);
  background: var(--surface-base);
}
/* Responsive down to tablet widths: the sidebar narrows instead of squeezing
   the main pane. */
@media (max-width: 1024px) {
  .shell {
    grid-template-columns: 220px minmax(0, 1fr);
    gap: 6px;
    padding: 6px;
  }
}
@media (max-width: 860px) {
  .shell {
    grid-template-columns: 180px minmax(0, 1fr);
  }
}
</style>
