<script setup lang="ts">
// Panel host (WEB-07): maps one dock panel type to its lazy component and
// passes client + optional payload. Used by the right dock and main panel view.

import { type Component, defineAsyncComponent } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import type { DockPanel } from '../../stores/ui';
import BrowserPanel from '../panels/BrowserPanel.vue';
import BtwPanel from '../panels/BtwPanel.vue';
import DebugPanel from '../panels/DebugPanel.vue';
import DiffPanel from '../panels/DiffPanel.vue';
import FilesPanel from '../panels/FilesPanel.vue';
import GoalPanel from '../panels/GoalPanel.vue';
import HistoryPanel from '../panels/HistoryPanel.vue';
import McpPanel from '../panels/McpPanel.vue';
import MemoryPanel from '../panels/MemoryPanel.vue';
import SearchPanel from '../panels/SearchPanel.vue';
import SkillsPanel from '../panels/SkillsPanel.vue';
import UsagePanel from '../panels/UsagePanel.vue';
import SettingsPanel from '../shell/SettingsPanel.vue';
import TasksPanel from '../shell/TasksPanel.vue';

const TerminalPanel = defineAsyncComponent(() => import('../panels/TerminalPanel.vue'));

const props = defineProps<{ client: DaemonClient; type: DockPanel; payload?: string }>();

const table: Partial<Record<DockPanel, Component>> = {
  files: FilesPanel,
  diff: DiffPanel,
  history: HistoryPanel,
  terminal: TerminalPanel,
  tasks: TasksPanel,
  cron: TasksPanel,
  search: SearchPanel,
  usage: UsagePanel,
  mcp: McpPanel,
  skills: SkillsPanel,
  plugins: SkillsPanel,
  memory: MemoryPanel,
  btw: BtwPanel,
  goal: GoalPanel,
  debug: DebugPanel,
  browser: BrowserPanel,
  settings: SettingsPanel,
};

function componentFor(type: DockPanel): Component {
  return table[type] ?? UsagePanel;
}
</script>

<template>
  <component
    :is="componentFor(props.type)"
    :client="props.client"
    :payload="props.payload"
    :initial="props.type === 'cron' ? 'cron' : props.type === 'plugins' ? 'plugins' : undefined"
  />
</template>
