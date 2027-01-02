// Persistent PTY terminals (WEB-16): typed terminal snapshots and the binary
// frame codec. One controller per terminal is the daemon's rule.

import { defineStore } from 'pinia';
import type { DaemonClient } from '../api/daemon';
import type { models } from '../api/generated';
import { decodeTerminalFrame, type TerminalFrame } from '../lib/terminalFrames';

export type TerminalRow = models.TerminalSnapshot;

interface TerminalsState {
  rows: TerminalRow[];
  selected?: string;
  error?: string;
}

export const useTerminalsStore = defineStore('terminals', {
  state: (): TerminalsState => ({ rows: [] }),
  getters: {
    current(state): TerminalRow | undefined {
      return state.rows.find((row) => row.id === state.selected);
    },
  },
  actions: {
    async refresh(client: DaemonClient) {
      try {
        const data = await client.request<models.TerminalsResponse>('GET', '/api/v1/terminals');
        this.rows = Array.isArray(data?.terminals) ? data.terminals : [];
        this.error = undefined;
      } catch (error) {
        this.error = error instanceof Error ? error.message : String(error);
      }
    },
    async create(client: DaemonClient, command = '/bin/sh', cwd?: string): Promise<TerminalRow> {
      const row = await client.request<TerminalRow>('POST', '/api/v1/terminals', {
        command,
        ...(cwd ? { cwd } : {}),
      });
      this.rows = [...this.rows.filter((item) => item.id !== row.id), row];
      this.selected = row.id;
      return row;
    },
    select(id: string) {
      this.selected = id;
    },
    async close(client: DaemonClient, id: string) {
      await client.request('DELETE', `/api/v1/terminals/${encodeURIComponent(id)}`);
      this.rows = this.rows.filter((row) => row.id !== id);
      if (this.selected === id) this.selected = this.rows[0]?.id;
    },
    async ticket(
      client: DaemonClient,
      id: string,
      role: 'controller' | 'observer' = 'controller',
    ): Promise<string> {
      const data = await client.request<{ ticket: string }>(
        'POST',
        `/api/v1/terminals/${encodeURIComponent(id)}/tickets`,
        { role },
      );
      return data.ticket;
    },
    async title(client: DaemonClient, id: string, title: string | null) {
      await client.request('POST', `/api/v1/terminals/${encodeURIComponent(id)}/title`, { title });
      this.rows = this.rows.map((row) => (row.id === id ? { ...row, title } : row));
    },
    decode(bytes: Uint8Array): TerminalFrame | null {
      return decodeTerminalFrame(bytes);
    },
  },
});
