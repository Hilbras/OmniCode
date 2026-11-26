import type { WebSocket } from 'ws';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  Error2,
  ErrorCodes,
  ISessionManager,
  ISessionTerminalService,
} from '@hilbras/omnicode-core';

import type { IConnectionRegistry } from '../src/transport/ws/connectionRegistry';
import type { SessionEventBroadcaster } from '../src/transport/ws/v1/sessionEventBroadcaster';
import {
  type WsConnectionV1Options,
  WsConnectionV1,
  coalesceFrames,
} from '../src/transport/ws/v1/wsConnectionV1';
import { ErrorCode } from '../src/protocol/error-codes';

class FakeSocket {
  readonly OPEN = 1;
  readonly CLOSED = 3;
  readyState = 1;
  bufferedAmount = 0;
  sent: string[] = [];
  closeCalls: Array<{ code?: number; reason?: string }> = [];
  private readonly handlers = new Map<string, Array<(...a: unknown[]) => void>>();

  on(event: string, cb: (...a: unknown[]) => void): this {
    const list = this.handlers.get(event) ?? [];
    list.push(cb);
    this.handlers.set(event, list);
    return this;
  }

  send(data: string): void {
    this.sent.push(data);
  }

  close(code?: number, reason?: string): void {
    this.closeCalls.push({ code, reason });
    this.readyState = this.CLOSED;
    this.emit('close');
  }

  terminate(): void {
    this.readyState = this.CLOSED;
    this.emit('close');
  }

  emit(event: string, ...a: unknown[]): void {
    for (const cb of this.handlers.get(event) ?? []) cb(...a);
  }

  frames(): unknown[] {
    return this.sent.map((s) => JSON.parse(s));
  }
}

function makeBroadcaster(): SessionEventBroadcaster {
  return {
    subscribe: async () => true,
    unsubscribe: () => {},
    addGlobalTarget: () => {},
    removeGlobalTarget: () => {},
    getCursor: async () => ({ seq: 0, epoch: '' }),
    getBufferedSince: async () => ({
      events: [],
      resyncRequired: false,
      currentSeq: 0,
      epoch: '',
    }),
  } as unknown as SessionEventBroadcaster;
}

function makeRegistry(): IConnectionRegistry {
  return {
    add: () => {},
    remove: () => {},
    get: () => undefined,
    values: () => [],
    closeAll: () => {},
    size: () => 0,
  };
}

function makeConn(socket: FakeSocket, opts: Partial<WsConnectionV1Options> = {}): WsConnectionV1 {
  return new WsConnectionV1({
    socket: socket as unknown as WebSocket,
    core: {} as WsConnectionV1Options['core'],
    broadcaster: makeBroadcaster(),
    connectionRegistry: makeRegistry(),
    remoteAddress: null,
    userAgent: null,
    ...opts,
  });
}

function delta(
  sessionId: string,
  agentId: string,
  turnId: number,
  text: string,
  offset: number,
  type: 'assistant.delta' | 'thinking.delta' = 'assistant.delta',
) {
  return {
    type,
    seq: 1,
    volatile: true as const,
    offset,
    session_id: sessionId,
    timestamp: '2026-01-01T00:00:00.000Z',
    payload: { type, agentId, sessionId, turnId, delta: text },
  };
}

function durable(type: string, sessionId: string, seq: number) {
  return {
    type,
    seq,
    session_id: sessionId,
    timestamp: '2026-01-01T00:00:00.000Z',
    payload: { type, agentId: 'main', sessionId },
  };
}

describe('coalesceFrames', () => {
  it('merges adjacent compatible assistant deltas', () => {
    const out = coalesceFrames([
      delta('s1', 'main', 1, 'Hello', 0),
      delta('s1', 'main', 1, ' ', 5),
      delta('s1', 'main', 1, 'world', 6),
    ]);
    expect(out).toHaveLength(1);
    const f = out[0] as { offset: number; volatile: boolean; seq: number; payload: { delta: string } };
    expect(f.payload.delta).toBe('Hello world');
    expect(f.offset).toBe(0);
    expect(f.volatile).toBe(true);
    expect(f.seq).toBe(1);
  });

  it('does not merge across a durable frame', () => {
    const out = coalesceFrames([
      delta('s1', 'main', 1, 'a', 0),
      durable('turn.ended', 's1', 2),
      delta('s1', 'main', 1, 'b', 1),
    ]);
    expect(out).toHaveLength(3);
    expect((out[0] as { payload: { delta: string } }).payload.delta).toBe('a');
    expect((out[1] as { type: string }).type).toBe('turn.ended');
    expect((out[2] as { payload: { delta: string } }).payload.delta).toBe('b');
  });

  it('does not merge different delta types', () => {
    const out = coalesceFrames([
      delta('s1', 'main', 1, 'hi', 0, 'assistant.delta'),
      delta('s1', 'main', 1, 'think', 0, 'thinking.delta'),
    ]);
    expect(out).toHaveLength(2);
  });

  it('does not merge deltas from different sessions / agents / turns', () => {
    expect(
      coalesceFrames([delta('s1', 'main', 1, 'a', 0), delta('s2', 'main', 1, 'b', 0)]),
    ).toHaveLength(2);
    expect(
      coalesceFrames([delta('s1', 'main', 1, 'a', 0), delta('s1', 'sub', 1, 'b', 0)]),
    ).toHaveLength(2);
    expect(
      coalesceFrames([delta('s1', 'main', 1, 'a', 0), delta('s1', 'main', 2, 'b', 0)]),
    ).toHaveLength(2);
  });

  it('leaves non-volatile and non-text frames untouched', () => {
    const toolCallDelta = {
      type: 'tool.call.delta',
      seq: 1,
      volatile: true as const,
      session_id: 's1',
      timestamp: '2026-01-01T00:00:00.000Z',
      payload: { type: 'tool.call.delta', agentId: 'main', turnId: 1, args: { x: 1 } },
    };
    expect(coalesceFrames([toolCallDelta, toolCallDelta])).toHaveLength(2);
  });

  it('does not mutate the input frames', () => {
    const a = delta('s1', 'main', 1, 'a', 0);
    const b = delta('s1', 'main', 1, 'b', 1);
    const out = coalesceFrames([a, b]);
    expect(out).toHaveLength(1);
    expect(a.payload.delta).toBe('a');
    expect(b.payload.delta).toBe('b');
  });

  it('handles empty and single-element input', () => {
    expect(coalesceFrames([])).toEqual([]);
    const only = delta('s1', 'main', 1, 'x', 0);
    const out = coalesceFrames([only]);
    expect(out).toHaveLength(1);
    expect(out[0]).toBe(only);
  });
});

describe('WsConnectionV1 transcript subscriptions (subscribe_v2)', () => {
  interface SubscribeCall {
    sessionId: string;
    filter: unknown;
    grades: unknown;
    opts?: { deferTranscriptReset?: boolean; transcriptSince?: Record<string, number> };
  }

  function makeCapturingBroadcaster(): {
    broadcaster: SessionEventBroadcaster;
    calls: SubscribeCall[];
    detaches: { sessionId: string; agentIds?: readonly string[] }[];
  } {
    const calls: SubscribeCall[] = [];
    const detaches: { sessionId: string; agentIds?: readonly string[] }[] = [];
    const broadcaster = {
      subscribe: async (
        sessionId: string,
        _target: unknown,
        filter: unknown,
        grades: unknown,
        opts?: { deferTranscriptReset?: boolean; transcriptSince?: Record<string, number> },
      ) => {
        calls.push({ sessionId, filter, grades, opts });
        return true;
      },
      unsubscribe: () => {},
      unsubscribeTranscript: (sessionId: string, _target: unknown, agentIds?: readonly string[]) => {
        detaches.push({ sessionId, agentIds });
      },
      addGlobalTarget: () => {},
      removeGlobalTarget: () => {},
      getCursor: async () => ({ seq: 0, epoch: '' }),
      getBufferedSince: async () => ({
        events: [],
        resyncRequired: false,
        currentSeq: 0,
        epoch: '',
      }),
    } as unknown as SessionEventBroadcaster;
    return { broadcaster, calls, detaches };
  }

  function controlFrame(type: string, payload: Record<string, unknown>): string {
    return JSON.stringify({ type, id: 'req-1', payload });
  }

  it('forwards subscribe_v2 grades and transcript_since to the broadcaster and stores them per session', async () => {
    const socket = new FakeSocket();
    const { broadcaster, calls } = makeCapturingBroadcaster();
    const conn = makeConn(socket, { broadcaster });

    socket.emit(
      'message',
      controlFrame('subscribe_v2', {
        session_id: 's1',
        transcript: { '*': 'delta' },
        transcript_since: { main: 7, '*': 3 },
      }),
    );
    await vi.waitFor(() => expect(calls).toHaveLength(1));

    expect(calls[0]).toMatchObject({
      sessionId: 's1',
      grades: { '*': 'delta' },
      opts: { transcriptSince: { main: 7, '*': 3 } },
    });
    expect(conn.subscriptions.get('s1')).toEqual({
      agentFilter: undefined,
      transcriptGrades: { '*': 'delta' },
    });
    await vi.waitFor(() =>
      expect(socket.sent.some((f) => JSON.parse(f).type === 'ack')).toBe(true),
    );
    const ack = socket.sent.map((f) => JSON.parse(f)).find((f) => f.type === 'ack');
    expect(ack).toMatchObject({ code: 0, payload: { accepted: ['s1'], not_found: [] } });
    conn.close();
  });

  it('ignores legacy transcript fields on client_hello and subscribe', async () => {
    const socket = new FakeSocket();
    const { broadcaster, calls } = makeCapturingBroadcaster();
    const conn = makeConn(socket, { broadcaster });

    socket.emit(
      'message',
      controlFrame('client_hello', {
        client_id: 'c1',
        subscriptions: ['s1'],
        transcript: { s1: { '*': 'delta' } },
        transcript_since: { s1: { main: 7 } },
      }),
    );
    await vi.waitFor(() => expect(calls).toHaveLength(1));
    expect(calls[0]).toMatchObject({ sessionId: 's1', grades: undefined });
    expect(calls[0]!.opts?.transcriptSince).toBeUndefined();
    expect(conn.subscriptions.get('s1')).toEqual({
      agentFilter: undefined,
      transcriptGrades: undefined,
    });

    socket.emit(
      'message',
      controlFrame('subscribe', {
        session_ids: ['s2'],
        transcript: { s2: { '*': 'delta' } },
      }),
    );
    await vi.waitFor(() => expect(calls).toHaveLength(2));
    expect(calls[1]).toMatchObject({ sessionId: 's2', grades: undefined });
    expect(conn.subscriptions.get('s2')).toEqual({
      agentFilter: undefined,
      transcriptGrades: undefined,
    });
    conn.close();
  });

  it('acks an invalid subscribe_v2 payload with an error and does not attach', async () => {
    const socket = new FakeSocket();
    const { broadcaster, calls } = makeCapturingBroadcaster();
    const conn = makeConn(socket, { broadcaster });

    socket.emit(
      'message',
      controlFrame('subscribe_v2', {
        session_id: 's1',
        transcript: { main: 'everything' },
      }),
    );
    await vi.waitFor(() =>
      expect(socket.sent.some((f) => JSON.parse(f).type === 'ack')).toBe(true),
    );

    expect(calls).toHaveLength(0);
    expect(conn.subscriptions.size).toBe(0);
    const ack = socket.sent.map((f) => JSON.parse(f)).find((f) => f.type === 'ack');
    expect(ack.code).toBe(1);
    conn.close();
  });

  it('preserves the existing agent filter when subscribe_v2 updates the grades', async () => {
    const socket = new FakeSocket();
    const { broadcaster, calls } = makeCapturingBroadcaster();
    const conn = makeConn(socket, { broadcaster });

    socket.emit(
      'message',
      controlFrame('subscribe', { session_ids: ['s1'], agent_filter: { s1: ['main'] } }),
    );
    await vi.waitFor(() => expect(calls).toHaveLength(1));

    socket.emit(
      'message',
      controlFrame('subscribe_v2', { session_id: 's1', transcript: { main: 'block' } }),
    );
    await vi.waitFor(() => expect(calls).toHaveLength(2));

    expect(calls[1]).toMatchObject({ sessionId: 's1', grades: { main: 'block' } });
    expect(calls[1]!.filter).toEqual(new Set(['main']));
    expect(conn.subscriptions.get('s1')).toEqual({
      agentFilter: new Set(['main']),
      transcriptGrades: { main: 'block' },
    });
    conn.close();
  });

  it('keeps subscribe_v2 grades across a plain re-subscribe and filters the cursor replay through them', async () => {
    const socket = new FakeSocket();
    const backlog = [
      durable('turn.started', 's1', 3),
      durable('assistant.delta', 's1', 4),
      durable('event.session.work_changed', 's1', 5),
    ];
    const PROJECTED = new Set(['turn.started', 'assistant.delta']);
    let seenGrades: unknown;
    const broadcaster = {
      subscribe: async (
        _sid: string,
        target: { send: (e: unknown) => void },
        _filter: unknown,
        _grades: unknown,
        opts?: { deferTranscriptReset?: boolean },
      ) => {
        if (opts?.deferTranscriptReset !== true) {
          target.send({ type: 'transcript.reset', seq: 10, session_id: 's1', payload: {} });
        }
        return true;
      },
      flushTranscriptSeed: async (_sid: string, target: { send: (e: unknown) => void }) => {
        target.send({ type: 'transcript.reset', seq: 10, session_id: 's1', payload: {} });
      },
      unsubscribe: () => {},
      addGlobalTarget: () => {},
      removeGlobalTarget: () => {},
      getCursor: async () => ({ seq: 10, epoch: 'e1' }),
      getBufferedSince: async (_sid: string, _cursor: unknown, _filter: unknown, grades: unknown) => {
        seenGrades = grades;
        return {
          events: backlog
            .filter((envelope) => grades === undefined || !PROJECTED.has(envelope.type))
            .map((envelope) => ({ seq: envelope.seq, envelope })),
          resyncRequired: false,
          currentSeq: 10,
          epoch: 'e1',
        };
      },
    } as unknown as SessionEventBroadcaster;
    const conn = makeConn(socket, { broadcaster, flushIntervalMs: 1 });

    socket.emit(
      'message',
      controlFrame('subscribe_v2', { session_id: 's1', transcript: { '*': 'delta' } }),
    );
    await vi.waitFor(() => {
      const types = socket.frames().map((f) => (f as { type: string }).type);
      expect(types).toContain('transcript.reset');
    });
    expect(conn.subscriptions.get('s1')?.transcriptGrades).toEqual({ '*': 'delta' });

    socket.emit(
      'message',
      controlFrame('subscribe', {
        session_ids: ['s1'],
        cursors: { s1: { seq: 2, epoch: 'e1' } },
      }),
    );
    await vi.waitFor(() => expect(seenGrades).toEqual({ '*': 'delta' }));
    expect(conn.subscriptions.get('s1')?.transcriptGrades).toEqual({ '*': 'delta' });

    const types = socket.frames().map((f) => (f as { type: string }).type);
    expect(types).not.toContain('turn.started');
    expect(types).not.toContain('assistant.delta');
    expect(
      types.slice(types.indexOf('event.session.work_changed'), types.lastIndexOf('transcript.reset') + 1),
    ).toEqual(['event.session.work_changed', 'transcript.reset']);
    conn.close();
  });

  it('reports an unknown session in the subscribe_v2 ack not_found list', async () => {
    const socket = new FakeSocket();
    const { broadcaster } = makeCapturingBroadcaster();
    broadcaster.subscribe = async () => false;
    const conn = makeConn(socket, { broadcaster });

    socket.emit(
      'message',
      controlFrame('subscribe_v2', { session_id: 'gone', transcript: { '*': 'delta' } }),
    );
    await vi.waitFor(() =>
      expect(socket.sent.some((f) => JSON.parse(f).type === 'ack')).toBe(true),
    );

    const ack = socket.sent.map((f) => JSON.parse(f)).find((f) => f.type === 'ack');
    expect(ack).toMatchObject({ code: 0, payload: { accepted: [], not_found: ['gone'] } });
    expect(conn.subscriptions.size).toBe(0);
    conn.close();
  });

  it('unsubscribe_v2 detaches listed agents with an explicit off, keeping the filter and other grades', async () => {
    const socket = new FakeSocket();
    const { broadcaster, calls, detaches } = makeCapturingBroadcaster();
    const conn = makeConn(socket, { broadcaster });

    socket.emit(
      'message',
      controlFrame('subscribe', { session_ids: ['s1'], agent_filter: { s1: ['main'] } }),
    );
    await vi.waitFor(() => expect(calls).toHaveLength(1));
    socket.emit(
      'message',
      controlFrame('subscribe_v2', { session_id: 's1', transcript: { '*': 'delta' } }),
    );
    await vi.waitFor(() =>
      expect(conn.subscriptions.get('s1')?.transcriptGrades).toEqual({ '*': 'delta' }),
    );

    socket.emit(
      'message',
      controlFrame('unsubscribe_v2', { session_id: 's1', agent_ids: ['main'] }),
    );
    await vi.waitFor(() => expect(detaches).toHaveLength(1));

    expect(detaches[0]).toEqual({ sessionId: 's1', agentIds: ['main'] });
    expect(conn.subscriptions.get('s1')).toEqual({
      agentFilter: new Set(['main']),
      transcriptGrades: { '*': 'delta', main: 'off' },
    });
    const ack = socket.sent.map((f) => JSON.parse(f)).findLast((f) => f.type === 'ack');
    expect(ack).toMatchObject({ code: 0, payload: { accepted: ['s1'], not_found: [] } });
    conn.close();
  });

  it('unsubscribe_v2 without agent_ids detaches the whole transcript stream', async () => {
    const socket = new FakeSocket();
    const { broadcaster, detaches } = makeCapturingBroadcaster();
    const conn = makeConn(socket, { broadcaster });

    socket.emit(
      'message',
      controlFrame('subscribe_v2', { session_id: 's1', transcript: { '*': 'delta' } }),
    );
    await vi.waitFor(() =>
      expect(conn.subscriptions.get('s1')?.transcriptGrades).toEqual({ '*': 'delta' }),
    );

    socket.emit('message', controlFrame('unsubscribe_v2', { session_id: 's1' }));
    await vi.waitFor(() => expect(detaches).toHaveLength(1));

    expect(detaches[0]).toEqual({ sessionId: 's1', agentIds: undefined });
    expect(conn.subscriptions.get('s1')).toEqual({
      agentFilter: undefined,
      transcriptGrades: undefined,
    });
    conn.close();
  });

  it('unsubscribe_v2 is idempotent for an unsubscribed session and never touches the broadcaster', async () => {
    const socket = new FakeSocket();
    const { broadcaster, calls, detaches } = makeCapturingBroadcaster();
    const conn = makeConn(socket, { broadcaster });

    socket.emit('message', controlFrame('unsubscribe_v2', { session_id: 's1' }));
    await vi.waitFor(() =>
      expect(socket.sent.some((f) => JSON.parse(f).type === 'ack')).toBe(true),
    );

    expect(calls).toHaveLength(0);
    expect(detaches).toHaveLength(0);
    const ack = socket.sent.map((f) => JSON.parse(f)).find((f) => f.type === 'ack');
    expect(ack).toMatchObject({ code: 0, payload: { accepted: ['s1'] } });
    conn.close();
  });

  it('acks an invalid unsubscribe_v2 payload with an error', async () => {
    const socket = new FakeSocket();
    const { broadcaster, detaches } = makeCapturingBroadcaster();
    const conn = makeConn(socket, { broadcaster });

    socket.emit('message', controlFrame('unsubscribe_v2', { agent_ids: ['main'] }));
    socket.emit(
      'message',
      controlFrame('unsubscribe_v2', { session_id: 's1', agent_ids: [] }),
    );
    await vi.waitFor(() =>
      expect(socket.sent.filter((f) => JSON.parse(f).type === 'ack')).toHaveLength(2),
    );

    expect(detaches).toHaveLength(0);
    const acks = socket.sent.map((f) => JSON.parse(f)).filter((f) => f.type === 'ack');
    expect(acks.every((a) => a.code === 1)).toBe(true);
    conn.close();
  });

  it('serializes back-to-back control frames: subscribe then subscribe_v2 lands filter and grades', async () => {
    const socket = new FakeSocket();
    const { broadcaster, calls } = makeCapturingBroadcaster();
    const conn = makeConn(socket, { broadcaster });

    socket.emit(
      'message',
      controlFrame('subscribe', { session_ids: ['s1'], agent_filter: { s1: ['main'] } }),
    );
    socket.emit(
      'message',
      controlFrame('subscribe_v2', { session_id: 's1', transcript: { '*': 'delta' } }),
    );
    await vi.waitFor(() => expect(calls).toHaveLength(2));

    expect(conn.subscriptions.get('s1')).toEqual({
      agentFilter: new Set(['main']),
      transcriptGrades: { '*': 'delta' },
    });
    conn.close();
  });

  it('re-subscribes an agent at full grade after it was detached', async () => {
    const socket = new FakeSocket();
    const { broadcaster, calls } = makeCapturingBroadcaster();
    const conn = makeConn(socket, { broadcaster });

    socket.emit(
      'message',
      controlFrame('subscribe_v2', { session_id: 's1', transcript: { '*': 'delta' } }),
    );
    socket.emit('message', controlFrame('unsubscribe_v2', { session_id: 's1' }));
    await vi.waitFor(() =>
      expect(conn.subscriptions.get('s1')?.transcriptGrades).toBeUndefined(),
    );

    socket.emit(
      'message',
      controlFrame('subscribe_v2', { session_id: 's1', transcript: { main: 'turn' } }),
    );
    await vi.waitFor(() => expect(calls).toHaveLength(2));

    expect(calls[1]).toMatchObject({ sessionId: 's1', grades: { main: 'turn' } });
    expect(conn.subscriptions.get('s1')?.transcriptGrades).toEqual({ main: 'turn' });
    conn.close();
  });
});

describe('WsConnectionV1 outbound buffer', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('sends server_hello immediately', () => {
    const socket = new FakeSocket();
    const conn = makeConn(socket, { flushIntervalMs: 16 });
    expect(socket.frames().map((f) => (f as { type: string }).type)).toEqual(['server_hello']);
    conn.close();
  });

  it('buffers subscribe_v2 transcript frames without merging them', async () => {
    const socket = new FakeSocket();
    const conn = makeConn(socket, { flushIntervalMs: 16 });
    socket.sent = [];

    conn.send(durable('transcript.reset', 's1', 7));
    conn.send(durable('transcript.ops', 's1', 8));
    expect(socket.sent).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(15);
    expect(socket.sent).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(1);

    const frames = socket.frames() as Array<{ type: string; seq: number }>;
    expect(frames.map((frame) => frame.type)).toEqual(['transcript.reset', 'transcript.ops']);
    expect(frames.map((frame) => frame.seq)).toEqual([7, 8]);
    conn.close();
  });

  it('coalesces adjacent subscribed deltas into one socket.send', async () => {
    const socket = new FakeSocket();
    const conn = makeConn(socket, { flushIntervalMs: 16 });
    socket.sent = [];

    conn.send(delta('s1', 'main', 1, 'Hello', 0));
    conn.send(delta('s1', 'main', 1, ' ', 5));
    conn.send(delta('s1', 'main', 1, 'world', 6));
    expect(socket.sent).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(16);

    const frames = socket.frames();
    expect(frames).toHaveLength(1);
    const f = frames[0] as { type: string; offset: number; payload: { delta: string } };
    expect(f.type).toBe('assistant.delta');
    expect(f.offset).toBe(0);
    expect(f.payload.delta).toBe('Hello world');
    conn.close();
  });

  it('sends public events immediately and preserves FIFO with subscribed events', async () => {
    const socket = new FakeSocket();
    const conn = makeConn(socket, { flushIntervalMs: 16 });
    socket.sent = [];

    conn.send(delta('s1', 'main', 1, 'before', 0));
    expect(socket.sent).toHaveLength(0);
    conn.send(durable('event.session.work_changed', 's1', 2), 'immediate');

    expect(socket.frames().map((f) => (f as { type: string }).type)).toEqual([
      'assistant.delta',
      'event.session.work_changed',
    ]);
    await vi.advanceTimersByTimeAsync(16);
    expect(socket.sent).toHaveLength(2);
    conn.close();
  });

  it('flushes immediately once the subscribed batch reaches maxBatchSize', () => {
    const socket = new FakeSocket();
    const conn = makeConn(socket, { flushIntervalMs: 1000, maxBatchSize: 3 });
    socket.sent = [];

    conn.send(delta('s1', 'main', 1, 'a', 0));
    conn.send(delta('s1', 'main', 1, 'b', 1));
    conn.send(delta('s1', 'main', 1, 'c', 2));

    const frames = socket.frames();
    expect(frames).toHaveLength(1);
    expect((frames[0] as { payload: { delta: string } }).payload.delta).toBe('abc');
    conn.close();
  });

  it('defers flushing while the peer is above the watermark, then coalesces on drain', async () => {
    const socket = new FakeSocket();
    const conn = makeConn(socket, {
      flushIntervalMs: 16,
      highWaterMarkBytes: 100,
    });
    socket.sent = [];

    socket.bufferedAmount = 200;
    conn.send(delta('s1', 'main', 1, 'Hello', 0));
    await vi.advanceTimersByTimeAsync(16);
    expect(socket.sent).toHaveLength(0);

    conn.send(delta('s1', 'main', 1, ' world', 5));
    await vi.advanceTimersByTimeAsync(5);
    expect(socket.sent).toHaveLength(0);

    socket.bufferedAmount = 0;
    await vi.advanceTimersByTimeAsync(5);
    const frames = socket.frames();
    expect(frames).toHaveLength(1);
    expect((frames[0] as { payload: { delta: string } }).payload.delta).toBe('Hello world');
    conn.close();
  });

  it('force-flushes buffered subscription frames on close', () => {
    const socket = new FakeSocket();
    const conn = makeConn(socket, { flushIntervalMs: 1000 });
    socket.sent = [];

    conn.send(delta('s1', 'main', 1, 'tail', 0));
    expect(socket.sent).toHaveLength(0);

    conn.close();
    const frames = socket.frames();
    expect(frames).toHaveLength(1);
    expect((frames[0] as { payload: { delta: string } }).payload.delta).toBe('tail');
  });

  it('drops buffered frames when the socket is already closed at flush time', async () => {
    const socket = new FakeSocket();
    const conn = makeConn(socket, { flushIntervalMs: 16 });
    socket.sent = [];

    socket.readyState = socket.CLOSED;
    conn.send(delta('s1', 'main', 1, 'lost', 0));
    await vi.advanceTimersByTimeAsync(16);
    expect(socket.sent).toHaveLength(0);
  });
});

describe('WsConnectionV1 heartbeat', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  function sentTypes(socket: FakeSocket): string[] {
    return socket.frames().map((f) => (f as { type: string }).type);
  }

  function sentPings(socket: FakeSocket): Array<{ type: string; payload: { nonce: string } }> {
    return socket.frames() as Array<{ type: string; payload: { nonce: string } }>;
  }

  it('advertises the heartbeat interval in server_hello', () => {
    const socket = new FakeSocket();
    const conn = makeConn(socket, { heartbeatIntervalMs: 10 });
    const hello = socket.frames()[0] as { type: string; payload: { heartbeat_ms?: number } };
    expect(hello.type).toBe('server_hello');
    expect(hello.payload.heartbeat_ms).toBe(10);
    conn.close();
  });

  it('defaults to a 10s heartbeat interval', () => {
    const socket = new FakeSocket();
    const conn = makeConn(socket);
    const hello = socket.frames()[0] as { payload: { heartbeat_ms?: number } };
    expect(hello.payload.heartbeat_ms).toBe(10_000);
    conn.close();
  });

  it('sends a ping every interval while the peer keeps answering', () => {
    const socket = new FakeSocket();
    const conn = makeConn(socket, { heartbeatIntervalMs: 10 });
    socket.sent = [];

    for (let i = 0; i < 3; i++) {
      vi.advanceTimersByTime(10);
      expect(sentTypes(socket)).toHaveLength(i + 1);
      socket.emit('message', JSON.stringify({ type: 'pong', payload: { nonce: 'n' } }));
    }

    const pings = sentPings(socket);
    expect(pings.every((f) => f.type === 'ping')).toBe(true);
    expect(typeof pings[0]!.payload.nonce).toBe('string');
    expect(new Set(pings.map((f) => f.payload.nonce)).size).toBe(3);
    expect(socket.closeCalls).toHaveLength(0);
    conn.close();
  });

  it('reaps the connection after two silent cycles', () => {
    const socket = new FakeSocket();
    const conn = makeConn(socket, { heartbeatIntervalMs: 10 });
    socket.sent = [];

    vi.advanceTimersByTime(10);
    expect(sentTypes(socket)).toEqual(['ping']);
    expect(socket.closeCalls).toHaveLength(0);

    vi.advanceTimersByTime(10);
    expect(socket.closeCalls).toEqual([{ code: 1001, reason: 'heartbeat timeout' }]);
    expect(sentTypes(socket)).toEqual(['ping']);

    vi.advanceTimersByTime(100);
    expect(sentTypes(socket)).toEqual(['ping']);
    expect(socket.closeCalls).toHaveLength(1);
  });

  it('treats any inbound frame — not just pong — as proof of life', () => {
    const socket = new FakeSocket();
    const conn = makeConn(socket, { heartbeatIntervalMs: 10 });
    socket.sent = [];

    vi.advanceTimersByTime(15);
    socket.emit('message', JSON.stringify({ type: 'some_future_frame', payload: {} }));

    vi.advanceTimersByTime(20);
    expect(sentTypes(socket)).toEqual(['ping', 'ping', 'ping']);
    expect(socket.closeCalls).toHaveLength(0);

    vi.advanceTimersByTime(5);
    expect(socket.closeCalls).toEqual([{ code: 1001, reason: 'heartbeat timeout' }]);
  });

  it('stops heartbeating once the socket closes on its own', () => {
    const socket = new FakeSocket();
    makeConn(socket, { heartbeatIntervalMs: 10 });
    socket.sent = [];

    vi.advanceTimersByTime(10);
    expect(sentTypes(socket)).toEqual(['ping']);

    socket.terminate();
    vi.advanceTimersByTime(100);
    expect(sentTypes(socket)).toEqual(['ping']);
    expect(socket.closeCalls).toHaveLength(0);
  });
});

describe('WsConnectionV1 global target registration', () => {
  function makeGlobalTargetBroadcaster() {
    const added: unknown[] = [];
    const removed: unknown[] = [];
    const diOptIns: unknown[] = [];
    const broadcaster = {
      subscribe: async () => true,
      unsubscribe: () => {},
      addGlobalTarget: (target: unknown) => added.push(target),
      removeGlobalTarget: (target: unknown) => removed.push(target),
      addDiEventTarget: (target: unknown) => diOptIns.push(target),
      getCursor: async () => ({ seq: 0, epoch: '' }),
      getBufferedSince: async () => ({
        events: [],
        resyncRequired: false,
        currentSeq: 0,
        epoch: '',
      }),
    } as unknown as SessionEventBroadcaster;
    return { broadcaster, added, removed, diOptIns };
  }

  it('registers the connection as a global target on construction and unregisters on close', () => {
    const socket = new FakeSocket();
    const { broadcaster, added, removed } = makeGlobalTargetBroadcaster();
    const conn = makeConn(socket, { broadcaster });

    expect(added).toEqual([conn]);
    expect(removed).toEqual([]);

    conn.close();
    expect(removed).toEqual([conn]);
  });

  it('unregisters when the socket closes on its own', () => {
    const socket = new FakeSocket();
    const { broadcaster, added, removed } = makeGlobalTargetBroadcaster();
    const conn = makeConn(socket, { broadcaster });
    expect(added).toEqual([conn]);

    socket.emit('close');
    expect(removed).toEqual([conn]);
  });

  it('opts only omnicode-inspect connections into the event.di.* debug feed on client_hello', async () => {
    const socket = new FakeSocket();
    const { broadcaster, diOptIns } = makeGlobalTargetBroadcaster();
    const conn = makeConn(socket, { broadcaster });

    socket.emit(
      'message',
      JSON.stringify({ type: 'client_hello', id: 'h1', payload: { client_id: 'omnicode-web' } }),
    );
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(diOptIns).toEqual([]);

    socket.emit(
      'message',
      JSON.stringify({
        type: 'client_hello',
        id: 'h2',
        payload: { client_id: 'omnicode-inspect' },
      }),
    );
    await vi.waitFor(() => expect(diOptIns).toEqual([conn]));
    conn.close();
  });
});

describe('WsConnectionV1 terminal controls', () => {
  class FakeTerminalService {
    readonly attachCalls: Array<{ terminalId: string; sinkId: string; sinceSeq?: number }> = [];
    readonly writes: Array<{ terminalId: string; data: string }> = [];
    readonly sinks = new Map<string, Set<string>>();
    attachError: unknown;

    attach(
      terminalId: string,
      sink: { id: string },
      options?: { sinceSeq?: number },
    ): Promise<{ replayed: number; oldest_seq: number; current_seq: number }> {
      if (this.attachError !== undefined) return Promise.reject(this.attachError);
      this.attachCalls.push({
        terminalId,
        sinkId: sink.id,
        sinceSeq: options?.sinceSeq,
      });
      let set = this.sinks.get(terminalId);
      if (set === undefined) {
        set = new Set();
        this.sinks.set(terminalId, set);
      }
      set.add(sink.id);
      return Promise.resolve({ replayed: 0, oldest_seq: 0, current_seq: 0 });
    }

    detach(terminalId: string, sinkId: string): void {
      this.sinks.get(terminalId)?.delete(sinkId);
    }

    detachAllForSink(sinkId: string): void {
      for (const set of this.sinks.values()) set.delete(sinkId);
    }

    write(terminalId: string, data: string): Promise<void> {
      this.writes.push({ terminalId, data });
      return Promise.resolve();
    }

    resize(): Promise<void> {
      return Promise.resolve();
    }

    close(): Promise<{ closed: true }> {
      return Promise.resolve({ closed: true });
    }
  }

  function makeSessionHandle(service: FakeTerminalService): unknown {
    return {
      id: 's1',
      kind: 'session',
      accessor: {
        get: (id: unknown) => (id === ISessionTerminalService ? service : undefined),
      },
      dispose: () => {},
    };
  }

  function makeTerminalConn(
    socket: FakeSocket,
    options: {
      service: FakeTerminalService;
      resume?: () => Promise<unknown>;
      live?: () => unknown;
      remoteAddress?: string | null;
      terminalPolicy?: 'loopback' | 'any';
      terminalsEnabled?: boolean;
    },
  ): WsConnectionV1 {
    const handle = makeSessionHandle(options.service);
    let live: unknown = handle;
    const manager = {
      resume: () => (options.resume === undefined ? Promise.resolve(live) : options.resume()),
      get: () => (options.live === undefined ? live : options.live()),
    };
    const core = {
      accessor: {
        get: (id: unknown) => (id === ISessionManager ? manager : undefined),
      },
    };
    const conn = makeConn(socket, {
      core: core as unknown as WsConnectionV1Options['core'],
      remoteAddress:
        options.remoteAddress === undefined ? '127.0.0.1' : options.remoteAddress,
      ...(options.terminalPolicy === undefined ? {} : { terminalPolicy: options.terminalPolicy }),
      ...(options.terminalsEnabled === undefined
        ? {}
        : { terminalsEnabled: options.terminalsEnabled }),
    });
    void live;
    return conn;
  }

  function terminalFrame(type: string, id: string, payload: Record<string, unknown>): string {
    return JSON.stringify({ type, id, payload });
  }

  async function ackFor(socket: FakeSocket, id: string): Promise<Record<string, unknown>> {
    await vi.waitFor(() => {
      expect(
        socket.frames().some((frame) => (frame as { id?: string }).id === id),
      ).toBe(true);
    });
    const frame = socket
      .frames()
      .find((candidate) => (candidate as { id?: string }).id === id) as Record<string, unknown>;
    return frame;
  }

  function deferred<T>(): { promise: Promise<T>; resolve: (value: T) => void } {
    let resolve!: (value: T) => void;
    const promise = new Promise<T>((done) => {
      resolve = done;
    });
    return { promise, resolve };
  }

  it('rejects terminal control from a non-loopback connection by default', async () => {
    const socket = new FakeSocket();
    const service = new FakeTerminalService();
    let resumeCalls = 0;
    const conn = makeTerminalConn(socket, {
      service,
      remoteAddress: '203.0.113.7',
      resume: async () => {
        resumeCalls += 1;
        return makeSessionHandle(service);
      },
    });

    socket.emit(
      'message',
      terminalFrame('terminal_attach', 'attach-remote', {
        session_id: 's1',
        terminal_id: 't1',
      }),
    );

    const ack = await ackFor(socket, 'attach-remote');
    expect(ack['code']).toBe(ErrorCode.TERMINAL_REMOTE_FORBIDDEN);
    expect(resumeCalls).toBe(0);
    expect(service.attachCalls).toHaveLength(0);
    conn.close();
  });

  it('allows terminal control from a non-loopback connection only with explicit opt-in', async () => {
    const socket = new FakeSocket();
    const service = new FakeTerminalService();
    const conn = makeTerminalConn(socket, {
      service,
      remoteAddress: '203.0.113.7',
      terminalPolicy: 'any',
    });

    socket.emit(
      'message',
      terminalFrame('terminal_attach', 'attach-optin', {
        session_id: 's1',
        terminal_id: 't1',
      }),
    );

    const ack = await ackFor(socket, 'attach-optin');
    expect(ack['code']).toBe(0);
    expect(service.attachCalls).toHaveLength(1);
    conn.close();
  });

  it('keeps terminal control for loopback connections by default', async () => {
    const socket = new FakeSocket();
    const service = new FakeTerminalService();
    const conn = makeTerminalConn(socket, { service, remoteAddress: '127.0.0.1' });

    socket.emit(
      'message',
      terminalFrame('terminal_attach', 'attach-loopback', {
        session_id: 's1',
        terminal_id: 't1',
      }),
    );

    const ack = await ackFor(socket, 'attach-loopback');
    expect(ack['code']).toBe(0);
    expect(service.attachCalls).toHaveLength(1);
    conn.close();
  });

  it('does not leak an attach sink when the socket closes during a deferred attach', async () => {
    const socket = new FakeSocket();
    const service = new FakeTerminalService();
    const gate = deferred<void>();
    let resumeCalls = 0;
    const conn = makeTerminalConn(socket, {
      service,
      resume: async () => {
        resumeCalls += 1;
        await gate.promise;
        return makeSessionHandle(service);
      },
    });

    socket.emit(
      'message',
      terminalFrame('terminal_attach', 'attach-race', {
        session_id: 's1',
        terminal_id: 't1',
      }),
    );
    await vi.waitFor(() => expect(resumeCalls).toBe(1));

    socket.emit('close');
    gate.resolve();
    await vi.waitFor(() => expect(service.attachCalls).toHaveLength(1));
    await vi.waitFor(() =>
      expect([...(service.sinks.get('t1') ?? new Set<string>())]).toHaveLength(0),
    );
    expect(
      (conn as unknown as { attachedTerminalCount?: number }).attachedTerminalCount,
    ).toBe(0);
    expect(socket.frames().some((frame) => (frame as { id?: string }).id === 'attach-race')).toBe(
      false,
    );
  });

  it('maps terminal.not_found to the dedicated terminal error code', async () => {
    const socket = new FakeSocket();
    const service = new FakeTerminalService();
    service.attachError = new Error2(
      ErrorCodes.TERMINAL_NOT_FOUND,
      'terminal t1 does not exist in session s1',
    );
    const conn = makeTerminalConn(socket, { service });

    socket.emit(
      'message',
      terminalFrame('terminal_attach', 'attach-missing', {
        session_id: 's1',
        terminal_id: 't1',
      }),
    );

    const ack = await ackFor(socket, 'attach-missing');
    expect(ack['code']).toBe(ErrorCode.TERMINAL_NOT_FOUND);
    expect(ack['code']).not.toBe(ErrorCode.VALIDATION_FAILED);
    conn.close();
  });

  it('resolves a terminal service once per session identity and invalidates after resume', async () => {
    const socket = new FakeSocket();
    const firstService = new FakeTerminalService();
    const secondService = new FakeTerminalService();
    let live = makeSessionHandle(firstService);
    const conn = makeTerminalConn(socket, {
      service: firstService,
      live: () => live,
      resume: async () => live,
    });

    socket.emit(
      'message',
      terminalFrame('terminal_input', 'input-1', {
        session_id: 's1',
        terminal_id: 't1',
        data: 'a',
      }),
    );
    expect((await ackFor(socket, 'input-1'))['code']).toBe(0);
    socket.emit(
      'message',
      terminalFrame('terminal_input', 'input-2', {
        session_id: 's1',
        terminal_id: 't1',
        data: 'b',
      }),
    );
    expect((await ackFor(socket, 'input-2'))['code']).toBe(0);

    const instrumented = conn as unknown as {
      terminalServiceResolutions?: number;
      cachedTerminalSessionCount?: number;
    };
    expect(instrumented.terminalServiceResolutions).toBe(1);
    expect(firstService.writes).toHaveLength(2);
    expect(secondService.writes).toHaveLength(0);

    live = makeSessionHandle(secondService);
    socket.emit(
      'message',
      terminalFrame('terminal_input', 'input-3', {
        session_id: 's1',
        terminal_id: 't1',
        data: 'c',
      }),
    );
    expect((await ackFor(socket, 'input-3'))['code']).toBe(0);
    expect(instrumented.terminalServiceResolutions).toBe(2);
    expect(secondService.writes).toEqual([{ terminalId: 't1', data: 'c' }]);

    live = undefined;
    socket.emit(
      'message',
      terminalFrame('terminal_input', 'input-after-dispose', {
        session_id: 's1',
        terminal_id: 't1',
        data: 'd',
      }),
    );
    expect((await ackFor(socket, 'input-after-dispose'))['code']).toBe(
      ErrorCode.SESSION_NOT_FOUND,
    );
    expect(instrumented.terminalServiceResolutions).toBe(2);
    expect(secondService.writes).toEqual([{ terminalId: 't1', data: 'c' }]);

    socket.emit('close');
    await vi.waitFor(() => expect(instrumented.cachedTerminalSessionCount).toBe(0));
  });
});
