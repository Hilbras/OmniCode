// Background tasks of the open session (spec 0026 R3).

import { defineStore } from 'pinia';
import type { DaemonClient } from '../api/daemon';

export interface TaskRow {
  id: string;
  command?: string;
  state?: string;
  agent?: string;
}

interface TasksState {
  tasks: TaskRow[];
  error?: string;
}

export const useTasksStore = defineStore('tasks', {
  state: (): TasksState => ({ tasks: [] }),
  getters: {
    active(state): TaskRow[] {
      return state.tasks.filter((task) => task.state !== 'exited' && task.state !== 'killed');
    },
  },
  actions: {
    async refresh(client: DaemonClient, sessionId: string) {
      try {
        const data = await client.request<{ tasks: TaskRow[] }>(
          'GET',
          `/api/v1/sessions/${encodeURIComponent(sessionId)}/tasks`,
        );
        this.tasks = data.tasks;
        this.error = undefined;
      } catch (error) {
        this.error = error instanceof Error ? error.message : String(error);
      }
    },
  },
});
