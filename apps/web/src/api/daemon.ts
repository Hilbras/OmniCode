// Thin daemon client: REST through the uniform envelope plus one event
// socket with reconnect/backoff (spec 0026 R1). Types come from the generated
// contract (`./generated`), never hand-written.

import type {
  ApprovalRequestFrame,
  ApprovalResolvedFrame,
  EventFrame,
  models,
  QuestionRequestFrame,
  QuestionResolvedFrame,
  ServerFrame,
} from './generated';

type SessionView = models.SessionView;

export interface Envelope<T> {
  ok: boolean;
  data?: T;
  error?: { code: string; message: string; details?: unknown };
  request_id: string;
}

export interface DaemonOptions {
  /** `http://127.0.0.1:PORT` (loopback daemon). */
  baseUrl: string;
  /** Root token or a session `wt-` ticket for the socket. */
  token: string;
  /** Client identity headers (`web` by default). */
  clientId?: string;
  clientName?: string;
}

export class DaemonError extends Error {
  constructor(
    readonly code: string,
    message: string,
    readonly status: number,
  ) {
    super(message);
  }
}

export class DaemonClient {
  private socket?: WebSocket;
  private closed = false;
  private retry = 0;
  private listeners = new Set<(frame: ServerFrame) => void>();

  constructor(readonly options: DaemonOptions) {}

  private headers(): Record<string, string> {
    const id = this.options.clientId ?? 'web';
    return {
      authorization: `Bearer ${this.options.token}`,
      'x-omnicode-client-id': id,
      'x-omnicode-client-name': this.options.clientName ?? id,
      'x-omnicode-client-ui-mode': 'web',
    };
  }

  async request<T>(method: string, path: string, body?: unknown): Promise<T> {
    const response = await fetch(`${this.options.baseUrl}${path}`, {
      method,
      headers: { ...this.headers(), 'content-type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const envelope = (await response.json()) as Envelope<T>;
    if (!envelope.ok || envelope.error) {
      const error = envelope.error ?? { code: 'internal', message: response.statusText };
      throw new DaemonError(error.code, error.message, response.status);
    }
    return envelope.data as T;
  }

  listSessions(): Promise<{ sessions: SessionView[] }> {
    return this.request('GET', '/api/v1/sessions');
  }

  getSession(id: string): Promise<{ session: SessionView }> {
    return this.request('GET', `/api/v1/sessions/${encodeURIComponent(id)}`);
  }

  createSession(title: string): Promise<{ session: SessionView }> {
    return this.request('POST', '/api/v1/sessions', { title });
  }

  prompt(sessionId: string, text: string, wait = false): Promise<unknown> {
    return this.request('POST', `/api/v1/sessions/${encodeURIComponent(sessionId)}/prompt`, {
      text,
      wait,
    });
  }

  async messages(sessionId: string, afterSeq = 0, limit = 200): Promise<{ entries: unknown[] }> {
    return this.request(
      'GET',
      `/api/v1/sessions/${encodeURIComponent(sessionId)}/messages?after_seq=${afterSeq}&limit=${limit}`,
    );
  }

  /** One-shot WebSocket ticket (single use, 30 s). */
  async ticket(): Promise<string> {
    const data = await this.request<{ ticket: string }>('POST', '/api/v1/ws/ticket');
    return data.ticket;
  }

  onFrame(listener: (frame: ServerFrame) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  /** Connect the event socket (reconnects with capped exponential backoff). */
  async connect(sessionId: string, after = 0): Promise<void> {
    this.closed = false;
    const ticket = await this.ticket();
    const url = `${this.options.baseUrl.replace(/^http/, 'ws')}/ws?ticket=${ticket}`;
    const socket = new WebSocket(url);
    this.socket = socket;
    socket.onopen = () => {
      this.retry = 0;
      socket.send(JSON.stringify({ type: 'subscribe', session_id: sessionId, after }));
    };
    socket.onmessage = (message) => {
      if (typeof message.data !== 'string') return;
      try {
        const frame = JSON.parse(message.data) as ServerFrame;
        for (const listener of this.listeners) listener(frame);
      } catch {
        /* ignore malformed frames */
      }
    };
    socket.onclose = () => {
      if (this.closed) return;
      const delay = Math.min(1000 * 2 ** this.retry, 15_000);
      this.retry += 1;
      setTimeout(() => void this.connect(sessionId, after), delay);
    };
  }

  close(): void {
    this.closed = true;
    this.socket?.close();
    this.socket = undefined;
  }
}

/** Frames that carry a session event. */
export function isEventFrame(frame: ServerFrame): frame is EventFrame {
  return (frame as { type?: string }).type === 'event';
}

// The generated frame interfaces all declare `type: string` (not a literal),
// so the `ServerFrame` union does not discriminate in TypeScript. These
// guards narrow on the runtime tag instead.
export function isApprovalRequest(frame: ServerFrame): frame is ApprovalRequestFrame {
  return (frame as { type?: string }).type === 'approval_request';
}

export function isApprovalResolved(frame: ServerFrame): frame is ApprovalResolvedFrame {
  return (frame as { type?: string }).type === 'approval_resolved';
}

export function isQuestionRequest(frame: ServerFrame): frame is QuestionRequestFrame {
  return (frame as { type?: string }).type === 'question_request';
}

export function isQuestionResolved(frame: ServerFrame): frame is QuestionResolvedFrame {
  return (frame as { type?: string }).type === 'question_resolved';
}
