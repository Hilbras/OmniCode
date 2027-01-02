// Per-session runtime, goal, queue and daemon capability state (WEB-14).

import { defineStore } from 'pinia';
import type { DaemonClient } from '../api/daemon';
import type { models } from '../api/generated';

interface RuntimeState {
  meta?: models.Meta;
  session?: models.SessionView;
  runtime?: models.RuntimeView;
  goal: models.GoalState | null;
  queue: models.QueueItemView[];
  loadedSession?: string;
  loading: boolean;
  error?: string;
}

export const useRuntimeStore = defineStore('runtime', {
  state: (): RuntimeState => ({
    goal: null,
    queue: [],
    loading: false,
  }),
  getters: {
    capabilities(state): Partial<models.CapabilitiesView> {
      return state.meta?.capabilities ?? {};
    },
  },
  actions: {
    async loadMeta(client: DaemonClient) {
      try {
        this.meta = await client.request<models.Meta>('GET', '/api/v1/meta');
      } catch {
        /* capabilities stay unknown; core panel guards fall back to enabled */
      }
    },
    can(feature: keyof models.CapabilitiesView): boolean {
      const capabilities = this.meta?.capabilities;
      if (!capabilities) return feature !== 'browser' && feature !== 'remote_control';
      return Boolean(capabilities[feature]);
    },
    async load(client: DaemonClient, sessionId: string) {
      this.loading = true;
      this.loadedSession = sessionId;
      this.error = undefined;
      const enc = encodeURIComponent(sessionId);
      const [session, runtime, goal, queue] = await Promise.allSettled([
        client.request<models.SessionResponse>('GET', `/api/v1/sessions/${enc}`),
        client.request<models.RuntimeView>('GET', `/api/v1/sessions/${enc}/runtime`),
        client.request<models.GoalResponse>('GET', `/api/v1/sessions/${enc}/goal`),
        client.request<models.QueueListResponse>('GET', `/api/v1/sessions/${enc}/queue`),
      ]);
      if (this.loadedSession !== sessionId) return;
      if (session.status === 'fulfilled' && session.value?.session) {
        this.session = session.value.session;
      }
      if (runtime.status === 'fulfilled' && runtime.value?.session_id) {
        this.runtime = runtime.value;
      }
      if (goal.status === 'fulfilled' && 'goal' in (goal.value ?? {})) {
        this.goal = goal.value.goal ?? null;
      }
      if (queue.status === 'fulfilled' && Array.isArray(queue.value?.items)) {
        this.queue = queue.value.items;
      }
      this.loading = false;
    },
    async refreshSession(client: DaemonClient, sessionId: string) {
      try {
        const data = await client.request<models.SessionResponse>(
          'GET',
          `/api/v1/sessions/${encodeURIComponent(sessionId)}`,
        );
        if (data?.session) this.session = data.session;
      } catch (cause) {
        this.error = cause instanceof Error ? cause.message : String(cause);
      }
    },
    async refreshRuntime(client: DaemonClient, sessionId: string) {
      try {
        const data = await client.request<models.RuntimeView>(
          'GET',
          `/api/v1/sessions/${encodeURIComponent(sessionId)}/runtime`,
        );
        if (data?.session_id) this.runtime = data;
      } catch {
        /* keep the last known runtime */
      }
    },
    async refreshGoal(client: DaemonClient, sessionId: string) {
      try {
        const data = await client.request<models.GoalResponse>(
          'GET',
          `/api/v1/sessions/${encodeURIComponent(sessionId)}/goal`,
        );
        if (data && 'goal' in data) this.goal = data.goal ?? null;
      } catch {
        /* goal route may be unavailable on older daemons */
      }
    },
    async refreshQueue(client: DaemonClient, sessionId: string) {
      try {
        const data = await client.request<models.QueueListResponse>(
          'GET',
          `/api/v1/sessions/${encodeURIComponent(sessionId)}/queue`,
        );
        if (Array.isArray(data?.items)) this.queue = data.items;
      } catch {
        /* queue listing may be unavailable on older daemons */
      }
    },
    async patchSession(client: DaemonClient, sessionId: string, patch: Record<string, unknown>) {
      const data = await client.request<models.SessionResponse>(
        'PATCH',
        `/api/v1/sessions/${encodeURIComponent(sessionId)}`,
        patch,
      );
      if (data?.session) this.session = data.session;
      await this.refreshRuntime(client, sessionId);
    },
    async createGoal(client: DaemonClient, sessionId: string, objective: string, replace = false) {
      const data = await client.request<models.GoalResponse>(
        'POST',
        `/api/v1/sessions/${encodeURIComponent(sessionId)}/goal`,
        { objective, replace },
      );
      this.goal = data.goal ?? null;
    },
    async goalAction(
      client: DaemonClient,
      sessionId: string,
      action: 'pause' | 'resume' | 'cancel' | 'block',
      reason?: string,
    ) {
      const data = await client.request<models.GoalResponse>(
        'PATCH',
        `/api/v1/sessions/${encodeURIComponent(sessionId)}/goal`,
        { action, ...(reason ? { reason } : {}) },
      );
      this.goal = data.goal ?? null;
    },
    clear() {
      this.session = undefined;
      this.runtime = undefined;
      this.goal = null;
      this.queue = [];
      this.loadedSession = undefined;
      this.error = undefined;
    },
  },
});
