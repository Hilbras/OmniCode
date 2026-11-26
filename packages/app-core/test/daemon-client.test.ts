// packages/app-core/test/daemon-client.test.ts
// DaemonOmnicodeWebApi public REST adapter: session export binary/error contracts,
// getSessionGoal wire → app mapping, and raw stream-coordinate delivery.
// Wiring: real client/projector; fetch or WebSocket is stubbed at the network
// boundary; the tracer is a recording fake.
// Run: pnpm exec vitest run packages/app-core/test/daemon-client.test.ts

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { DaemonOmnicodeWebApi } from '../src/api/daemon/client';
import { createAgentProjector } from '../src/api/daemon/agentEventProjector';
import { DaemonApiError, DaemonNetworkError, isDaemonTimeoutError, isUnsupportedCapabilityError } from '../src/api/errors';
import type { RestRequestInfo, Translator } from '../src/contracts';
import type { AppEvent, OmnicodeEventConnection } from '../src/api/types';
import type { ConversationTurnsPage as ApiConversationTurnsPage } from '../src/api';
import type { ConversationTurnsPage as ConversationTurnsPageModel } from '../src/conversation';

const t: Translator = (key) => key;
const tracedRequests: RestRequestInfo[] = [];

class FakeWebSocket {
  static readonly OPEN = 1;
  static instances: FakeWebSocket[] = [];

  readonly OPEN = FakeWebSocket.OPEN;
  readyState = FakeWebSocket.OPEN;
  onopen: (() => void) | null = null;
  onmessage: ((event: MessageEvent) => void) | null = null;
  onerror: (() => void) | null = null;
  onclose: ((event?: CloseEvent) => void) | null = null;

  constructor(_url: string, _protocols?: string | string[]) {
    FakeWebSocket.instances.push(this);
  }

  send(_data: string): void {}

  close(): void {
    this.readyState = 3;
    this.onclose?.();
  }

  emit(frame: unknown): void {
    this.onmessage?.({ data: JSON.stringify(frame) } as MessageEvent);
  }
}

function envelope(data: unknown): Response {
  return new Response(JSON.stringify({ code: 0, msg: '', data }), {
    status: 200,
    headers: { 'content-type': 'application/json' },
  });
}

const WIRE_GOAL = {
  goalId: 'goal_1',
  objective: 'fix all lint warnings',
  status: 'active',
  turnsUsed: 1,
  tokensUsed: 0,
  wallClockMs: 0,
  budget: {
    tokenBudget: null,
    turnBudget: null,
    wallClockBudgetMs: null,
    remainingTokens: null,
    remainingTurns: null,
    remainingWallClockMs: null,
    tokenBudgetReached: false,
    turnBudgetReached: false,
    wallClockBudgetReached: false,
    overBudget: false,
  },
};

function createApi(): DaemonOmnicodeWebApi {
  return new DaemonOmnicodeWebApi({
    origin: 'http://daemon.test',
    identity: {
      clientId: 'web_test',
      clientName: 'test',
      clientVersion: '0.0.0',
      clientUiMode: 'test',
    },
    tracer: {
      restRequest: (info) => tracedRequests.push(info),
    },
    projectorFactory: () => createAgentProjector({ t }),
  });
}

describe('DaemonOmnicodeWebApi.exportSession', () => {
  beforeEach(() => {
    vi.stubGlobal('location', { search: '?debug=1' });
    vi.stubGlobal('fetch', vi.fn());
    tracedRequests.length = 0;
  });

  afterEach(() => {
    tracedRequests.length = 0;
    vi.unstubAllGlobals();
  });

  it('posts the Web log to the encoded session export endpoint and returns the ZIP', async () => {
    vi.mocked(fetch).mockResolvedValue(
      new Response(new Uint8Array([80, 75, 3, 4]), {
        status: 200,
        headers: {
          'content-type': 'application/zip',
          'content-disposition': 'attachment; filename="session-export.zip"',
        },
      }),
    );

    const result = await createApi().exportSession('sess/1', '{"event":"safe"}');

    expect(vi.mocked(fetch).mock.calls[0]?.[0]).toBe(
      'http://daemon.test/api/v1/sessions/sess%2F1/export',
    );
    expect(vi.mocked(fetch).mock.calls[0]?.[1]).toMatchObject({
      method: 'POST',
      body: JSON.stringify({ web_log: '{"event":"safe"}' }),
    });
    expect(result.fileName).toBe('session-export.zip');
    expect(result.blob.size).toBe(4);
  });

  it('sends the desktop flag only when requested', async () => {
    const zipResponse = () =>
      new Response(new Uint8Array([80, 75]), {
        status: 200,
        headers: { 'content-type': 'application/zip' },
      });
    vi.mocked(fetch).mockImplementation(() => Promise.resolve(zipResponse()));

    await createApi().exportSession('sess_1', 'log', { desktop: true });
    expect(vi.mocked(fetch).mock.calls[0]?.[1]).toMatchObject({
      body: JSON.stringify({ web_log: 'log', desktop: true }),
    });

    vi.mocked(fetch).mockClear();
    await createApi().exportSession('sess_1', 'log');
    expect(vi.mocked(fetch).mock.calls[0]?.[1]).toMatchObject({
      body: JSON.stringify({ web_log: 'log' }),
    });
  });

  it('retries without the desktop flag when the server predates it', async () => {
    vi.mocked(fetch)
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({ code: 40001, msg: 'unrecognized key: desktop', request_id: 'req_old' }),
          { status: 200, headers: { 'content-type': 'application/json' } },
        ),
      )
      .mockResolvedValueOnce(
        new Response(new Uint8Array([80, 75, 3, 4]), {
          status: 200,
          headers: {
            'content-type': 'application/zip',
            'content-disposition': 'attachment; filename="session-export.zip"',
          },
        }),
      );

    const result = await createApi().exportSession('sess_1', 'log', { desktop: true });

    expect(vi.mocked(fetch)).toHaveBeenCalledTimes(2);
    expect(vi.mocked(fetch).mock.calls[0]?.[1]).toMatchObject({
      body: JSON.stringify({ web_log: 'log', desktop: true }),
    });
    expect(vi.mocked(fetch).mock.calls[1]?.[1]).toMatchObject({
      body: JSON.stringify({ web_log: 'log' }),
    });
    expect(result.fileName).toBe('session-export.zip');
  });

  it('falls back to a session-id ZIP name for an unsafe response filename', async () => {
    vi.mocked(fetch).mockResolvedValue(
      new Response(new Uint8Array([80, 75]), {
        status: 200,
        headers: {
          'content-type': 'application/zip',
          'content-disposition': 'attachment; filename="../credentials.zip"',
        },
      }),
    );

    const result = await createApi().exportSession('sess_1');

    expect(result.fileName).toBe('sess_1.zip');
  });

  it('parses a JSON error envelope returned by the export endpoint', async () => {
    vi.mocked(fetch).mockResolvedValue(
      new Response(
        JSON.stringify({ code: 41301, msg: 'export too large', request_id: 'req_server' }),
        { status: 200, headers: { 'content-type': 'application/json' } },
      ),
    );

    const caught = await createApi()
      .exportSession('sess_1', 'log')
      .catch((error: unknown) => error);

    expect(caught).toBeInstanceOf(DaemonApiError);
    expect(caught).toMatchObject({ code: 41301, requestId: 'req_server' });
  });

  it('rejects a successful response whose media type is not a ZIP', async () => {
    vi.mocked(fetch).mockResolvedValue(
      new Response('not a zip', {
        status: 200,
        headers: { 'content-type': 'text/plain' },
      }),
    );

    const caught = await createApi().exportSession('sess_1').catch((error: unknown) => error);

    expect(caught).toBeInstanceOf(DaemonNetworkError);
    expect(caught).toMatchObject({ phase: 'parse', contentType: 'text/plain' });
  });

  it('records only Web-log counts in the request trace', async () => {
    vi.mocked(fetch).mockResolvedValue(
      new Response(new Uint8Array([80, 75]), {
        status: 200,
        headers: { 'content-type': 'application/zip' },
      }),
    );
    const secret = 'PROMPT_CONTENT_MUST_NOT_ENTER_TRACE';

    await createApi().exportSession('sess_1', `${secret}\nsecond line`);

    // The client must hand the tracer only Web-log counts, never the content.
    const trace = JSON.stringify(tracedRequests);
    expect(tracedRequests).not.toHaveLength(0);
    expect(trace).not.toContain(secret);
    expect(trace).toContain('web_log_bytes');
    expect(trace).toContain('web_log_entries');
  });
});

describe('DaemonOmnicodeWebApi.generateSessionTitle', () => {
  beforeEach(() => {
    vi.stubGlobal('fetch', vi.fn());
    tracedRequests.length = 0;
  });

  afterEach(() => {
    tracedRequests.length = 0;
    vi.unstubAllGlobals();
  });

  it('posts to the title/generate endpoint and returns the generated title', async () => {
    vi.mocked(fetch).mockResolvedValue(envelope({ title: 'Fix lint warnings' }));

    const result = await createApi().generateSessionTitle('sess/1');

    expect(vi.mocked(fetch).mock.calls[0]?.[0]).toBe(
      'http://daemon.test/api/v1/sessions/sess%2F1/title/generate',
    );
    expect(vi.mocked(fetch).mock.calls[0]?.[1]).toMatchObject({
      method: 'POST',
      body: JSON.stringify({}),
    });
    expect(result).toBe('Fix lint warnings');
  });

  it('sends the force flag only when requested', async () => {
    vi.mocked(fetch).mockResolvedValue(envelope({ title: 't' }));

    await createApi().generateSessionTitle('sess_1', { force: true });
    expect(vi.mocked(fetch).mock.calls[0]?.[1]).toMatchObject({
      body: JSON.stringify({ force: true }),
    });

    vi.mocked(fetch).mockClear();
    await createApi().generateSessionTitle('sess_1');
    expect(vi.mocked(fetch).mock.calls[0]?.[1]).toMatchObject({
      body: JSON.stringify({}),
    });
  });

  it('passes the excerpt source through when given', async () => {
    vi.mocked(fetch).mockResolvedValue(envelope({ title: 't' }));

    await createApi().generateSessionTitle('sess_1', { source: 'first_turn' });
    expect(vi.mocked(fetch).mock.calls[0]?.[1]).toMatchObject({
      body: JSON.stringify({ source: 'first_turn' }),
    });

    vi.mocked(fetch).mockClear();
    await createApi().generateSessionTitle('sess_1', { force: true, source: 'digest' });
    expect(vi.mocked(fetch).mock.calls[0]?.[1]).toMatchObject({
      body: JSON.stringify({ force: true, source: 'digest' }),
    });
  });

  it('returns null when generation is unavailable (40922)', async () => {
    vi.mocked(fetch).mockResolvedValue(
      new Response(
        JSON.stringify({
          code: 40922,
          msg: 'session title generation is unavailable',
          request_id: 'req_1',
        }),
        { status: 409, headers: { 'content-type': 'application/json' } },
      ),
    );

    await expect(createApi().generateSessionTitle('sess_1')).resolves.toBeNull();
  });

  it('returns null for a bare 404 from a server predating the route', async () => {
    vi.mocked(fetch).mockResolvedValue(
      new Response('Not Found', { status: 404, headers: { 'content-type': 'text/plain' } }),
    );

    await expect(createApi().generateSessionTitle('sess_1')).resolves.toBeNull();
  });

  it('returns null on a network error', async () => {
    vi.mocked(fetch).mockRejectedValue(new TypeError('fetch failed'));

    await expect(createApi().generateSessionTitle('sess_1')).resolves.toBeNull();
  });

  it('returns null when the success envelope carries no usable title', async () => {
    vi.mocked(fetch).mockResolvedValue(envelope({}));

    await expect(createApi().generateSessionTitle('sess_1')).resolves.toBeNull();
  });
});

describe('DaemonOmnicodeWebApi fork timeout budget', () => {
  beforeEach(() => {
    vi.stubGlobal('fetch', vi.fn());
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  // What fetch rejects with when our own AbortSignal.timeout fires.
  const timeoutRejection = () =>
    Promise.reject(new DOMException('signal timed out', 'TimeoutError'));

  it('forkSession waits five minutes before aborting', async () => {
    vi.mocked(fetch).mockImplementation(timeoutRejection);

    const caught = await createApi()
      .forkSession('sess_1')
      .catch((error: unknown) => error);

    expect(caught).toBeInstanceOf(DaemonNetworkError);
    expect(caught).toMatchObject({ timeoutMs: 300_000, phase: 'fetch' });
    expect(isDaemonTimeoutError(caught)).toBe(true);
  });

  it('createChildSession shares the fork budget (the daemon forks server-side)', async () => {
    vi.mocked(fetch).mockImplementation(timeoutRejection);

    const caught = await createApi()
      .createChildSession('sess_1')
      .catch((error: unknown) => error);

    expect(caught).toMatchObject({ timeoutMs: 300_000 });
  });

  it('ordinary session actions keep the default 30s budget', async () => {
    vi.mocked(fetch).mockImplementation(timeoutRejection);

    const caught = await createApi()
      .undoSession('sess_1')
      .catch((error: unknown) => error);

    expect(caught).toMatchObject({ timeoutMs: 30_000 });
    expect(isDaemonTimeoutError(caught)).toBe(true);
  });

  it('a connect failure is not reported as a timeout', async () => {
    vi.mocked(fetch).mockRejectedValue(new TypeError('fetch failed'));

    const caught = await createApi()
      .forkSession('sess_1')
      .catch((error: unknown) => error);

    expect(caught).toBeInstanceOf(DaemonNetworkError);
    expect(isDaemonTimeoutError(caught)).toBe(false);
  });
});

describe('DaemonOmnicodeWebApi.getSessionGoal', () => {
  beforeEach(() => {
    vi.stubGlobal('fetch', vi.fn());
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('maps a present goal snapshot', async () => {
    vi.mocked(fetch).mockResolvedValue(envelope(WIRE_GOAL));
    const goal = await createApi().getSessionGoal('sess_1');
    expect(goal?.objective).toBe('fix all lint warnings');
    expect(goal?.status).toBe('active');
    expect(goal?.turnsUsed).toBe(1);
  });

  it('maps null to null (no active goal)', async () => {
    vi.mocked(fetch).mockResolvedValue(envelope(null));
    const goal = await createApi().getSessionGoal('sess_1');
    expect(goal).toBeNull();
  });

  it('requests the session goal endpoint', async () => {
    vi.mocked(fetch).mockResolvedValue(envelope(null));
    await createApi().getSessionGoal('sess_42');
    expect(vi.mocked(fetch).mock.calls[0]?.[0]).toBe(
      'http://daemon.test/api/v1/sessions/sess_42/goal',
    );
  });
});

describe('DaemonOmnicodeWebApi.connectEvents', () => {
  let connection: OmnicodeEventConnection | undefined;

  afterEach(() => {
    connection?.close();
    connection = undefined;
    vi.unstubAllGlobals();
  });

  it('projects list-level work facts from the global session event', () => {
    FakeWebSocket.instances = [];
    vi.stubGlobal('WebSocket', FakeWebSocket as unknown as typeof WebSocket);
    const received: AppEvent[] = [];
    connection = createApi().connectEvents({
      onEvent(event) {
        received.push(event);
      },
      onResync() {},
      onError() {},
      onConnectionChange() {},
    });
    const [socket] = FakeWebSocket.instances;
    if (socket === undefined) throw new Error('WebSocket was not created');

    socket.emit({ type: 'server_hello', payload: { protocol_version: 2 } });
    socket.emit({
      type: 'event.session.work_changed',
      seq: 1,
      session_id: 'session-1',
      timestamp: '2026-01-01T00:00:00.000Z',
      payload: {
        busy: true,
        main_turn_active: false,
        pending_interaction: 'question',
      },
    });

    expect(received).toContainEqual({
      type: 'sessionWorkChanged',
      sessionId: 'session-1',
      busy: true,
      mainTurnActive: false,
      pendingInteraction: 'question',
      lastTurnReason: undefined,
    });
  });

  it('unsubscribe drops the session projection state (transcript copies included)', () => {
    FakeWebSocket.instances = [];
    vi.stubGlobal('WebSocket', FakeWebSocket as unknown as typeof WebSocket);
    // Hold the projector instance so the test can observe its per-session map.
    const projector = createAgentProjector({ t });
    const api = new DaemonOmnicodeWebApi({
      origin: 'http://daemon.test',
      identity: {
        clientId: 'web_test',
        clientName: 'test',
        clientVersion: '0.0.0',
        clientUiMode: 'test',
      },
      tracer: {
        restRequest: (info) => tracedRequests.push(info),
      },
      projectorFactory: () => projector,
    });
    connection = api.connectEvents({
      onEvent() {},
      onResync() {},
      onError() {},
      onConnectionChange() {},
    });
    const socket = FakeWebSocket.instances[0]!;

    socket.emit({ type: 'server_hello', payload: { protocol_version: 2 } });
    socket.emit({
      type: 'turn.started',
      seq: 1,
      session_id: 'session-1',
      timestamp: '2026-01-01T00:00:00.000Z',
      payload: { agentId: 'main', turnId: 7 },
    });
    socket.emit({
      type: 'turn.step.started',
      seq: 2,
      session_id: 'session-1',
      timestamp: '2026-01-01T00:00:00.000Z',
      payload: { agentId: 'main', turnId: 7, step: 1 },
    });
    expect(projector.hasSessionState('session-1')).toBe(true);

    connection.unsubscribe('session-1');
    // The sessions-map entry itself is gone — not just reset to empty.
    expect(projector.hasSessionState('session-1')).toBe(false);
  });
});

describe('DaemonOmnicodeWebApi.startOAuthLogin', () => {
  beforeEach(() => {
    vi.stubGlobal('location', { search: '?debug=1' });
    vi.stubGlobal('fetch', vi.fn());
    tracedRequests.length = 0;
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  const PENDING_FLOW = {
    flow_id: 'oauth_1',
    provider: 'omnicode',
    status: 'pending',
    verification_uri: 'https://example.com/device',
    verification_uri_complete: 'https://example.com/device?code=ABCD',
    user_code: 'ABCD-EFGH',
    expires_in: 900,
    interval: 5,
    expires_at: '2026-01-01T00:15:00.000Z',
  };

  it('posts the picked region and maps the pending flow', async () => {
    vi.mocked(fetch).mockResolvedValueOnce(envelope(PENDING_FLOW));

    const result = await createApi().startOAuthLogin('global');

    expect(vi.mocked(fetch)).toHaveBeenCalledTimes(1);
    expect(vi.mocked(fetch).mock.calls[0]?.[1]).toMatchObject({
      method: 'POST',
      body: JSON.stringify({ region: 'global' }),
    });
    expect(result).toMatchObject({
      flowId: 'oauth_1',
      status: 'pending',
      verificationUriComplete: 'https://example.com/device?code=ABCD',
    });
  });

  it('sends an empty body when no region is picked', async () => {
    vi.mocked(fetch).mockResolvedValueOnce(envelope(PENDING_FLOW));

    await createApi().startOAuthLogin();

    expect(vi.mocked(fetch).mock.calls[0]?.[1]).toMatchObject({
      body: JSON.stringify({}),
    });
  });

  it('retries once without the region when the server rejects it with 40001', async () => {
    // Pre-region daemons actually strip the unknown field silently (zod
    // default, no additionalProperties in the fastify schema) — this covers
    // any stricter server that does reject it.
    vi.mocked(fetch)
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({ code: 40001, msg: 'unrecognized key: region', request_id: 'req_old' }),
          { status: 200, headers: { 'content-type': 'application/json' } },
        ),
      )
      .mockResolvedValueOnce(envelope(PENDING_FLOW));

    const result = await createApi().startOAuthLogin('mainland-cn');

    expect(vi.mocked(fetch)).toHaveBeenCalledTimes(2);
    expect(vi.mocked(fetch).mock.calls[0]?.[1]).toMatchObject({
      body: JSON.stringify({ region: 'mainland-cn' }),
    });
    expect(vi.mocked(fetch).mock.calls[1]?.[1]).toMatchObject({
      body: JSON.stringify({}),
    });
    expect(result).toMatchObject({ flowId: 'oauth_1', status: 'pending' });
  });

  it('does not retry on a non-validation error', async () => {
    vi.mocked(fetch).mockResolvedValueOnce(
      new Response(JSON.stringify({ code: 50001, msg: 'boom', request_id: 'req_x' }), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      }),
    );

    await expect(createApi().startOAuthLogin('mainland-cn')).rejects.toThrowError(DaemonApiError);
    expect(vi.mocked(fetch)).toHaveBeenCalledTimes(1);
  });

  it('does not retry a 40001 when no region was sent (nothing to drop)', async () => {
    vi.mocked(fetch).mockResolvedValueOnce(
      new Response(JSON.stringify({ code: 40001, msg: 'bad body', request_id: 'req_y' }), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      }),
    );

    await expect(createApi().startOAuthLogin()).rejects.toThrowError(DaemonApiError);
    expect(vi.mocked(fetch)).toHaveBeenCalledTimes(1);
  });
});

describe('DaemonOmnicodeWebApi session media', () => {
  beforeEach(() => {
    vi.stubGlobal('fetch', vi.fn());
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('builds the session-scoped media URL', () => {
    expect(createApi().getSessionMediaUrl('sess/1', 'f_abc')).toBe(
      'http://daemon.test/api/v1/sessions/sess%2F1/media/f_abc',
    );
  });

  it('fetches session media bytes from the session-scoped route with auth', async () => {
    vi.mocked(fetch).mockResolvedValue(
      new Response(new Uint8Array([1, 2, 3]), {
        status: 200,
        headers: { 'content-type': 'image/png' },
      }),
    );

    const blob = await createApi().getSessionMediaBlob('sess/1', 'f_abc');

    expect(vi.mocked(fetch).mock.calls[0]?.[0]).toBe(
      'http://daemon.test/api/v1/sessions/sess%2F1/media/f_abc',
    );
    expect(blob.size).toBe(3);
  });

  it('preserves the session_media source kind in prompt submissions', async () => {
    vi.mocked(fetch).mockResolvedValue(
      envelope({
        prompt_id: 'prompt-1',
        user_message_id: 'message-1',
        status: 'running',
        content: [],
        created_at: '2026-01-01T00:00:00.000Z',
      }),
    );

    await createApi().submitPrompt('sess/1', {
      content: [{ type: 'image', source: { kind: 'sessionMedia', fileId: 'f_abc' } }],
    });

    const [url, init] = vi.mocked(fetch).mock.calls[0] as [string, RequestInit];
    expect(url).toBe('http://daemon.test/api/v1/sessions/sess%2F1/prompts');
    if (typeof init.body !== 'string') throw new Error('expected JSON request body');
    expect(JSON.parse(init.body)).toMatchObject({
      content: [{ type: 'image', source: { kind: 'session_media', file_id: 'f_abc' } }],
    });
  });
});

describe('DaemonOmnicodeWebApi unsupported capabilities', () => {
  it('reports which UI capabilities the daemon does not host', () => {
    expect(createApi().uiCapabilities()).toEqual({
      sessionTakeover: false,
      sessionRating: false,
      remoteHosts: false,
    });
  });

  it('rejects takeover, rating, and remote-host operations with a typed result', async () => {
    const api = createApi();
    const unsupported: ReadonlyArray<readonly [string, () => Promise<unknown>]> = [
      ['sessionTakeover', () => api.takeoverSessionLock('sess-1')],
      ['sessionRating', () => api.evaluateSessionRating('sess-1', 'turn-1')],
      ['sessionRating', () => api.reportSessionRating('sess-1', { op: 'shown', appearanceId: 'a1' })],
      ['remoteHosts', () => api.connectHost('host-1')],
      ['remoteHosts', () => api.testHost({ host: 'host-1' })],
      ['remoteHosts', () => api.putHost({ host: 'host-1' })],
      ['remoteHosts', () => api.deleteHost('host-1')],
      ['remoteHosts', () => api.copyProvidersToHost('host-1')],
    ];

    for (const [capability, run] of unsupported) {
      const error = await run().then(
        () => null,
        (thrown: unknown) => thrown,
      );
      expect(isUnsupportedCapabilityError(error)).toBe(true);
      expect(error).toMatchObject({ code: 'UNSUPPORTED_CAPABILITY', capability });
    }
  });

  it('rejects the context-summary card with an explicit no-route error', async () => {
    const error = await createApi()
      .getSessionContextSummary('sess-1')
      .then(
        () => null,
        (thrown: unknown) => thrown,
      );
    expect(error).toBeInstanceOf(Error);
    expect((error as Error).message).toContain('getSessionContextSummary is not supported by this daemon');
  });

  it('still answers the read-only host lists with an empty local registry', async () => {
    const api = createApi();
    await expect(api.listHosts()).resolves.toEqual([]);
    await expect(api.listHostSshConfig()).resolves.toEqual({
      configPath: '',
      exists: false,
      hosts: [],
    });
  });
});

describe('DaemonOmnicodeWebApi contract completion', () => {
  beforeEach(() => {
    vi.stubGlobal('fetch', vi.fn());
    tracedRequests.length = 0;
  });

  afterEach(() => {
    tracedRequests.length = 0;
    vi.unstubAllGlobals();
  });

  it('maps getMeta home_dir and defaults it to empty on older servers', async () => {
    const base = {
      server_version: '1',
      server_id: 'srv',
      started_at: '2026-01-01T00:00:00Z',
      capabilities: {},
    };
    vi.mocked(fetch).mockResolvedValueOnce(envelope({ ...base, home_dir: '/home/dev' }));
    await expect(createApi().getMeta()).resolves.toMatchObject({ homeDir: '/home/dev' });

    vi.mocked(fetch).mockResolvedValueOnce(envelope(base));
    await expect(createApi().getMeta()).resolves.toMatchObject({ homeDir: '' });
  });

  it('maps getAuth models_ready onto both ready and modelsReady', async () => {
    vi.mocked(fetch).mockResolvedValue(
      envelope({ models_ready: true, providers_count: 2, managed_provider: null }),
    );

    const auth = await createApi().getAuth();

    expect(auth).toEqual({
      ready: true,
      modelsReady: true,
      providersCount: 2,
      defaultModel: null,
      managedProvider: null,
    });
  });

  it('maps sessions-page token/total/host fields and defaults them on v1', async () => {
    const wireSession = {
      id: 's_1',
      title: 't',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
      busy: false,
      archived: false,
      metadata: { cwd: '/w' },
      agent_config: { model: 'm' },
      usage: {
        input_tokens: 0,
        output_tokens: 0,
        cache_read_tokens: 0,
        cache_creation_tokens: 0,
        total_cost_usd: 0,
        context_tokens: 0,
        context_limit: 0,
        turn_count: 0,
      },
      permission_rules: [],
      message_count: 0,
      last_seq: 0,
    };
    vi.mocked(fetch).mockResolvedValueOnce(
      envelope({
        items: [wireSession],
        has_more: true,
        next_page_token: 'tok_2',
        total: 9,
        unavailable_hosts: ['h_2'],
      }),
    );
    await expect(createApi().listSessions({ pageSize: 1 })).resolves.toMatchObject({
      hasMore: true,
      nextPageToken: 'tok_2',
      total: 9,
      unavailableHosts: ['h_2'],
    });

    vi.mocked(fetch).mockResolvedValueOnce(
      envelope({ items: [wireSession], has_more: false }),
    );
    await expect(createApi().listSessions()).resolves.toMatchObject({
      nextPageToken: null,
      total: 1,
    });
  });

  it('keeps the conversation turns page shape unified with has_more', () => {
    const page: ApiConversationTurnsPage = { turns: [], has_more: false };
    const model: ConversationTurnsPageModel = page;
    expect(model.has_more).toBe(false);
  });

  it('posts idempotency_key and additional_dirs when adding a workspace', async () => {
    vi.mocked(fetch).mockResolvedValue(
      envelope({ id: 'wd_x_abc', root: '/repo', name: 'repo', additional_dirs: [], session_count: 0 }),
    );

    await createApi().addWorkspace({
      root: '/repo',
      name: 'repo',
      additionalDirs: ['/repo/extra'],
      idempotencyKey: 'idem-1',
    });

    const [url, init] = vi.mocked(fetch).mock.calls[0] as [string, RequestInit];
    expect(url).toBe('http://daemon.test/api/v1/workspaces');
    expect(JSON.parse(init.body as string)).toEqual({
      root: '/repo',
      idempotency_key: 'idem-1',
      name: 'repo',
      additional_dirs: ['/repo/extra'],
    });
  });

  it('patches only the workspace fields that were provided', async () => {
    // A fresh Response per call — a reused body can only be consumed once.
    vi.mocked(fetch).mockImplementation(() =>
      Promise.resolve(
        envelope({ id: 'wd_x_abc', root: '/repo', name: 'repo', additional_dirs: ['/a'], session_count: 0 }),
      ),
    );

    await createApi().updateWorkspace('wd_x_abc', { additionalDirs: ['/a'] });
    await createApi().updateWorkspace('wd_x_abc', { name: 'Renamed' });

    const bodies = vi.mocked(fetch).mock.calls.map(
      (call) => JSON.parse((call[1] as RequestInit).body as string) as unknown,
    );
    expect(bodies).toEqual([{ additional_dirs: ['/a'] }, { name: 'Renamed' }]);
  });

  it('posts roots/show_hidden for suggestFilesAtRoots and forwards the abort signal', async () => {
    vi.mocked(fetch).mockResolvedValue(
      envelope({ items: [{ path: 'src/a.ts', name: 'a.ts', kind: 'file', score: 1, match_positions: [1] }], truncated: false }),
    );
    const controller = new AbortController();

    const result = await createApi().suggestFilesAtRoots(['/repo'], {
      query: 'a',
      limit: 5,
      showHidden: true,
    }, { signal: controller.signal });

    const [url, init] = vi.mocked(fetch).mock.calls[0] as [string, RequestInit];
    expect(url).toBe('http://daemon.test/api/v1/fs:suggest');
    expect(JSON.parse(init.body as string)).toEqual({
      roots: ['/repo'],
      query: 'a',
      limit: 5,
      show_hidden: true,
    });
    expect(init.signal).toBeDefined();
    expect(result.items[0]).toMatchObject({ path: 'src/a.ts', matchPositions: [1] });
  });

  it('creates a directory over /fs:mkdir', async () => {
    vi.mocked(fetch).mockResolvedValue(envelope({ path: '/repo/new' }));

    await expect(createApi().mkdirFs('/repo/new')).resolves.toEqual({ path: '/repo/new' });

    const [url, init] = vi.mocked(fetch).mock.calls[0] as [string, RequestInit];
    expect(url).toBe('http://daemon.test/api/v1/fs:mkdir');
    expect(JSON.parse(init.body as string)).toEqual({ path: '/repo/new' });
  });

  it('reads workspace file bytes as a Blob through fs:content', async () => {
    vi.mocked(fetch).mockResolvedValue(
      new Response(new Uint8Array([1, 2, 3]), {
        status: 200,
        headers: { 'content-type': 'image/png' },
      }),
    );

    const blob = await createApi().readWorkspaceFileBlob('/repo/a.png');

    const [url] = vi.mocked(fetch).mock.calls[0] as [string];
    expect(url).toBe('http://daemon.test/api/v1/fs:content?path=%2Frepo%2Fa.png');
    expect(blob.size).toBe(3);
  });

  it('gets project config dirs with the root query', async () => {
    vi.mocked(fetch).mockResolvedValue(envelope({ additional_dirs: ['/repo/extra'] }));

    await expect(createApi().getWorkspaceProjectConfigDirs('/repo')).resolves.toEqual([
      '/repo/extra',
    ]);

    const [url] = vi.mocked(fetch).mock.calls[0] as [string];
    expect(url).toBe(
      'http://daemon.test/api/v1/workspaces/project-config-dirs?root=%2Frepo',
    );
  });

  it('passes stopRunningProcesses through the capability install body', async () => {
    vi.mocked(fetch).mockResolvedValue(
      envelope({
        id: 'omnicode-cu',
        displayName: 'CU',
        description: 'd',
        supported: true,
        state: 'partial',
        steps: [],
        install: { running: true, confirmationRequired: 'stop-processes' },
      }),
    );

    const status = await createApi().installCapability('omnicode-cu', {
      stopRunningProcesses: true,
    });

    const [url, init] = vi.mocked(fetch).mock.calls[0] as [string, RequestInit];
    expect(url).toBe('http://daemon.test/api/v1/capabilities/omnicode-cu:install');
    expect(JSON.parse(init.body as string)).toEqual({ stop_running_processes: true });
    expect(status.install.confirmationRequired).toBe('stop-processes');
  });

  it('resolves a marketplace plugin install to its catalog source', async () => {
    vi.mocked(fetch)
      .mockResolvedValueOnce(
        envelope({
          entries: [
            {
              id: 'plug-1',
              tier: 'official',
              displayName: 'Plug',
              source: 'https://cdn.test/plug.zip',
            },
          ],
        }),
      )
      .mockResolvedValueOnce(
        envelope({
          id: 'plug-1',
          displayName: 'Plug',
          enabled: true,
          state: 'ok',
          skillCount: 0,
          mcpServerCount: 0,
          enabledMcpServerCount: 0,
          hookCount: 0,
          commandCount: 0,
          hasErrors: false,
          source: 'zip-url',
        }),
      );

    const plugin = await createApi().installPlugin({ marketplaceId: 'plug-1' });

    expect(vi.mocked(fetch)).toHaveBeenCalledTimes(2);
    const [installUrl, installInit] = vi.mocked(fetch).mock.calls[1] as [string, RequestInit];
    expect(installUrl).toBe('http://daemon.test/api/v1/plugins');
    expect(JSON.parse(installInit.body as string)).toEqual({
      source: 'https://cdn.test/plug.zip',
    });
    expect(plugin.id).toBe('plug-1');
  });

  it('carries a text part through skill activation attachments', async () => {
    vi.mocked(fetch).mockResolvedValue(envelope({ activated: true, skill_name: 'skill' }));

    await createApi().activateSkill('sess/1', 'skill', undefined, [
      { type: 'text', text: 'inline context' },
    ]);

    const [url, init] = vi.mocked(fetch).mock.calls[0] as [string, RequestInit];
    expect(url).toBe('http://daemon.test/api/v1/sessions/sess%2F1/skills/skill:activate');
    expect(JSON.parse(init.body as string)).toEqual({
      attachments: [{ type: 'text', text: 'inline context' }],
    });
  });
});

describe('DaemonOmnicodeWebApi.connectEvents contract additions', () => {
  let connection: OmnicodeEventConnection | undefined;

  beforeEach(() => {
    FakeWebSocket.instances = [];
    vi.stubGlobal('WebSocket', FakeWebSocket as unknown as typeof WebSocket);
    // Fresh Response per call — the same body cannot be consumed twice.
    vi.stubGlobal(
      'fetch',
      vi.fn().mockImplementation(() => Promise.resolve(envelope({ ok: true }))),
    );
  });

  afterEach(() => {
    connection?.close();
    connection = undefined;
    vi.unstubAllGlobals();
  });

  it('exposes conversation/task-output no-ops without emitting frames', () => {
    connection = createApi().connectEvents({
      onEvent() {},
      onResync() {},
      onError() {},
      onConnectionChange() {},
    });

    expect(() => connection?.subscribeConversation('s1', 'main')).not.toThrow();
    expect(() => connection?.unsubscribeConversation('s1', ['main'])).not.toThrow();
    expect(() => connection?.watchTaskOutput('s1', 'main', 't1')).not.toThrow();
    expect(() => connection?.unwatchTaskOutput('s1', 'main', 't1')).not.toThrow();
  });

  it('routes stopTask/backgroundTask over the REST task actions', async () => {
    connection = createApi().connectEvents({
      onEvent() {},
      onResync() {},
      onError() {},
      onConnectionChange() {},
    });

    await expect(connection.stopTask('s/1', 'main', 't/1')).resolves.toEqual({ code: 0 });
    await expect(connection.backgroundTask('s/1', 'main', 't/1')).resolves.toEqual({ code: 0 });

    const urls = vi
      .mocked(fetch)
      .mock.calls.map((call) => (call[0] as string));
    expect(urls).toEqual([
      'http://daemon.test/api/v1/sessions/s%2F1/tasks/t%2F1:cancel',
      'http://daemon.test/api/v1/sessions/s%2F1/tasks/t%2F1:detach',
    ]);
  });
});
