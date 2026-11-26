import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { WebSocket } from 'ws';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';

import {
  IHostTerminalService,
  ScopeActivation,
  LifecycleScope,
  overrideScopedService,
  type TerminalProcess,
  type TerminalSpawnOptions,
} from '@hilbras/omnicode-core';
import type { Terminal } from '@hilbras/omnicode-engine/os/interface/terminal';

import { type RunningServer, startServer } from '../src/start';
import { ErrorCode } from '../src/protocol/error-codes';
import {
  terminalExitMessageSchema,
  terminalOutputMessageSchema,
} from '../src/protocol/ws-control';
import { TEST_HOST_IDENTITY } from './helpers/hostIdentity';
import { authHeaders, bearerToken } from './helpers/auth';

interface Frame {
  type: string;
  id?: string;
  code?: number;
  payload?: Record<string, unknown>;
  [key: string]: unknown;
}

class FakeProcess implements TerminalProcess {
  private readonly dataListeners = new Set<(data: string) => void>();
  private readonly exitListeners = new Set<(event: { exitCode: number | null }) => void>();
  readonly writes: string[] = [];
  readonly resizes: Array<[number, number]> = [];
  killed = false;

  readonly onProcessData = (listener: (data: string) => void) => {
    this.dataListeners.add(listener);
    return { dispose: () => this.dataListeners.delete(listener) };
  };
  readonly onProcessExit = (listener: (event: { exitCode: number | null }) => void) => {
    this.exitListeners.add(listener);
    return { dispose: () => this.exitListeners.delete(listener) };
  };
  write(data: string): void {
    this.writes.push(data);
  }
  resize(cols: number, rows: number): void {
    this.resizes.push([cols, rows]);
  }
  kill(): void {
    this.killed = true;
  }
  emitData(data: string): void {
    for (const listener of this.dataListeners) listener(data);
  }
  emitExit(exitCode: number | null): void {
    for (const listener of this.exitListeners) listener({ exitCode });
  }
}

const processes: FakeProcess[] = [];

class FakeTerminalService implements IHostTerminalService {
  declare readonly _serviceBrand: undefined;
  spawn(_options: TerminalSpawnOptions): Promise<TerminalProcess> {
    const proc = new FakeProcess();
    processes.push(proc);
    return Promise.resolve(proc);
  }
}

overrideScopedService(
  LifecycleScope.App,
  IHostTerminalService,
  FakeTerminalService,
  ScopeActivation.OnDemand,
  'terminal-ws-test',
);

function openConn(url: string, token: string): Promise<{
  send: (frame: unknown) => void;
  next: (predicate: (frame: Frame) => boolean, timeoutMs?: number) => Promise<Frame>;
  close: () => void;
}> {
  return new Promise((resolve, reject) => {
    const socket = new WebSocket(url, [`omnicode.bearer.${token}`]);
    const buffered: Frame[] = [];
    const waiters: Array<(frame: Frame) => void> = [];
    socket.on('message', (data) => {
      const frame = JSON.parse((data as Buffer).toString('utf8')) as Frame;
      const waiter = waiters.shift();
      if (waiter !== undefined) waiter(frame);
      else buffered.push(frame);
    });
    socket.once('open', () =>
      resolve({
        send: (frame) => socket.send(JSON.stringify(frame)),
        next: (predicate, timeoutMs = 3000) =>
          new Promise((res, rej) => {
            const index = buffered.findIndex(predicate);
            if (index >= 0) {
              res(buffered.splice(index, 1)[0]!);
              return;
            }
            const timer = setTimeout(() => rej(new Error('timeout waiting for frame')), timeoutMs);
            const waiter = (frame: Frame): void => {
              if (!predicate(frame)) {
                buffered.push(frame);
                waiters.push(waiter);
                return;
              }
              clearTimeout(timer);
              res(frame);
            };
            waiters.push(waiter);
          }),
        close: () => socket.close(),
      }),
    );
    socket.once('error', reject);
  });
}

describe('daemon websocket terminal control', () => {
  let server: RunningServer | undefined;
  let home: string | undefined;
  let work: string | undefined;
  let base: string;

  beforeAll(async () => {
    home = await mkdtemp(join(tmpdir(), 'oc-ws-term-home-'));
    await writeFile(
      join(home, 'config.toml'),
      [
        '[providers.stub]',
        'type = "openai"',
        'base_url = "http://127.0.0.1:9999"',
        'api_key = "stub"',
        '',
        '[models.stub]',
        'provider = "stub"',
        'model = "stub"',
        'max_context_size = 1000',
        '',
      ].join('\n'),
    );
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
    });
    base = `http://127.0.0.1:${server.port}`;
    work = await mkdtemp(join(tmpdir(), 'oc-ws-term-work-'));
  });

  afterAll(async () => {
    if (server !== undefined) await server.close();
    if (home !== undefined) await rm(home, { recursive: true, force: true });
    if (work !== undefined) await rm(work, { recursive: true, force: true });
  });

  async function createSession(): Promise<string> {
    const active = server as RunningServer;
    const created = await fetch(`${base}/api/v1/sessions`, {
      method: 'POST',
      headers: authHeaders(active, { 'content-type': 'application/json' }),
      body: JSON.stringify({ metadata: { cwd: work } }),
    } as never);
    return ((await created.json()) as { data: { id: string } }).data.id;
  }

  async function createTerminal(sessionId: string): Promise<Terminal> {
    const active = server as RunningServer;
    const terminalResponse = await fetch(`${base}/api/v1/sessions/${sessionId}/terminals`, {
      method: 'POST',
      headers: authHeaders(active, { 'content-type': 'application/json' }),
      body: JSON.stringify({ runtime_id: 'local', shell: '/bin/sh', cols: 80, rows: 24 }),
    } as never);
    return ((await terminalResponse.json()) as { data: Terminal }).data;
  }

  it('attaches, streams output, writes, resizes and closes a terminal', async () => {
    const active = server as RunningServer;
    const created = await fetch(`${base}/api/v1/sessions`, {
      method: 'POST',
      headers: authHeaders(active, { 'content-type': 'application/json' }),
      body: JSON.stringify({ metadata: { cwd: work } }),
    } as never);
    const sid = ((await created.json()) as { data: { id: string } }).data.id;
    const terminalResponse = await fetch(`${base}/api/v1/sessions/${sid}/terminals`, {
      method: 'POST',
      headers: authHeaders(active, { 'content-type': 'application/json' }),
      body: JSON.stringify({ runtime_id: 'local', shell: '/bin/sh', cols: 80, rows: 24 }),
    } as never);
    const tid = ((await terminalResponse.json()) as { data: Terminal }).data.id;

    const conn = await openConn(`${base.replace(/^http/, 'ws')}/api/v1/ws`, bearerToken(active));
    try {
      conn.send({ type: 'client_hello', id: 'hello', payload: { client_id: 'test' } });
      conn.send({
        type: 'terminal_attach',
        id: 'attach',
        payload: { session_id: sid, terminal_id: tid },
      });
      const attachAck = await conn.next((frame) => frame.id === 'attach');
      expect(attachAck.code).toBe(0);
      expect(attachAck.payload).toMatchObject({ attached: true });

      conn.send({
        type: 'terminal_input',
        id: 'input',
        payload: { session_id: sid, terminal_id: tid, data: 'echo hi\n' },
      });
      expect((await conn.next((frame) => frame.id === 'input')).code).toBe(0);
      expect(processes.at(-1)?.writes).toContain('echo hi\n');

      processes.at(-1)?.emitData('hi\r\n');
      const output = await conn.next((frame) => frame.type === 'terminal_output');
      expect(output.payload).toMatchObject({ data: 'hi\r\n' });

      conn.send({
        type: 'terminal_resize',
        id: 'resize',
        payload: { session_id: sid, terminal_id: tid, cols: 100, rows: 30 },
      });
      expect((await conn.next((frame) => frame.id === 'resize')).code).toBe(0);
      expect(processes.at(-1)?.resizes).toContainEqual([100, 30]);

      conn.send({
        type: 'terminal_close',
        id: 'close',
        payload: { session_id: sid, terminal_id: tid },
      });
      expect((await conn.next((frame) => frame.id === 'close')).code).toBe(0);
    } finally {
      conn.close();
    }
  }, 60_000);

  it('keeps terminal identity and per-terminal sequences valid for interleaved terminals', async () => {
    const active = server as RunningServer;
    const sid = await createSession();
    const first = await createTerminal(sid);
    const second = await createTerminal(sid);
    const firstProc = processes.at(-2)!;
    const secondProc = processes.at(-1)!;
    expect(firstProc).not.toBe(secondProc);

    const conn = await openConn(`${base.replace(/^http/, 'ws')}/api/v1/ws`, bearerToken(active));
    try {
      conn.send({ type: 'client_hello', id: 'hello', payload: { client_id: 'test' } });
      conn.send({
        type: 'terminal_attach',
        id: 'attach-first',
        payload: { session_id: sid, terminal_id: first.id },
      });
      expect((await conn.next((frame) => frame.id === 'attach-first')).code).toBe(0);
      conn.send({
        type: 'terminal_attach',
        id: 'attach-second',
        payload: { session_id: sid, terminal_id: second.id },
      });
      expect((await conn.next((frame) => frame.id === 'attach-second')).code).toBe(0);

      firstProc.emitData('first-1');
      secondProc.emitData('second-1');
      firstProc.emitData('first-2');

      const firstOutputOne = await conn.next((frame) => frame.type === 'terminal_output');
      const secondOutputOne = await conn.next((frame) => frame.type === 'terminal_output');
      const firstOutputTwo = await conn.next((frame) => frame.type === 'terminal_output');

      expect(firstOutputOne['terminal_id']).toBe(first.id);
      expect(secondOutputOne['terminal_id']).toBe(second.id);
      expect(firstOutputTwo['terminal_id']).toBe(first.id);
      expect(terminalOutputMessageSchema.safeParse(firstOutputOne).success).toBe(true);
      expect(terminalOutputMessageSchema.safeParse(secondOutputOne).success).toBe(true);
      expect(terminalOutputMessageSchema.safeParse(firstOutputTwo).success).toBe(true);
      expect(firstOutputOne['seq']).toBe(1);
      expect(secondOutputOne['seq']).toBe(1);
      expect(firstOutputTwo['seq']).toBe(2);

      conn.send({
        type: 'terminal_close',
        id: 'close-first',
        payload: { session_id: sid, terminal_id: first.id },
      });
      expect((await conn.next((frame) => frame.id === 'close-first')).code).toBe(0);

      const exitFrame = await conn.next((frame) => frame.type === 'terminal_exit');
      expect(exitFrame['terminal_id']).toBe(first.id);
      expect(terminalExitMessageSchema.safeParse(exitFrame).success).toBe(true);
      expect(exitFrame['seq']).toBe(3);
    } finally {
      conn.close();
    }
  }, 60_000);

  it('maps an unknown terminal to terminal.not_found instead of a validation failure', async () => {
    const active = server as RunningServer;
    const sid = await createSession();
    const conn = await openConn(`${base.replace(/^http/, 'ws')}/api/v1/ws`, bearerToken(active));
    try {
      conn.send({ type: 'client_hello', id: 'hello', payload: { client_id: 'test' } });
      conn.send({
        type: 'terminal_attach',
        id: 'attach-missing',
        payload: { session_id: sid, terminal_id: 'term_missing' },
      });
      const ack = await conn.next((frame) => frame.id === 'attach-missing');
      expect(ack.code).toBe(ErrorCode.TERMINAL_NOT_FOUND);
      expect(ack.code).not.toBe(ErrorCode.VALIDATION_FAILED);
    } finally {
      conn.close();
    }
  }, 60_000);

  it('reports an explicit replay gap when the requested output was evicted', async () => {
    const active = server as RunningServer;
    const sid = await createSession();
    const terminal = await createTerminal(sid);
    const proc = processes.at(-1)!;
    for (let index = 1; index <= 2001; index += 1) {
      proc.emitData(`chunk-${String(index)}`);
    }

    const conn = await openConn(`${base.replace(/^http/, 'ws')}/api/v1/ws`, bearerToken(active));
    try {
      conn.send({ type: 'client_hello', id: 'hello', payload: { client_id: 'test' } });
      conn.send({
        type: 'terminal_attach',
        id: 'attach-gap',
        payload: { session_id: sid, terminal_id: terminal.id, since_seq: 0 },
      });
      const ack = await conn.next((frame) => frame.id === 'attach-gap', 10_000);
      expect(ack.code).toBe(0);
      expect(ack.payload).toMatchObject({
        attached: true,
        replayed: 2000,
        oldest_seq: 2,
        current_seq: 2001,
        gap: { oldest_seq: 2, current_seq: 2001 },
      });
    } finally {
      conn.close();
    }
  }, 60_000);
});
