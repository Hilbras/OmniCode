// apps/omnicode-web/test/ws-lifecycle.test.ts
// Focused coverage of DaemonEventSocket reconnect + staleness detection, the
// foreground recovery path added so a frozen/backgrounded tab can recover
// without a full page reload.

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { DaemonEventSocket, type DaemonEventSocketHandlers } from '../src/api';

class FakeWebSocket {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static readonly CLOSING = 2;
  static readonly CLOSED = 3;
  static instances: FakeWebSocket[] = [];

  readyState = FakeWebSocket.OPEN;
  onopen: (() => void) | null = null;
  onmessage: ((ev: { data: unknown }) => void) | null = null;
  onerror: (() => void) | null = null;
  onclose: ((ev?: { code: number; reason: string; wasClean: boolean }) => void) | null = null;
  sent: string[] = [];
  closeCalls: Array<{ code?: number; reason?: string }> = [];

  constructor(
    public readonly url: string,
    public readonly protocols?: string | string[],
  ) {
    FakeWebSocket.instances.push(this);
  }

  send(data: string): void {
    this.sent.push(data);
  }

  close(code?: number, reason?: string): void {
    this.closeCalls.push({ code, reason });
    this.readyState = FakeWebSocket.CLOSED;
  }

  emitMessage(frame: unknown): void {
    this.onmessage?.({ data: JSON.stringify(frame) });
  }
}

function makeHandlers(): DaemonEventSocketHandlers & {
  states: boolean[];
  replayCompletions: number[];
  gaps: Array<{
    sessionId: string;
    terminalId: string;
    gap: { oldestSeq: number; currentSeq: number };
  }>;
  errors: Array<{ code: number; msg: string; fatal: boolean }>;
} {
  const states: boolean[] = [];
  const replayCompletions: number[] = [];
  const gaps: Array<{
    sessionId: string;
    terminalId: string;
    gap: { oldestSeq: number; currentSeq: number };
  }> = [];
  const errors: Array<{ code: number; msg: string; fatal: boolean }> = [];
  return {
    states,
    replayCompletions,
    gaps,
    errors,
    onWireEvent: () => {},
    onResync: () => {},
    onConnectionState: (connected) => states.push(connected),
    onReplayComplete: () => replayCompletions.push(Date.now()),
    onError: (code, msg, fatal) => errors.push({ code, msg, fatal }),
    onTerminalReplayGap: (sessionId, terminalId, gap) => {
      gaps.push({ sessionId, terminalId, gap });
    },
  };
}

const WS_URL = 'ws://example.test/ws';
const CLIENT_ID = 'client_test';

// Frames the socket understands; only `type` (+ friends) matters here.
const SERVER_HELLO = {
  type: 'server_hello',
  payload: {
    ws_connection_id: 'conn_1',
    protocol_version: 1,
    heartbeat_ms: 30_000,
    max_event_buffer_size: 1000,
    capabilities: {},
  },
};

describe('DaemonEventSocket reconnect + staleness', () => {
  let originalWebSocket: typeof globalThis.WebSocket;

  beforeEach(() => {
    FakeWebSocket.instances = [];
    originalWebSocket = globalThis.WebSocket;
    globalThis.WebSocket = FakeWebSocket as unknown as typeof WebSocket;
  });

  afterEach(() => {
    globalThis.WebSocket = originalWebSocket;
    vi.useRealTimers();
  });

  it('reconnect() closes the old socket, detaches it, and opens a new one', () => {
    const handlers = makeHandlers();
    const socket = new DaemonEventSocket({ wsUrl: WS_URL, clientId: CLIENT_ID, handlers });
    socket.connect();
    const first = FakeWebSocket.instances[0]!;
    first.emitMessage(SERVER_HELLO);
    expect(handlers.states).toEqual([true]);

    socket.reconnect();

    expect(first.closeCalls).toEqual([{ code: 1000, reason: 'reconnect' }]);
    // Old socket is fully detached so its late onclose cannot clobber the new.
    expect(first.onclose).toBeNull();
    expect(first.onmessage).toBeNull();
    // A fresh socket was created, and we reported the transient disconnect.
    expect(FakeWebSocket.instances).toHaveLength(2);
    expect(handlers.states).toEqual([true, false]);

    // A late onclose from the stale socket must NOT schedule another connect.
    first.onclose?.({ code: 1000, reason: 'reconnect', wasClean: true });
    expect(FakeWebSocket.instances).toHaveLength(2);
  });

  it('reports replay complete only for the successful client_hello ack', () => {
    const handlers = makeHandlers();
    const socket = new DaemonEventSocket({ wsUrl: WS_URL, clientId: CLIENT_ID, handlers });
    socket.connect();
    const first = FakeWebSocket.instances[0]!;
    first.emitMessage(SERVER_HELLO);

    const hello = JSON.parse(first.sent[0]!) as { id: string };
    first.emitMessage({
      type: 'ack',
      id: 'another-request',
      code: 0,
      msg: 'success',
      payload: {},
    });
    expect(handlers.replayCompletions).toHaveLength(0);

    first.emitMessage({
      type: 'ack',
      id: hello.id,
      code: 0,
      msg: 'success',
      payload: {},
    });
    expect(handlers.replayCompletions).toHaveLength(1);

    first.emitMessage({
      type: 'ack',
      id: hello.id,
      code: 0,
      msg: 'duplicate',
      payload: {},
    });
    expect(handlers.replayCompletions).toHaveLength(1);
  });

  it('reconnect() is a no-op after close()', () => {
    const handlers = makeHandlers();
    const socket = new DaemonEventSocket({ wsUrl: WS_URL, clientId: CLIENT_ID, handlers });
    socket.connect();
    socket.close();
    socket.reconnect();
    expect(FakeWebSocket.instances).toHaveLength(1);
  });

  it('health() flips stale after a long silence and clears on the next frame', () => {
    vi.useFakeTimers();
    const handlers = makeHandlers();
    const socket = new DaemonEventSocket({ wsUrl: WS_URL, clientId: CLIENT_ID, handlers });
    socket.connect();
    const first = FakeWebSocket.instances[0]!;
    first.emitMessage(SERVER_HELLO);

    // Threshold = max(2 * 30_000, 30_000 floor) = 60s.
    expect(socket.health().stale).toBe(false);

    vi.advanceTimersByTime(61_000);
    expect(socket.health().stale).toBe(true);

    // Any received frame (e.g. a server ping) proves the link is alive again.
    first.emitMessage({ type: 'ping', payload: { nonce: 'n1' } });
    expect(socket.health().stale).toBe(false);
  });

  it('health().open reflects the underlying readyState', () => {
    const handlers = makeHandlers();
    const socket = new DaemonEventSocket({ wsUrl: WS_URL, clientId: CLIENT_ID, handlers });
    socket.connect();
    const first = FakeWebSocket.instances[0]!;
    expect(socket.health().open).toBe(true);
    first.readyState = FakeWebSocket.CLOSING;
    expect(socket.health().open).toBe(false);
  });

  it('surfaces a terminal replay gap and resumes from the announced current sequence', () => {
    const handlers = makeHandlers();
    const socket = new DaemonEventSocket({ wsUrl: WS_URL, clientId: CLIENT_ID, handlers });
    socket.connect();
    const first = FakeWebSocket.instances[0]!;
    first.emitMessage(SERVER_HELLO);

    socket.terminalAttach('s1', 'term_1');
    const attach = JSON.parse(first.sent.at(-1)!) as { id: string; payload: unknown };
    expect(attach.payload).toEqual({
      session_id: 's1',
      terminal_id: 'term_1',
    });

    first.emitMessage({
      type: 'ack',
      id: attach.id,
      code: 0,
      msg: 'success',
      payload: {
        attached: true,
        replayed: 3,
        oldest_seq: 7,
        current_seq: 9,
        gap: { oldest_seq: 7, current_seq: 9 },
      },
    });

    expect(handlers.gaps).toEqual([
      { sessionId: 's1', terminalId: 'term_1', gap: { oldestSeq: 7, currentSeq: 9 } },
    ]);

    socket.reconnect();
    const second = FakeWebSocket.instances[1]!;
    second.emitMessage(SERVER_HELLO);
    const reattach = second.sent
      .map((raw) => JSON.parse(raw) as { type: string; payload: { since_seq?: number } })
      .find((frame) => frame.type === 'terminal_attach');
    expect(reattach?.payload.since_seq).toBe(9);
  });

  it('surfaces a failed terminal attach ack with the daemon error code', () => {
    const handlers = makeHandlers();
    const socket = new DaemonEventSocket({ wsUrl: WS_URL, clientId: CLIENT_ID, handlers });
    socket.connect();
    const first = FakeWebSocket.instances[0]!;
    first.emitMessage(SERVER_HELLO);

    socket.terminalAttach('s1', 'term_missing');
    const attach = JSON.parse(first.sent.at(-1)!) as { id: string };
    first.emitMessage({
      type: 'ack',
      id: attach.id,
      code: 40414,
      msg: 'terminal term_missing does not exist in session s1',
      payload: {},
    });

    expect(handlers.errors).toEqual([
      {
        code: 40414,
        msg: 'terminal term_missing does not exist in session s1',
        fatal: false,
      },
    ]);
    expect(handlers.gaps).toEqual([]);
  });
});
