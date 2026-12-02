import { defineAsyncComponent, type Component } from 'vue';
import type { PanelTabType } from '@vendor/app-client/panel';

export const panelComponents: Partial<Record<PanelTabType, Component>> = {
  file: defineAsyncComponent(() => import('../../vendor/app-components/src/FilePreviewPanel.vue')),
  files: defineAsyncComponent(() => import('../../vendor/app-components/src/FilesPanel.vue')),
  diff: defineAsyncComponent(() => import('../../vendor/app-components/src/chat/DiffView.vue')),
  'turn-diff': defineAsyncComponent(() => import('../../vendor/app-components/src/chat/TurnDiffPanel.vue')),
  compaction: defineAsyncComponent(() => import('../../vendor/app-components/src/chat/ThinkingPanel.vue')),
  agent: defineAsyncComponent(() => import('../../vendor/app-components/src/chat/AgentPanel.vue')),
  btw: defineAsyncComponent(() => import('../../vendor/app-components/src/chat/SideChatPanel.vue')),
  inspector: defineAsyncComponent(() => import('../../vendor/app-components/src/panel/InspectorPane.vue')),
  context: defineAsyncComponent(() => import('../../inspector/ContextPanel.vue')),
};
