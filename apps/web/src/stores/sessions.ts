// Session list with title filtering (spec 0026 R1/R3).

import { defineStore } from 'pinia';
import type { DaemonClient } from '../api/daemon';
import type { models } from '../api/generated';

type SessionView = models.SessionView;

interface SessionsState {
  sessions: SessionView[];
  filter: string;
  loading: boolean;
  error?: string;
}

export const useSessionsStore = defineStore('sessions', {
  state: (): SessionsState => ({ sessions: [], filter: '', loading: false }),
  getters: {
    visible(state): SessionView[] {
      const needle = state.filter.trim().toLowerCase();
      if (!needle) return state.sessions;
      return state.sessions.filter((session: SessionView) =>
        (session.title ?? '').toLowerCase().includes(needle),
      );
    },
  },
  actions: {
    async refresh(client: DaemonClient) {
      this.loading = true;
      try {
        const data = await client.listSessions();
        this.sessions = data.sessions;
        this.error = undefined;
      } catch (error) {
        this.error = error instanceof Error ? error.message : String(error);
      } finally {
        this.loading = false;
      }
    },
    async create(client: DaemonClient, title: string): Promise<SessionView> {
      const data = await client.createSession(title);
      this.sessions = [data.session, ...this.sessions];
      return data.session;
    },
  },
});
