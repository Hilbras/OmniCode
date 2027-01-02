// Workspace/session UI preferences (pins, labels, order) persisted through
// daemon `/gui/state` with a localStorage cache. Domain truth stays in the
// daemon session records; these are display preferences only.

import { defineStore } from 'pinia';
import type { DaemonClient } from '../api/daemon';
import { loadGuiState, saveGuiState } from '../lib/guiState';

interface WorkspacesState {
  labels: Record<string, string>;
  pins: string[];
  loaded: boolean;
}

export const useWorkspacesStore = defineStore('workspaces', {
  state: (): WorkspacesState => ({ labels: {}, pins: [], loaded: false }),
  actions: {
    async load(client: DaemonClient) {
      if (this.loaded) return;
      const labels = await loadGuiState<Record<string, string>>(client, 'workspace-labels', {});
      const pins = await loadGuiState<string[]>(client, 'session-pins', []);
      this.labels = labels && typeof labels === 'object' && !Array.isArray(labels) ? labels : {};
      this.pins = Array.isArray(pins) ? pins.filter((id) => typeof id === 'string') : [];
      this.loaded = true;
    },
    async persist(client: DaemonClient) {
      await Promise.all([
        saveGuiState(client, 'workspace-labels', this.labels),
        saveGuiState(client, 'session-pins', this.pins),
      ]);
    },
    labelFor(workDir: string): string {
      const label = this.labels[workDir]?.trim();
      if (label) return label;
      if (!workDir) return '~';
      const parts = workDir.split(/[\\/]/).filter(Boolean);
      return parts.at(-1) ?? workDir;
    },
    isPinned(id: string): boolean {
      return this.pins.includes(id);
    },
    async togglePin(client: DaemonClient, id: string) {
      this.pins = this.pins.includes(id)
        ? this.pins.filter((pin) => pin !== id)
        : [id, ...this.pins];
      await this.persist(client);
    },
    async renameWorkspace(client: DaemonClient, workDir: string, label: string) {
      const trimmed = label.trim();
      if (trimmed) this.labels = { ...this.labels, [workDir]: trimmed };
      else {
        const next = { ...this.labels };
        delete next[workDir];
        this.labels = next;
      }
      await this.persist(client);
    },
  },
});
