// Panel and session-surface routes installed on DaemonClient: workspaces,
// uploads, memory, tasks, cron, history, terminals, goals, btw and GUI state.

import type { DaemonClient } from './daemon';
import type { models } from './generated';

const enc = (value: string) => encodeURIComponent(value);

function query(params: Record<string, string | number | boolean | undefined>): string {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value !== undefined) search.set(key, String(value));
  }
  const text = search.toString();
  return text ? `?${text}` : '';
}

declare module './daemon' {
  interface DaemonClient {
    sessionWorkspaces(id: string): Promise<models.WorkspaceResponse>;
    addWorkspaceDir(id: string, path: string): Promise<models.WorkspaceResponse>;
    removeWorkspaceDir(id: string, path: string): Promise<models.WorkspaceResponse>;
    allWorkspaces(): Promise<models.WorkspacesResponse>;
    listUploads(id: string): Promise<models.UploadsResponse>;
    addUpload(id: string, name: string, dataBase64: string): Promise<models.UploadView>;
    memoryList(
      id: string,
      params?: { scope?: string; status?: string; limit?: number },
    ): Promise<models.MemoryListResponse>;
    memoryGet(id: string, memoryId: string): Promise<models.MemoryRecordResponse>;
    memoryConfirm(id: string, memoryId: string): Promise<models.MemoryMutationResponse>;
    memoryForget(
      id: string,
      memoryId: string,
      reason?: string,
    ): Promise<models.MemoryMutationResponse>;
    taskList(id: string, activeOnly?: boolean): Promise<models.TasksResponse>;
    taskStop(id: string, taskId: string): Promise<models.TaskStopResponse>;
    cronList(id: string): Promise<models.CronListResponse>;
    cronAdd(
      id: string,
      schedule: string,
      prompt: string,
      recurring?: boolean,
    ): Promise<models.CronJobView>;
    cronRemove(id: string, jobId: string): Promise<models.CronDeletedResponse>;
    historyList(id: string, limit?: number): Promise<models.HistoryResponse>;
    historyTurn(id: string, turn: number): Promise<models.HistoryTurnResponse>;
    historyRestore(id: string, turn: number): Promise<models.HistoryRestoreResponse>;
    terminalList(): Promise<models.TerminalsResponse>;
    terminalCreate(opts?: {
      command?: string;
      args?: string[];
      cwd?: string;
      rows?: number;
      cols?: number;
    }): Promise<models.TerminalSnapshot>;
    terminalGet(id: string): Promise<models.TerminalSnapshot>;
    terminalClose(id: string): Promise<models.TerminalDeletedResponse>;
    terminalRows(id: string, start?: number, count?: number): Promise<models.TerminalRows>;
    terminalReplay(id: string, offset?: number): Promise<models.ReplayRead>;
    terminalInput(id: string, text: string): Promise<models.TerminalInputResponse>;
    terminalResize(id: string, rows: number, cols: number): Promise<models.TerminalResizeResponse>;
    terminalTitle(id: string, title: string | null): Promise<models.TerminalTitleResponse>;
    terminalTicket(
      id: string,
      role?: 'controller' | 'observer',
    ): Promise<models.TerminalTicketResponse>;
    terminalAttach(
      id: string,
      ticket: string,
      client?: string,
    ): Promise<models.TerminalAttachResponse>;
    terminalPromote(id: string, client: string): Promise<models.TerminalPromoteResponse>;
    terminalDetach(id: string, client: string): Promise<models.TerminalDetachedResponse>;
    goalGet(id: string): Promise<models.GoalResponse>;
    goalCreate(
      id: string,
      objective: string,
      completionCriterion?: string,
      replace?: boolean,
    ): Promise<models.GoalResponse>;
    goalAction(
      id: string,
      action: 'pause' | 'resume' | 'cancel' | 'block',
      reason?: string,
    ): Promise<models.GoalResponse>;
    btw(id: string, prompt: string): Promise<models.SideAnswer>;
    guiStateGet(): Promise<models.GuiStateResponse>;
    guiStateGetKey(key: string): Promise<models.GuiValueResponse>;
    guiStatePutKey(key: string, value: unknown): Promise<models.GuiValueResponse>;
    guiStateDeleteKey(key: string): Promise<models.DeletedResponse>;
    connections(): Promise<models.ConnectionsResponse>;
    blob(path: string): Promise<Blob>;
  }
}

export function installPanelRoutes(target: object): void {
  Object.assign(target, {
    sessionWorkspaces(this: DaemonClient, id: string): Promise<models.WorkspaceResponse> {
      return this.request('GET', `/api/v1/sessions/${enc(id)}/workspaces`);
    },
    addWorkspaceDir(
      this: DaemonClient,
      id: string,
      path: string,
    ): Promise<models.WorkspaceResponse> {
      return this.request('POST', `/api/v1/sessions/${enc(id)}/workspaces`, { path });
    },
    removeWorkspaceDir(
      this: DaemonClient,
      id: string,
      path: string,
    ): Promise<models.WorkspaceResponse> {
      return this.request('DELETE', `/api/v1/sessions/${enc(id)}/workspaces${query({ path })}`);
    },
    allWorkspaces(this: DaemonClient): Promise<models.WorkspacesResponse> {
      return this.request('GET', '/api/v1/workspaces');
    },
    listUploads(this: DaemonClient, id: string): Promise<models.UploadsResponse> {
      return this.request('GET', `/api/v1/sessions/${enc(id)}/uploads`);
    },
    addUpload(
      this: DaemonClient,
      id: string,
      name: string,
      dataBase64: string,
    ): Promise<models.UploadView> {
      return this.request('POST', `/api/v1/sessions/${enc(id)}/uploads`, {
        name,
        data_base64: dataBase64,
      });
    },
    memoryList(
      this: DaemonClient,
      id: string,
      params?: { scope?: string; status?: string; limit?: number },
    ): Promise<models.MemoryListResponse> {
      return this.request('GET', `/api/v1/sessions/${enc(id)}/memory${query({ ...params })}`);
    },
    memoryGet(
      this: DaemonClient,
      id: string,
      memoryId: string,
    ): Promise<models.MemoryRecordResponse> {
      return this.request('GET', `/api/v1/sessions/${enc(id)}/memory/${enc(memoryId)}`);
    },
    memoryConfirm(
      this: DaemonClient,
      id: string,
      memoryId: string,
    ): Promise<models.MemoryMutationResponse> {
      return this.request(
        'POST',
        `/api/v1/sessions/${enc(id)}/memory/${enc(memoryId)}/confirm`,
        {},
      );
    },
    memoryForget(
      this: DaemonClient,
      id: string,
      memoryId: string,
      reason?: string,
    ): Promise<models.MemoryMutationResponse> {
      return this.request('POST', `/api/v1/sessions/${enc(id)}/memory/${enc(memoryId)}/forget`, {
        reason: reason ?? null,
      });
    },
    taskList(this: DaemonClient, id: string, activeOnly?: boolean): Promise<models.TasksResponse> {
      return this.request(
        'GET',
        `/api/v1/sessions/${enc(id)}/tasks${query({ active_only: activeOnly || undefined })}`,
      );
    },
    taskStop(this: DaemonClient, id: string, taskId: string): Promise<models.TaskStopResponse> {
      return this.request('POST', `/api/v1/sessions/${enc(id)}/tasks/${enc(taskId)}/stop`);
    },
    cronList(this: DaemonClient, id: string): Promise<models.CronListResponse> {
      return this.request('GET', `/api/v1/sessions/${enc(id)}/cron`);
    },
    cronAdd(
      this: DaemonClient,
      id: string,
      schedule: string,
      prompt: string,
      recurring = true,
    ): Promise<models.CronJobView> {
      return this.request('POST', `/api/v1/sessions/${enc(id)}/cron`, {
        schedule,
        prompt,
        recurring,
      });
    },
    cronRemove(this: DaemonClient, id: string, jobId: string): Promise<models.CronDeletedResponse> {
      return this.request('DELETE', `/api/v1/sessions/${enc(id)}/cron/${enc(jobId)}`);
    },
    historyList(this: DaemonClient, id: string, limit?: number): Promise<models.HistoryResponse> {
      return this.request('GET', `/api/v1/sessions/${enc(id)}/history${query({ limit })}`);
    },
    historyTurn(this: DaemonClient, id: string, turn: number): Promise<models.HistoryTurnResponse> {
      return this.request('GET', `/api/v1/sessions/${enc(id)}/history/${turn}`);
    },
    historyRestore(
      this: DaemonClient,
      id: string,
      turn: number,
    ): Promise<models.HistoryRestoreResponse> {
      return this.request('POST', `/api/v1/sessions/${enc(id)}/history/${turn}/restore`);
    },
    terminalList(this: DaemonClient): Promise<models.TerminalsResponse> {
      return this.request('GET', '/api/v1/terminals');
    },
    terminalCreate(
      this: DaemonClient,
      opts?: { command?: string; args?: string[]; cwd?: string; rows?: number; cols?: number },
    ): Promise<models.TerminalSnapshot> {
      return this.request('POST', '/api/v1/terminals', opts ?? {});
    },
    terminalGet(this: DaemonClient, id: string): Promise<models.TerminalSnapshot> {
      return this.request('GET', `/api/v1/terminals/${enc(id)}`);
    },
    terminalClose(this: DaemonClient, id: string): Promise<models.TerminalDeletedResponse> {
      return this.request('DELETE', `/api/v1/terminals/${enc(id)}`);
    },
    terminalRows(
      this: DaemonClient,
      id: string,
      start?: number,
      count?: number,
    ): Promise<models.TerminalRows> {
      return this.request('GET', `/api/v1/terminals/${enc(id)}/rows${query({ start, count })}`);
    },
    terminalReplay(this: DaemonClient, id: string, offset?: number): Promise<models.ReplayRead> {
      return this.request('GET', `/api/v1/terminals/${enc(id)}/replay${query({ offset })}`);
    },
    terminalInput(
      this: DaemonClient,
      id: string,
      text: string,
    ): Promise<models.TerminalInputResponse> {
      return this.request('POST', `/api/v1/terminals/${enc(id)}/input`, { text });
    },
    terminalResize(
      this: DaemonClient,
      id: string,
      rows: number,
      cols: number,
    ): Promise<models.TerminalResizeResponse> {
      return this.request('POST', `/api/v1/terminals/${enc(id)}/resize`, { rows, cols });
    },
    terminalTitle(
      this: DaemonClient,
      id: string,
      title: string | null,
    ): Promise<models.TerminalTitleResponse> {
      return this.request('POST', `/api/v1/terminals/${enc(id)}/title`, { title });
    },
    terminalTicket(
      this: DaemonClient,
      id: string,
      role: 'controller' | 'observer' = 'controller',
    ): Promise<models.TerminalTicketResponse> {
      return this.request('POST', `/api/v1/terminals/${enc(id)}/tickets`, { role });
    },
    terminalAttach(
      this: DaemonClient,
      id: string,
      ticket: string,
      client?: string,
    ): Promise<models.TerminalAttachResponse> {
      return this.request(
        'POST',
        `/api/v1/terminals/${enc(id)}/attach`,
        client ? { ticket, client } : { ticket },
      );
    },
    terminalPromote(
      this: DaemonClient,
      id: string,
      client: string,
    ): Promise<models.TerminalPromoteResponse> {
      return this.request('POST', `/api/v1/terminals/${enc(id)}/promote`, { client });
    },
    terminalDetach(
      this: DaemonClient,
      id: string,
      client: string,
    ): Promise<models.TerminalDetachedResponse> {
      return this.request('POST', `/api/v1/terminals/${enc(id)}/detach`, { client });
    },
    goalGet(this: DaemonClient, id: string): Promise<models.GoalResponse> {
      return this.request('GET', `/api/v1/sessions/${enc(id)}/goal`);
    },
    goalCreate(
      this: DaemonClient,
      id: string,
      objective: string,
      completionCriterion?: string,
      replace = false,
    ): Promise<models.GoalResponse> {
      const body: Record<string, unknown> = { objective, replace };
      if (completionCriterion) body.completion_criterion = completionCriterion;
      return this.request('POST', `/api/v1/sessions/${enc(id)}/goal`, body);
    },
    goalAction(
      this: DaemonClient,
      id: string,
      action: 'pause' | 'resume' | 'cancel' | 'block',
      reason?: string,
    ): Promise<models.GoalResponse> {
      return this.request('PATCH', `/api/v1/sessions/${enc(id)}/goal`, {
        action,
        reason: reason ?? null,
      });
    },
    btw(this: DaemonClient, id: string, prompt: string): Promise<models.SideAnswer> {
      return this.request('POST', `/api/v1/sessions/${enc(id)}/btw`, { prompt });
    },
    guiStateGet(this: DaemonClient): Promise<models.GuiStateResponse> {
      return this.request('GET', '/api/v1/gui/state');
    },
    guiStateGetKey(this: DaemonClient, key: string): Promise<models.GuiValueResponse> {
      return this.request('GET', `/api/v1/gui/state/${enc(key)}`);
    },
    guiStatePutKey(
      this: DaemonClient,
      key: string,
      value: unknown,
    ): Promise<models.GuiValueResponse> {
      return this.request('PUT', `/api/v1/gui/state/${enc(key)}`, { value });
    },
    guiStateDeleteKey(this: DaemonClient, key: string): Promise<models.DeletedResponse> {
      return this.request('DELETE', `/api/v1/gui/state/${enc(key)}`);
    },
    connections(this: DaemonClient): Promise<models.ConnectionsResponse> {
      return this.request('GET', '/api/v1/connections');
    },
    async blob(this: DaemonClient, path: string): Promise<Blob> {
      const response = await fetch(`${this.options.baseUrl}${path}`, {
        credentials: 'same-origin',
        headers: this.headers(false),
      });
      if (!response.ok) throw new Error(`download failed (${response.status})`);
      return response.blob();
    },
  });
}
