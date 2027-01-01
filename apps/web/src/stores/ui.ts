// Which session is open, which panel shows, the composer draft and the
// persisted theme (spec 0026 / 0026c).

import { defineStore } from 'pinia';
import { PREF_THEME, readPref, writePref } from '../lib/prefs';

export type DockPanel =
  | 'chat'
  | 'terminal'
  | 'tasks'
  | 'files'
  | 'search'
  | 'usage'
  | 'mcp'
  | 'skills'
  | 'memory'
  | 'settings';

export type Theme = 'dark' | 'light';

export const DOCK_PANELS: readonly DockPanel[] = [
  'chat',
  'terminal',
  'tasks',
  'files',
  'search',
  'usage',
  'mcp',
  'skills',
  'memory',
  'settings',
];

function storedTheme(): Theme {
  return readPref(PREF_THEME) === 'light' ? 'light' : 'dark';
}

function applyTheme(theme: Theme): void {
  if (typeof document !== 'undefined') document.documentElement.dataset.theme = theme;
}

interface UiState {
  currentSession?: string;
  panel: DockPanel;
  sidebarOpen: boolean;
  draft: string;
  theme: Theme;
}

export const useUiStore = defineStore('ui', {
  state: (): UiState => ({
    panel: 'chat',
    sidebarOpen: true,
    draft: '',
    theme: storedTheme(),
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
    /** Apply the stored/default theme to `<html>` (called at boot). */
    initTheme() {
      applyTheme(this.theme);
    },
    setTheme(theme: Theme) {
      this.theme = theme;
      applyTheme(theme);
      writePref(PREF_THEME, theme);
    },
  },
});
