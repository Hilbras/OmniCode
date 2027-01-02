// Tabbed right-dock + terminal-dock state (WEB-07): per-session tabs, active
// tab, drag/reorder, persistence via `/gui/state` with a localStorage cache.

import { defineStore } from 'pinia';
import type { DaemonClient } from '../api/daemon';
import { loadGuiState, readCachedState, saveGuiState } from '../lib/guiState';
import type { DockPanel } from './ui';

export interface PanelTab {
  id: string;
  type: DockPanel;
  title: string;
  payload?: string;
}

interface PanelsState {
  tabs: PanelTab[];
  activeId?: string;
  open: boolean;
  width: number;
  terminalOpen: boolean;
  terminalHeight: number;
  loaded: boolean;
  loadedSession?: string;
  dirtySinceLoad: boolean;
}

interface PersistedPanels {
  tabs: PanelTab[];
  activeId?: string;
  open: boolean;
  width: number;
  terminalOpen: boolean;
  terminalHeight: number;
}

let nextTabId = 1;
let saveTimer: ReturnType<typeof setTimeout> | undefined;
let persistClient: DaemonClient | undefined;
let persistSession: string | undefined;

function clampWidth(width: number): number {
  return Math.min(720, Math.max(260, Math.round(width)));
}

function clampTerminalHeight(height: number): number {
  return Math.min(600, Math.max(120, Math.round(height)));
}

export const usePanelsStore = defineStore('panels', {
  state: (): PanelsState => ({
    tabs: [],
    open: false,
    width: 340,
    terminalOpen: false,
    terminalHeight: 220,
    loaded: false,
    dirtySinceLoad: false,
  }),
  getters: {
    active(state): PanelTab | undefined {
      return state.tabs.find((tab) => tab.id === state.activeId) ?? state.tabs.at(-1);
    },
  },
  actions: {
    tabKey(sessionId?: string): string {
      return `panel-tabs:${sessionId ?? 'global'}`;
    },
    applyPersisted(value: PersistedPanels | undefined) {
      if (!value || !Array.isArray(value.tabs)) return;
      this.tabs = value.tabs.filter(
        (tab) => tab && typeof tab.id === 'string' && typeof tab.type === 'string',
      );
      this.activeId = typeof value.activeId === 'string' ? value.activeId : undefined;
      this.open = Boolean(value.open) && this.tabs.length > 0;
      this.width = clampWidth(Number(value.width) || 340);
      this.terminalOpen = Boolean(value.terminalOpen);
      this.terminalHeight = clampTerminalHeight(Number(value.terminalHeight) || 220);
    },
    /** Load the persisted dock state for a session (cache first, then daemon). */
    async load(client: DaemonClient, sessionId?: string) {
      if (this.loaded && this.loadedSession === sessionId) return;
      persistClient = client;
      persistSession = sessionId;
      const fallback = readCachedState<PersistedPanels | undefined>(
        this.tabKey(sessionId),
        undefined,
      );
      this.applyPersisted(fallback);
      this.loaded = true;
      this.loadedSession = sessionId;
      const remote = await loadGuiState<PersistedPanels | undefined>(
        client,
        this.tabKey(sessionId),
        fallback,
      );
      if (remote && !this.dirtySinceLoad) this.applyPersisted(remote);
    },
    persistNow(client = persistClient, sessionId = persistSession) {
      if (!client) return;
      const value: PersistedPanels = {
        tabs: this.tabs,
        activeId: this.activeId,
        open: this.open,
        width: this.width,
        terminalOpen: this.terminalOpen,
        terminalHeight: this.terminalHeight,
      };
      void saveGuiState(client, this.tabKey(sessionId), value);
    },
    schedulePersist() {
      this.dirtySinceLoad = true;
      if (saveTimer) clearTimeout(saveTimer);
      saveTimer = setTimeout(() => {
        saveTimer = undefined;
        this.dirtySinceLoad = false;
        this.persistNow();
      }, 250);
    },
    openPanel(type: DockPanel, title: string, payload?: string) {
      if (type === 'chat' || type === 'settings') return;
      const existing = this.tabs.find(
        (tab) => tab.type === type && (tab.payload ?? '') === (payload ?? ''),
      );
      if (existing) {
        this.activeId = existing.id;
        this.open = true;
      } else {
        const id = `tab-${nextTabId++}`;
        this.tabs = [...this.tabs, { id, type, title, payload }];
        this.activeId = id;
        this.open = true;
      }
      this.schedulePersist();
    },
    activateTab(id: string) {
      if (!this.tabs.some((tab) => tab.id === id)) return;
      this.activeId = id;
      this.open = true;
      this.schedulePersist();
    },
    closeTab(id: string) {
      const index = this.tabs.findIndex((tab) => tab.id === id);
      if (index < 0) return;
      const next = this.tabs.filter((tab) => tab.id !== id);
      this.tabs = next;
      if (this.activeId === id) {
        this.activeId = next[Math.min(index, next.length - 1)]?.id;
      }
      if (next.length === 0) this.open = false;
      this.schedulePersist();
    },
    closeOthers(id: string) {
      this.tabs = this.tabs.filter((tab) => tab.id === id);
      this.activeId = id;
      this.open = this.tabs.length > 0;
      this.schedulePersist();
    },
    closeRight(id: string) {
      const index = this.tabs.findIndex((tab) => tab.id === id);
      if (index < 0) return;
      this.tabs = this.tabs.slice(0, index + 1);
      if (!this.tabs.some((tab) => tab.id === this.activeId)) this.activeId = id;
      this.schedulePersist();
    },
    moveTab(from: number, to: number) {
      if (from === to || from < 0 || to < 0 || from >= this.tabs.length || to >= this.tabs.length) {
        return;
      }
      const next = [...this.tabs];
      const [item] = next.splice(from, 1);
      if (!item) return;
      next.splice(to, 0, item);
      this.tabs = next;
      this.schedulePersist();
    },
    setOpen(open: boolean) {
      this.open = open && this.tabs.length > 0;
      this.schedulePersist();
    },
    setWidth(width: number) {
      this.width = clampWidth(width);
      this.schedulePersist();
    },
    setTerminalOpen(open: boolean) {
      this.terminalOpen = open;
      this.schedulePersist();
    },
    setTerminalHeight(height: number) {
      this.terminalHeight = clampTerminalHeight(height);
      this.schedulePersist();
    },
    async switchSession(client: DaemonClient, sessionId?: string) {
      if (this.loadedSession === sessionId) return;
      if (this.loadedSession && this.dirtySinceLoad) this.persistNow(client, this.loadedSession);
      this.tabs = [];
      this.activeId = undefined;
      this.open = false;
      this.loaded = false;
      this.dirtySinceLoad = false;
      await this.load(client, sessionId);
    },
  },
});
