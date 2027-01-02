// Which session is open, which panel shows, layout preferences, theme/style
// and transient overlay state (spec 0026 / 0036d).

import { defineStore } from 'pinia';
import {
  PREF_SIDEBAR_OPEN,
  PREF_SIDEBAR_WIDTH,
  PREF_STYLE,
  PREF_THEME,
  readPref,
  writePref,
} from '../lib/prefs';

export type DockPanel =
  | 'chat'
  | 'terminal'
  | 'tasks'
  | 'cron'
  | 'files'
  | 'diff'
  | 'history'
  | 'search'
  | 'usage'
  | 'mcp'
  | 'skills'
  | 'plugins'
  | 'memory'
  | 'btw'
  | 'goal'
  | 'debug'
  | 'browser'
  | 'settings';

export type Theme = 'dark' | 'light';
export type ThemeStyle = 'studio' | 'oc2';

export const DOCK_PANELS: readonly DockPanel[] = [
  'chat',
  'terminal',
  'tasks',
  'cron',
  'files',
  'diff',
  'history',
  'search',
  'usage',
  'mcp',
  'skills',
  'plugins',
  'memory',
  'btw',
  'goal',
  'debug',
  'browser',
  'settings',
];

const SIDEBAR_DEFAULT = 270;
const SIDEBAR_MIN = 220;
const SIDEBAR_MAX = 480;

function storedTheme(): Theme {
  return readPref(PREF_THEME) === 'light' ? 'light' : 'dark';
}

function storedStyle(): ThemeStyle {
  return readPref(PREF_STYLE) === 'oc2' ? 'oc2' : 'studio';
}

function storedSidebarOpen(): boolean {
  return readPref(PREF_SIDEBAR_OPEN) !== 'false';
}

export function clampSidebarWidth(width: number): number {
  return Math.min(SIDEBAR_MAX, Math.max(SIDEBAR_MIN, Math.round(width)));
}

function applyTheme(theme: Theme, style: ThemeStyle): void {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  root.dataset.theme = theme;
  root.dataset.style = style;
}

interface UiState {
  currentSession?: string;
  panel: DockPanel;
  sidebarOpen: boolean;
  sidebarWidth: number;
  draft: string;
  theme: Theme;
  style: ThemeStyle;
  searchOpen: boolean;
  authDialogOpen: boolean;
  onboardingOpen: boolean;
  bootError?: string;
}

export const useUiStore = defineStore('ui', {
  state: (): UiState => ({
    panel: 'chat',
    sidebarOpen: storedSidebarOpen(),
    sidebarWidth: clampSidebarWidth(Number(readPref(PREF_SIDEBAR_WIDTH)) || SIDEBAR_DEFAULT),
    draft: '',
    theme: storedTheme(),
    style: storedStyle(),
    searchOpen: false,
    authDialogOpen: false,
    onboardingOpen: false,
  }),
  actions: {
    openSession(id: string, keepPanel = false) {
      this.currentSession = id;
      if (!keepPanel) this.panel = 'chat';
      this.searchOpen = false;
    },
    setPanel(panel: DockPanel) {
      this.panel = panel;
    },
    toggleSidebar() {
      this.sidebarOpen = !this.sidebarOpen;
      writePref(PREF_SIDEBAR_OPEN, String(this.sidebarOpen));
    },
    setSidebarWidth(width: number) {
      this.sidebarWidth = clampSidebarWidth(width);
      writePref(PREF_SIDEBAR_WIDTH, String(this.sidebarWidth));
    },
    /** Apply the stored/default theme and style to `<html>` (called at boot). */
    initTheme() {
      applyTheme(this.theme, this.style);
    },
    setTheme(theme: Theme) {
      this.theme = theme;
      applyTheme(theme, this.style);
      writePref(PREF_THEME, theme);
    },
    setStyle(style: ThemeStyle) {
      this.style = style;
      applyTheme(this.theme, style);
      writePref(PREF_STYLE, style);
    },
    setDraft(text: string) {
      this.draft = text;
    },
    openSearch(open = true) {
      this.searchOpen = open;
    },
    openAuthDialog(open = true) {
      this.authDialogOpen = open;
    },
    openOnboarding(open = true) {
      this.onboardingOpen = open;
    },
  },
});
