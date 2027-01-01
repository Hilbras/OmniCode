// Which session is open, which panel shows and the composer draft (spec 0026).

import { defineStore } from 'pinia';

export type DockPanel =
  'chat' | 'terminal' | 'tasks' | 'search' | 'usage' | 'mcp' | 'skills' | 'memory' | 'settings';

interface UiState {
  currentSession?: string;
  panel: DockPanel;
  sidebarOpen: boolean;
  draft: string;
  theme: 'dark' | 'light';
}

export const useUiStore = defineStore('ui', {
  state: (): UiState => ({
    panel: 'chat',
    sidebarOpen: true,
    draft: '',
    theme: 'dark',
  }),
  actions: {
    openSession(id: string) {
      this.currentSession = id;
      this.panel = 'chat';
    },
    setPanel(panel: DockPanel) {
      this.panel = panel;
    },
    toggleSidebar() {
      this.sidebarOpen = !this.sidebarOpen;
    },
    setTheme(theme: 'dark' | 'light') {
      this.theme = theme;
      document.documentElement.dataset.theme = theme;
    },
  },
});
