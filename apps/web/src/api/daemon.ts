// Thin typed daemon client (WEB-04): uniform envelope parsing, cookie or
// bearer auth, timeouts/abort, and one multiplexed event socket. HTTP methods
// are installed from routes.ts/routesPanels.ts/routesAdmin.ts so each file
// stays small; all models come from the generated contract.

import type {
  ApprovalRequestFrame,
  ApprovalResolvedFrame,
  EventFrame,
  models,
  QuestionRequestFrame,
  QuestionResolvedFrame,
  ServerFrame,
} from './generated';
import { installCoreRoutes } from './routes';
import { installAdminRoutes } from './routesAdmin';
import { installPanelRoutes } from './routesPanels';
import { EventTransport, isEventFrame } from './transport';

export type { EventFrame, ServerFrame };
export { isEventFrame };

interface Envelope<T> {
  ok: boolean;
  data?: T;
  error?: { code: string; message: string; details?: unknown };
  request_id: string;
}

export function isApprovalRequest(frame: ServerFrame): frame is ApprovalRequestFrame {
  return frame.type === 'approval_request';
}
export function isApprovalResolved(frame: ServerFrame): frame is ApprovalResolvedFrame {
  return frame.type === 'approval_resolved';
}
export function isQuestionRequest(frame: ServerFrame): frame is QuestionRequestFrame {
  return frame.type === 'question_request';
}
export function isQuestionResolved(frame: ServerFrame): frame is QuestionResolvedFrame {
  return frame.type === 'question_resolved';
}

export interface DaemonOptions {
  /** `http://127.0.0.1:PORT` (loopback daemon). */
  baseUrl: string;
  /** Root token or a session `wt-` ticket; empty when using the session cookie. */
  token: string;
  /** Client identity headers (`web` by default). */
  clientId?: string;
  clientName?: string;
  clientVersion?: string;
}

export interface RequestOptions {
  signal?: AbortSignal;
  timeoutMs?: number;
}

export class DaemonError extends Error {
  constructor(
    readonly code: string,
    message: string,
    readonly status: number,
    readonly details?: unknown,
  ) {
    super(message);
    this.name = 'DaemonError';
  }
}

export interface UnauthorizedEvent {
  message: string;
  status: number;
}

export class DaemonClient {
  readonly options: DaemonOptions;
  private readonly transport: EventTransport;
  private readonly frameListeners = new Set<(frame: ServerFrame) => void>();
  private readonly statusListeners = new Set<(connected: boolean) => void>();
  private readonly unauthorizedListeners = new Set<(event: UnauthorizedEvent) => void>();

  constructor(options: DaemonOptions) {
    this.options = { ...options };
    this.transport = new EventTransport({
      baseUrl: this.options.baseUrl,
      ticket: () => this.ticket(),
      onFrame: (frame) => {
        for (const listener of this.frameListeners) listener(frame);
      },
      onStatus: (connected) => {
        for (const listener of this.statusListeners) listener(connected);
      },
    });
  }

  /** Switch to the HttpOnly session cookie after same-origin token exchange. */
  useCookie(): void {
    this.options.token = '';
  }

  get usingCookie(): boolean {
    return this.options.token === '';
  }

  headers(hasBody: boolean): Record<string, string> {
    const id = this.options.clientId ?? 'web';
    const headers: Record<string, string> = {
      'x-omnicode-client-id': id,
      'x-omnicode-client-name': this.options.clientName ?? id,
      'x-omnicode-client-ui-mode': 'web',
    };
    if (this.options.clientVersion)
      headers['x-omnicode-client-version'] = this.options.clientVersion;
    if (this.options.token) headers.authorization = `Bearer ${this.options.token}`;
    if (hasBody) headers['content-type'] = 'application/json';
    return headers;
  }

  async request<T>(
    method: string,
    path: string,
    body?: unknown,
    options?: RequestOptions,
  ): Promise<T> {
    const controller = new AbortController();
    let timedOut = false;
    const timeout = setTimeout(() => {
      timedOut = true;
      controller.abort();
    }, options?.timeoutMs ?? 30_000);
    const onAbort = () => controller.abort();
    options?.signal?.addEventListener('abort', onAbort, { once: true });
    let response: Response;
    try {
      response = await fetch(`${this.options.baseUrl}${path}`, {
        method,
        credentials: 'same-origin',
        headers: this.headers(body !== undefined),
        body: body === undefined ? undefined : JSON.stringify(body),
        signal: controller.signal,
      });
    } catch (cause) {
      clearTimeout(timeout);
      options?.signal?.removeEventListener('abort', onAbort);
      if (responselikeAbort(cause) || timedOut) {
        const code = options?.signal?.aborted ? 'cancelled' : 'timeout';
        throw new DaemonError(
          code,
          code === 'timeout' ? 'request timed out' : 'request cancelled',
          0,
        );
      }
      throw new DaemonError('network', cause instanceof Error ? cause.message : String(cause), 0);
    }
    clearTimeout(timeout);
    options?.signal?.removeEventListener('abort', onAbort);
    const text = await response.text();
    let envelope: Envelope<T>;
    try {
      envelope = JSON.parse(text) as Envelope<T>;
    } catch {
      throw new DaemonError(
        'invalid_response',
        `daemon returned a non-JSON response (${response.status})`,
        response.status,
      );
    }
    if (!envelope.ok || envelope.error || envelope.data === undefined) {
      const error = envelope.error ?? { code: 'internal', message: response.statusText };
      if (response.status === 401 || error.code === 'unauthorized') {
        for (const listener of this.unauthorizedListeners) {
          listener({ message: error.message, status: response.status });
        }
      }
      throw new DaemonError(error.code, error.message, response.status, error.details);
    }
    return envelope.data;
  }

  /** One-shot WebSocket ticket (single use, 30 s). */
  async ticket(): Promise<string> {
    const data = await this.request<{ ticket: string; expires_in_ms?: number }>(
      'POST',
      '/api/v1/ws/ticket',
      undefined,
      { timeoutMs: 10_000 },
    );
    return data.ticket;
  }

  onFrame(listener: (frame: ServerFrame) => void): () => void {
    this.frameListeners.add(listener);
    return () => this.frameListeners.delete(listener);
  }

  onStatus(listener: (connected: boolean) => void): () => void {
    this.statusListeners.add(listener);
    return () => this.statusListeners.delete(listener);
  }

  onUnauthorized(listener: (event: UnauthorizedEvent) => void): () => void {
    this.unauthorizedListeners.add(listener);
    return () => this.unauthorizedListeners.delete(listener);
  }

  /** Subscribe to one session (multiplexed on the single socket). */
  subscribe(sessionId: string, after = 0): void {
    this.transport.subscribe(sessionId, after);
  }

  /** Legacy single-session connect (primary subscription). */
  connect(sessionId: string, after = 0): Promise<void> {
    this.transport.connect(sessionId, after);
    return Promise.resolve();
  }

  unsubscribe(sessionId: string): void {
    this.transport.unsubscribe(sessionId);
  }

  /** Force a socket reconnect and cursor resync. */
  resync(): void {
    this.transport.resync();
  }

  close(): void {
    this.transport.close();
  }
}

function responselikeAbort(cause: unknown): boolean {
  return cause instanceof DOMException && cause.name === 'AbortError';
}

installCoreRoutes(DaemonClient.prototype);
installPanelRoutes(DaemonClient.prototype);
installAdminRoutes(DaemonClient.prototype);
