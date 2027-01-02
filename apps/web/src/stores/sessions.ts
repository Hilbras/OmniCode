// Session list, filtering and lifecycle actions (WEB-13). List rows are
// `SessionSummary` from the generated contract; runtime fields live in the
// runtime store for the open session.

import { defineStore } from 'pinia';
import type { DaemonClient } from '../api/daemon';
import type { models } from '../api/generated';

type SessionSummary = models.SessionSummary;

interface SessionsState {
  sessions: SessionSummary[];
  filter: string;
  loading: boolean;
  error?: string;
  includeArchived: boolean;
}

export const useSessionsStore = defineStore('sessions', {
  state: (): SessionsState => ({
    sessions: [],
    filter: '',
    loading: false,
    includeArchived: false,
  }),
  getters: {
    visible(state): SessionSummary[] {
      const needle = state.filter.trim().toLowerCase();
      if (!needle) return state.sessions;
      return state.sessions.filter((session) =>
        `${session.title ?? ''} ${session.work_dir ?? ''}`.toLowerCase().includes(needle),
      );
    },
    openSessions(): SessionSummary[] {
      return this.visible.filter((session) => !session.archived);
    },
    archivedSessions(): SessionSummary[] {
      return this.sessions.filter((session) => session.archived);
    },
    workspaces(state): { workDir: string; sessions: SessionSummary[] }[] {
      const groups = new Map<string, SessionSummary[]>();
      for (const session of state.sessions) {
        const key = session.work_dir ?? '';
        const list = groups.get(key) ?? [];
        list.push(session);
        groups.set(key, list);
      }
      return Array.from(groups.entries())
        .map(([workDir, sessions]) => ({
          workDir,
          sessions: sessions.sort((a, b) => (b.updated_at ?? '').localeCompare(a.updated_at ?? '')),
        }))
        .sort((a, b) => a.workDir.localeCompare(b.workDir));
    },
  },
  actions: {
    async refresh(client: DaemonClient) {
      this.loading = true;
      try {
        const data = await client.request<models.SessionListResponse>(
          'GET',
          this.includeArchived ? '/api/v1/sessions?include_archived=true' : '/api/v1/sessions',
        );
        this.sessions = Array.isArray(data?.sessions) ? data.sessions : [];
        this.error = undefined;
      } catch (error) {
        this.error = error instanceof Error ? error.message : String(error);
      } finally {
        this.loading = false;
      }
    },
    async refreshAll(client: DaemonClient) {
      this.includeArchived = true;
      await this.refresh(client);
    },
    async create(client: DaemonClient, title: string, workDir?: string): Promise<SessionSummary> {
      const body: Record<string, unknown> = { title };
      if (workDir) body.work_dir = workDir;
      const data = await client.request<models.SessionResponse>('POST', '/api/v1/sessions', body);
      const session = data.session as SessionSummary;
      this.sessions = [session, ...this.sessions.filter((row) => row.id !== session.id)];
      return session;
    },
    upsert(session: SessionSummary) {
      const exists = this.sessions.some((row) => row.id === session.id);
      this.sessions = exists
        ? this.sessions.map((row) => (row.id === session.id ? { ...row, ...session } : row))
        : [session, ...this.sessions];
    },
    async rename(client: DaemonClient, id: string, title: string) {
      const data = await client.request<models.SessionResponse>(
        'PATCH',
        `/api/v1/sessions/${encodeURIComponent(id)}`,
        { title },
      );
      if (data?.session) this.upsert(data.session as SessionSummary);
    },
    async archive(client: DaemonClient, id: string, archived = true) {
      const data = await client.request<models.SessionEventResponse>(
        'POST',
        `/api/v1/sessions/${encodeURIComponent(id)}/${archived ? 'archive' : 'restore'}`,
      );
      if (data?.session) this.upsert(data.session as SessionSummary);
      return data?.session;
    },
    async remove(client: DaemonClient, id: string) {
      await client.request<models.DeletedResponse>(
        'DELETE',
        `/api/v1/sessions/${encodeURIComponent(id)}`,
      );
      this.sessions = this.sessions.filter((row) => row.id !== id);
    },
    async fork(client: DaemonClient, id: string, atSeq?: number) {
      const data = await client.request<models.SessionResponse>(
        'POST',
        `/api/v1/sessions/${encodeURIComponent(id)}/fork`,
        atSeq === undefined ? {} : { at_seq: atSeq },
      );
      if (data?.session) this.upsert(data.session as SessionSummary);
      return data.session;
    },
    async undo(client: DaemonClient, id: string) {
      return client.request<models.UndoResponse>(
        'POST',
        `/api/v1/sessions/${encodeURIComponent(id)}/undo`,
      );
    },
    async exportSession(client: DaemonClient, id: string, includeHistory = false) {
      return client.request<models.ExportResponse>(
        'GET',
        `/api/v1/sessions/${encodeURIComponent(id)}/export${includeHistory ? '?include_history=true' : ''}`,
      );
    },
  },
});
