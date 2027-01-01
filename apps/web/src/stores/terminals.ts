// Persistent PTY terminals (spec 0026b): create, list, attach over /ws with
// binary frames, send input/resize, close. One controller per terminal is the
// daemon's rule; the panel only needs the local view.

import { defineStore } from 'pinia';
import type { DaemonClient } from '../api/daemon';
import { decodeTerminalFrame } from '../lib/terminalFrames';

export interface TerminalRow {
  id: string;
  command: string;
  rows: number;
  cols: number;
  title?: string | null;
  status: { state: string; code?: number | null; pid?: number | null };
}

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
        const data = await client.request<{ terminals: TerminalRow[] }>('GET', '/api/v1/terminals');
        this.rows = data.terminals;
        this.error = undefined;
      } catch (error) {
        this.error = error instanceof Error ? error.message : String(error);
      }
    },
    async create(client: DaemonClient, command = '/bin/sh'): Promise<TerminalRow> {
      const row = await client.request<TerminalRow>('POST', '/api/v1/terminals', { command });
      this.rows = [...this.rows, row];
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
    async ticket(client: DaemonClient, id: string): Promise<string> {
      const data = await client.request<{ ticket: string }>(
        'POST',
        `/api/v1/terminals/${encodeURIComponent(id)}/tickets`,
        { role: 'controller' },
      );
      return data.ticket;
    },
    /** Decode one binary frame into the frame model (used by the panel). */
    decode(bytes: Uint8Array) {
      return decodeTerminalFrame(bytes);
    },
  },
});
