// Scripted daemon for the Playwright e2e (spec 0026c): HTTP + WebSocket
// endpoints in the generated contract's envelope and frame shapes, no Rust
// binary or provider needed. Used by `e2e/chat.spec.ts`.

import { createServer, type IncomingMessage, type Server, type ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';
import { WebSocket, WebSocketServer } from 'ws';

export interface MockEvent {
  kind: string;
  seq: number;
  payload?: unknown;
  ts?: number;
}

interface SessionRow {
  id: string;
  title: string;
  archived: boolean;
  last_seq: number;
  created_at: string;
  updated_at: string;
  main_agent: string;
  plan_mode: boolean;
  prompt_running: boolean;
}

export interface ScriptedDaemon {
  url: string;
  prompts: { sessionId: string; text: string }[];
  subscribeAfters: number[];
  dropConnections(): void;
  broadcast(sessionId: string, events: MockEvent[]): void;
  close(): Promise<void>;
}

const CREATED_AT = '2026-01-01T00:00:00Z';

export async function startScriptedDaemon(): Promise<ScriptedDaemon> {
  const sessions: SessionRow[] = [
    {
      id: 's-1',
      title: 'Scripted chat',
      archived: false,
      last_seq: 0,
      created_at: CREATED_AT,
      updated_at: CREATED_AT,
      main_agent: 'main',
      plan_mode: false,
      prompt_running: false,
    },
  ];
  const events = new Map<string, MockEvent[]>([['s-1', []]]);
  const tickets = new Set<string>();
  const subscribers = new Map<WebSocket, string>();
  const connections = new Set<WebSocket>();
  const prompts: { sessionId: string; text: string }[] = [];
  const subscribeAfters: number[] = [];
  let ticketCounter = 0;

  // The preview origin (:4173) differs from the daemon port, so the mock
  // answers CORS/preflight like the real daemon's admission layer does.
  const CORS = {
    'access-control-allow-origin': '*',
    'access-control-allow-headers': '*',
    'access-control-allow-methods': 'GET,POST,PUT,PATCH,DELETE,OPTIONS',
  };

  function json(res: ServerResponse, status: number, payload: unknown): void {
    res.writeHead(status, { 'content-type': 'application/json', ...CORS });
    res.end(JSON.stringify(payload));
  }

  function ok(res: ServerResponse, data: unknown, status = 200): void {
    json(res, status, { ok: true, data, request_id: 'req-1' });
  }

  function fail(
    res: ServerResponse,
    status: number,
    code: string,
    message: string,
    details?: unknown,
  ): void {
    json(res, status, { ok: false, error: { code, message, details }, request_id: 'req-1' });
  }

  async function body(req: IncomingMessage): Promise<Record<string, unknown>> {
    const chunks: Buffer[] = [];
    for await (const chunk of req) chunks.push(Buffer.from(chunk));
    try {
      return JSON.parse(Buffer.concat(chunks).toString('utf8')) as Record<string, unknown>;
    } catch {
      return {};
    }
  }

  function validateTicket(ticket: string | null): boolean {
    if (!ticket || !tickets.has(ticket)) return false;
    tickets.delete(ticket);
    return true;
  }

  function sendEvent(ws: WebSocket, sessionId: string, event: MockEvent): void {
    ws.send(
      JSON.stringify({
        type: 'event',
        session_id: sessionId,
        event: {
          ...event,
          agent_id: 'main',
          session_id: sessionId,
          ts: event.ts ?? Date.now(),
        },
      }),
    );
  }

  function broadcast(sessionId: string, batch: MockEvent[]): void {
    let stored = events.get(sessionId);
    if (!stored) {
      stored = [];
      events.set(sessionId, stored);
    }
    for (const event of batch) {
      stored.push(event);
      for (const [ws, subscribed] of subscribers) {
        if (subscribed === sessionId && ws.readyState === WebSocket.OPEN) {
          sendEvent(ws, sessionId, event);
        }
      }
    }
  }

  function scriptTurn(sessionId: string, text: string): void {
    let seq = events.get(sessionId)?.at(-1)?.seq ?? 0;
    const next = () => {
      seq += 1;
      return seq;
    };
    const steps: MockEvent[] = [
      { kind: 'prompt_submitted', seq: next(), payload: { text } },
      { kind: 'assistant_delta', seq: next(), payload: { text: 'Hello ' } },
      { kind: 'assistant_delta', seq: next(), payload: { text: '**world**' } },
      { kind: 'assistant_message', seq: next(), payload: { text: '' } },
      {
        kind: 'tool_call_started',
        seq: next(),
        payload: { tool_call_id: 'call-1', tool_name: 'Bash', args: { command: 'echo hi' } },
      },
      {
        kind: 'tool_call_finished',
        seq: next(),
        payload: { tool_call_id: 'call-1', output: 'hi' },
      },
      { kind: 'usage', seq: next(), payload: { context_tokens: 1234 } },
    ];
    // Two batches so the streamed answer is observable in the browser.
    setTimeout(() => broadcast(sessionId, steps.slice(0, 4)), 20);
    setTimeout(() => broadcast(sessionId, steps.slice(4)), 70);
  }

  async function handle(req: IncomingMessage, res: ServerResponse): Promise<void> {
    const url = new URL(req.url ?? '/', 'http://127.0.0.1');
    const path = url.pathname;
    const method = req.method ?? 'GET';

    if (method === 'OPTIONS') {
      res.writeHead(204, CORS);
      res.end();
      return;
    }

    if (method === 'GET' && path === '/api/v1/sessions') return ok(res, { sessions });
    if (method === 'POST' && path === '/api/v1/sessions') {
      const data = await body(req);
      const session: SessionRow = {
        id: `s-${sessions.length + 1}`,
        title: typeof data.title === 'string' ? data.title : 'Chat',
        archived: false,
        last_seq: 0,
        created_at: CREATED_AT,
        updated_at: CREATED_AT,
        main_agent: 'main',
        plan_mode: false,
        prompt_running: false,
      };
      sessions.unshift(session);
      events.set(session.id, []);
      return ok(res, { session }, 201);
    }
    if (method === 'GET' && path === '/api/v1/providers') return ok(res, { providers: [] });
    if (method === 'GET' && path === '/api/v1/models') return ok(res, { default: null });
    if (method === 'GET' && path === '/api/v1/approvals') return ok(res, { approvals: [] });
    if (method === 'GET' && path === '/api/v1/questions') return ok(res, { questions: [] });

    if (method === 'POST' && path === '/api/v1/ws/ticket') {
      ticketCounter += 1;
      const ticket = `t-${ticketCounter}`;
      tickets.add(ticket);
      return ok(res, { ticket, expires_in_ms: 30000 });
    }

    const promptMatch = path.match(/^\/api\/v1\/sessions\/([^/]+)\/prompt$/);
    if (method === 'POST' && promptMatch) {
      const id = decodeURIComponent(promptMatch[1] ?? '');
      const data = await body(req);
      const text = typeof data.text === 'string' ? data.text : '';
      prompts.push({ sessionId: id, text });
      ok(res, { accepted: true }, 202);
      scriptTurn(id, text);
      return;
    }

    const fsFile = path.match(/^\/api\/v1\/sessions\/([^/]+)\/fs\/file$/);
    if (method === 'GET' && fsFile) {
      const target = url.searchParams.get('path') ?? '';
      if (target === 'secret.txt') {
        return fail(res, 403, 'forbidden_path', 'path is sensitive', { verdict: 'sensitive' });
      }
      if (target === 'notes.md') return ok(res, { path: 'notes.md', content: '# Notes', bytes: 7 });
      return fail(res, 404, 'not_found', 'file not found');
    }

    const fsList = path.match(/^\/api\/v1\/sessions\/([^/]+)\/fs$/);
    if (method === 'GET' && fsList) {
      return ok(res, {
        path: '.',
        truncated: false,
        entries: [
          { name: 'notes.md', path: 'notes.md', kind: 'file', size: 7, sensitive: false },
          { name: 'secret.txt', path: 'secret.txt', kind: 'file', size: 6, sensitive: true },
        ],
      });
    }

    fail(res, 404, 'not_found', `no route ${method} ${path}`);
  }

  const server: Server = createServer((req, res) => {
    void handle(req, res);
  });

  const wss = new WebSocketServer({ noServer: true });
  server.on('upgrade', (request, socket, head) => {
    const url = new URL(request.url ?? '/', 'http://127.0.0.1');
    if (url.pathname !== '/ws' || !validateTicket(url.searchParams.get('ticket'))) {
      socket.destroy();
      return;
    }
    wss.handleUpgrade(request, socket, head, (ws) => wss.emit('connection', ws, request));
  });
  wss.on('connection', (ws) => {
    connections.add(ws);
    ws.on('message', (raw) => {
      let frame: { type?: string; session_id?: string; after?: number; id?: unknown };
      try {
        frame = JSON.parse(String(raw)) as {
          type?: string;
          session_id?: string;
          after?: number;
          id?: unknown;
        };
      } catch {
        return;
      }
      if (frame.type === 'ping') {
        ws.send(JSON.stringify({ type: 'pong', id: frame.id ?? null }));
        return;
      }
      if (frame.type === 'subscribe' && frame.session_id) {
        const after = typeof frame.after === 'number' ? frame.after : 0;
        subscribeAfters.push(after);
        subscribers.set(ws, frame.session_id);
        const stored = events.get(frame.session_id) ?? [];
        ws.send(
          JSON.stringify({
            type: 'subscribed',
            session_id: frame.session_id,
            after,
            watermark: stored.at(-1)?.seq ?? 0,
            replay_count: 0,
            following: true,
          }),
        );
        for (const event of stored) {
          if (event.seq > after) sendEvent(ws, frame.session_id, event);
        }
      }
    });
    ws.on('close', () => {
      connections.delete(ws);
      subscribers.delete(ws);
    });
  });

  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => resolve());
  });
  const port = (server.address() as AddressInfo).port;

  return {
    url: `http://127.0.0.1:${port}`,
    prompts,
    subscribeAfters,
    dropConnections() {
      for (const ws of connections) ws.terminate();
    },
    broadcast,
    async close() {
      for (const ws of connections) ws.terminate();
      wss.close();
      server.closeAllConnections?.();
      await new Promise<void>((resolve) => server.close(() => resolve()));
    },
  };
}
