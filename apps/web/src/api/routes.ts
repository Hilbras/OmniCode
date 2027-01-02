// Core HTTP routes installed on DaemonClient: sessions, prompts, interactions,
// search and policy-checked filesystem access.

import type { DaemonClient } from './daemon';
import type { models } from './generated';

const enc = (value: string) => encodeURIComponent(value);

export interface SearchParamsInput {
  text: string;
  session_id?: string;
  agent_id?: string;
  project?: string;
  kind?: string;
  since_ms?: number;
  until_ms?: number;
  offset?: number;
  limit?: number;
}

export interface FsListParams {
  path?: string;
}

declare module './daemon' {
  interface DaemonClient {
    listSessions(includeArchived?: boolean): Promise<models.SessionListResponse>;
    getSession(id: string): Promise<models.SessionResponse>;
    createSession(title?: string, workDir?: string): Promise<models.SessionResponse>;
    patchSession(id: string, patch: Record<string, unknown>): Promise<models.SessionResponse>;
    deleteSession(id: string): Promise<models.DeletedResponse>;
    archiveSession(id: string): Promise<models.SessionEventResponse>;
    restoreSession(id: string): Promise<models.SessionEventResponse>;
    forkSession(id: string, atSeq?: number): Promise<models.SessionResponse>;
    undoSession(id: string): Promise<models.UndoResponse>;
    exportSession(id: string, includeHistory?: boolean): Promise<models.ExportResponse>;
    importSession(document: unknown): Promise<models.SessionResponse>;
    prompt(sessionId: string, text: string, wait?: boolean): Promise<unknown>;
    steer(sessionId: string, text: string): Promise<models.EventResponse>;
    cancel(sessionId: string): Promise<models.EventResponse>;
    queuePrompt(sessionId: string, text: string, itemId?: string): Promise<models.QueueResponse>;
    queueItems(sessionId: string): Promise<models.QueueListResponse>;
    compact(sessionId: string, instruction?: string): Promise<models.EventResponse>;
    messages(
      sessionId: string,
      afterSeq?: number,
      limit?: number,
    ): Promise<models.MessagesResponse>;
    events(
      sessionId: string,
      after?: number,
      limit?: number,
      kinds?: string,
    ): Promise<models.EventsResponse>;
    runtime(sessionId: string): Promise<models.RuntimeView>;
    approvals(): Promise<models.ApprovalsResponse>;
    questions(): Promise<models.QuestionsResponse>;
    decideApproval(
      id: string,
      decision: 'allow' | 'allow_session' | 'deny',
      reason?: string,
    ): Promise<models.ApprovalResolvedResponse>;
    answerQuestion(
      id: string,
      answers: Record<string, string>,
    ): Promise<models.QuestionResolvedResponse>;
    dismissQuestion(id: string): Promise<models.QuestionResolvedResponse>;
    search(params: SearchParamsInput): Promise<models.SearchResponse>;
    fsList(sessionId: string, path?: string): Promise<models.FsListResponse>;
    fsRead(sessionId: string, path: string): Promise<models.FsReadResponse>;
    fsWrite(
      sessionId: string,
      path: string,
      content: string,
      overwrite?: boolean,
    ): Promise<models.FsWriteResponse>;
    meta(): Promise<models.Meta>;
    authSession(): Promise<models.SessionAuth>;
  }
}

function query(params: Record<string, string | number | boolean | undefined>): string {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value !== undefined) search.set(key, String(value));
  }
  const text = search.toString();
  return text ? `?${text}` : '';
}

export function installCoreRoutes(target: object): void {
  Object.assign(target, {
    listSessions(this: DaemonClient, includeArchived = false): Promise<models.SessionListResponse> {
      return this.request(
        'GET',
        `/api/v1/sessions${query({ include_archived: includeArchived || undefined })}`,
      );
    },
    getSession(this: DaemonClient, id: string): Promise<models.SessionResponse> {
      return this.request('GET', `/api/v1/sessions/${enc(id)}`);
    },
    createSession(
      this: DaemonClient,
      title = 'New Session',
      workDir?: string,
    ): Promise<models.SessionResponse> {
      const body: Record<string, unknown> = { title };
      if (workDir) body.work_dir = workDir;
      return this.request('POST', '/api/v1/sessions', body);
    },
    patchSession(
      this: DaemonClient,
      id: string,
      patch: Record<string, unknown>,
    ): Promise<models.SessionResponse> {
      return this.request('PATCH', `/api/v1/sessions/${enc(id)}`, patch);
    },
    deleteSession(this: DaemonClient, id: string): Promise<models.DeletedResponse> {
      return this.request('DELETE', `/api/v1/sessions/${enc(id)}`);
    },
    archiveSession(this: DaemonClient, id: string): Promise<models.SessionEventResponse> {
      return this.request('POST', `/api/v1/sessions/${enc(id)}/archive`);
    },
    restoreSession(this: DaemonClient, id: string): Promise<models.SessionEventResponse> {
      return this.request('POST', `/api/v1/sessions/${enc(id)}/restore`);
    },
    forkSession(this: DaemonClient, id: string, atSeq?: number): Promise<models.SessionResponse> {
      return this.request(
        'POST',
        `/api/v1/sessions/${enc(id)}/fork`,
        atSeq === undefined ? {} : { at_seq: atSeq },
      );
    },
    undoSession(this: DaemonClient, id: string): Promise<models.UndoResponse> {
      return this.request('POST', `/api/v1/sessions/${enc(id)}/undo`);
    },
    exportSession(
      this: DaemonClient,
      id: string,
      includeHistory = false,
    ): Promise<models.ExportResponse> {
      return this.request(
        'GET',
        `/api/v1/sessions/${enc(id)}/export${query({ include_history: includeHistory || undefined })}`,
      );
    },
    importSession(this: DaemonClient, document: unknown): Promise<models.SessionResponse> {
      return this.request('POST', '/api/v1/sessions/import', { document });
    },
    prompt(this: DaemonClient, sessionId: string, text: string, wait = false): Promise<unknown> {
      return this.request('POST', `/api/v1/sessions/${enc(sessionId)}/prompt`, { text, wait });
    },
    steer(this: DaemonClient, sessionId: string, text: string): Promise<models.EventResponse> {
      return this.request('POST', `/api/v1/sessions/${enc(sessionId)}/steer`, { text });
    },
    cancel(this: DaemonClient, sessionId: string): Promise<models.EventResponse> {
      return this.request('POST', `/api/v1/sessions/${enc(sessionId)}/cancel`);
    },
    queuePrompt(
      this: DaemonClient,
      sessionId: string,
      text: string,
      itemId?: string,
    ): Promise<models.QueueResponse> {
      return this.request(
        'POST',
        `/api/v1/sessions/${enc(sessionId)}/queue`,
        itemId ? { text, item_id: itemId } : { text },
      );
    },
    queueItems(this: DaemonClient, sessionId: string): Promise<models.QueueListResponse> {
      return this.request('GET', `/api/v1/sessions/${enc(sessionId)}/queue`);
    },
    compact(
      this: DaemonClient,
      sessionId: string,
      instruction?: string,
    ): Promise<models.EventResponse> {
      return this.request(
        'POST',
        `/api/v1/sessions/${enc(sessionId)}/compact`,
        instruction ? { instruction } : {},
      );
    },
    messages(
      this: DaemonClient,
      sessionId: string,
      afterSeq = 0,
      limit = 200,
    ): Promise<models.MessagesResponse> {
      return this.request(
        'GET',
        `/api/v1/sessions/${enc(sessionId)}/messages${query({ after_seq: afterSeq, limit })}`,
      );
    },
    events(
      this: DaemonClient,
      sessionId: string,
      after = 0,
      limit?: number,
      kinds?: string,
    ): Promise<models.EventsResponse> {
      return this.request(
        'GET',
        `/api/v1/sessions/${enc(sessionId)}/events${query({ after, limit, kinds })}`,
      );
    },
    runtime(this: DaemonClient, sessionId: string): Promise<models.RuntimeView> {
      return this.request('GET', `/api/v1/sessions/${enc(sessionId)}/runtime`);
    },
    approvals(this: DaemonClient): Promise<models.ApprovalsResponse> {
      return this.request('GET', '/api/v1/approvals');
    },
    questions(this: DaemonClient): Promise<models.QuestionsResponse> {
      return this.request('GET', '/api/v1/questions');
    },
    decideApproval(
      this: DaemonClient,
      id: string,
      decision: 'allow' | 'allow_session' | 'deny',
      reason?: string,
    ): Promise<models.ApprovalResolvedResponse> {
      return this.request('POST', `/api/v1/approvals/${enc(id)}`, {
        decision,
        reason: reason ?? null,
      });
    },
    answerQuestion(
      this: DaemonClient,
      id: string,
      answers: Record<string, string>,
    ): Promise<models.QuestionResolvedResponse> {
      return this.request('POST', `/api/v1/questions/${enc(id)}`, { answers });
    },
    dismissQuestion(this: DaemonClient, id: string): Promise<models.QuestionResolvedResponse> {
      return this.request('POST', `/api/v1/questions/${enc(id)}`, { dismissed: true });
    },
    search(this: DaemonClient, params: SearchParamsInput): Promise<models.SearchResponse> {
      return this.request('GET', `/api/v1/search${query({ ...params })}`);
    },
    fsList(this: DaemonClient, sessionId: string, path?: string): Promise<models.FsListResponse> {
      return this.request('GET', `/api/v1/sessions/${enc(sessionId)}/fs${query({ path })}`);
    },
    fsRead(this: DaemonClient, sessionId: string, path: string): Promise<models.FsReadResponse> {
      return this.request('GET', `/api/v1/sessions/${enc(sessionId)}/fs/file${query({ path })}`);
    },
    fsWrite(
      this: DaemonClient,
      sessionId: string,
      path: string,
      content: string,
      overwrite = false,
    ): Promise<models.FsWriteResponse> {
      return this.request('PUT', `/api/v1/sessions/${enc(sessionId)}/fs/file`, {
        path,
        content,
        overwrite,
      });
    },
    meta(this: DaemonClient): Promise<models.Meta> {
      return this.request('GET', '/api/v1/meta');
    },
    authSession(this: DaemonClient): Promise<models.SessionAuth> {
      return this.request('GET', '/api/v1/auth/session');
    },
  });
}
