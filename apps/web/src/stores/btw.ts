// Side-question history (WEB-17): `/btw` answers are stored durably as note
// events on the session; this store keeps the live panel transcript.

import { defineStore } from 'pinia';
import type { DaemonClient } from '../api/daemon';

export interface BtwEntry {
  id: number;
  sessionId: string;
  prompt: string;
  answer?: string;
  thinking?: string;
  toolCalls?: { name: string; args: unknown }[];
  error?: string;
  pending: boolean;
}

let nextId = 1;

export const useBtwStore = defineStore('btw', {
  state: (): { entries: BtwEntry[] } => ({ entries: [] }),
  actions: {
    async ask(client: DaemonClient, sessionId: string, prompt: string) {
      const trimmed = prompt.trim();
      if (!trimmed) return;
      const id = nextId++;
      const entry: BtwEntry = { id, sessionId, prompt: trimmed, pending: true };
      this.entries = [...this.entries, entry];
      try {
        const answer = await client.request<{
          text: string;
          thinking: string;
          tool_calls?: { name: string; args: unknown }[];
        }>('POST', `/api/v1/sessions/${encodeURIComponent(sessionId)}/btw`, { prompt: trimmed });
        this.update(id, {
          pending: false,
          answer: answer.text ?? '',
          thinking: answer.thinking ?? '',
          toolCalls: Array.isArray(answer.tool_calls) ? answer.tool_calls : [],
        });
      } catch (cause) {
        this.update(id, {
          pending: false,
          error: cause instanceof Error ? cause.message : String(cause),
        });
      }
    },
    update(id: number, patch: Partial<BtwEntry>) {
      this.entries = this.entries.map((entry) =>
        entry.id === id ? { ...entry, ...patch } : entry,
      );
    },
    forSession(sessionId: string | undefined): BtwEntry[] {
      return this.entries.filter((entry) => entry.sessionId === sessionId);
    },
  },
});
