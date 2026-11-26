import { stat } from 'node:fs/promises';

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { createApp } from '../../src/app';
import { revealInOs } from '../../src/lib/reveal';
import { buildSessionFixture } from '../fixtures/build';

vi.mock('../../src/lib/reveal', () => ({ revealInOs: vi.fn() }));

const BIND_HOST = '127.0.0.1';
const BIND_PORT = 3001;
const AUTHORITY = `${BIND_HOST}:${BIND_PORT}`;
const ORIGIN = `http://${AUTHORITY}`;
const SESSION_ID = 'session_fixture';

const operations = [
  { name: 'list', method: 'GET', path: '/api/sessions' },
  { name: 'read', method: 'GET', path: `/api/sessions/${SESSION_ID}` },
  { name: 'delete', method: 'DELETE', path: `/api/sessions/${SESSION_ID}` },
  { name: 'reveal', method: 'POST', path: `/api/sessions/${SESSION_ID}/reveal` },
] as const;

type SessionApp = Awaited<ReturnType<typeof createApp>>;
type SessionFixture = Awaited<ReturnType<typeof buildSessionFixture>>;

describe('visualizer session request boundary', () => {
  let app: SessionApp;
  let fixture: SessionFixture;

  beforeEach(async () => {
    vi.stubEnv('VIS_HOST', BIND_HOST);
    vi.stubEnv('PORT', String(BIND_PORT));
    fixture = await buildSessionFixture('sample-main');
    vi.mocked(revealInOs).mockResolvedValue();
    app = await createApp({ homeDir: fixture.home, bindHost: BIND_HOST, bindPort: BIND_PORT });
  });

  afterEach(async () => {
    await fixture.cleanup();
    vi.unstubAllEnvs();
    vi.clearAllMocks();
  });

  it.each(operations)('rejects an attacker-controlled Host for $name', async (operation) => {
    const response = await app.request(operation.path, {
      method: operation.method,
      headers: { host: 'attacker.example:3001', origin: ORIGIN },
    });

    expect(response.status).toBe(403);
    expect(await response.json()).toMatchObject({ code: 'FORBIDDEN' });
    expect(revealInOs).not.toHaveBeenCalled();
    expect((await stat(fixture.sessionDir)).isDirectory()).toBe(true);
  });

  it.each(operations)('rejects an attacker-controlled Origin for $name', async (operation) => {
    const response = await app.request(operation.path, {
      method: operation.method,
      headers: { host: AUTHORITY, origin: 'http://attacker.example' },
    });

    expect(response.status).toBe(403);
    expect(await response.json()).toMatchObject({ code: 'FORBIDDEN' });
    expect(revealInOs).not.toHaveBeenCalled();
    expect((await stat(fixture.sessionDir)).isDirectory()).toBe(true);
  });

  it.each([
    '127.0.0.1:3002',
    '127.0.0.1.attacker.example:3001',
    'attacker.example@127.0.0.1:3001',
    '127.0.0.1:3001, attacker.example:3001',
  ])('rejects a malformed or mismatched Host authority: %s', async (host) => {
    const response = await app.request('/api/sessions', { headers: { host } });
    expect(response.status).toBe(403);
    expect(await response.json()).toMatchObject({ code: 'FORBIDDEN' });
  });

  it('rejects a missing Host header', async () => {
    const response = await app.request('/api/sessions');
    expect(response.status).toBe(403);
    expect(await response.json()).toMatchObject({ code: 'FORBIDDEN' });
  });

  it.each([
    'null',
    'http://127.0.0.1:3002',
    'http://127.0.0.1:3001.attacker.example',
    'http://attacker.example@127.0.0.1:3001',
    `${ORIGIN}/ui`,
    `${ORIGIN} ${ORIGIN}`,
  ])('rejects a malformed or mismatched Origin: %s', async (origin) => {
    const response = await app.request('/api/sessions', {
      headers: { host: AUTHORITY, origin },
    });
    expect(response.status).toBe(403);
    expect(await response.json()).toMatchObject({ code: 'FORBIDDEN' });
  });

  it.each([ORIGIN, 'http://localhost:3001', 'http://[::1]:3001'])(
    'accepts an exact loopback UI origin: %s',
    async (origin) => {
      const response = await app.request('/api/sessions', {
        headers: { host: AUTHORITY, origin },
      });
      expect(response.status).toBe(200);
    },
  );

  it('allows Origin-less local clients when Host matches', async () => {
    const response = await app.request('/api/sessions', { headers: { host: AUTHORITY } });
    expect(response.status).toBe(200);
    expect(await response.json()).toMatchObject({
      sessions: [expect.objectContaining({ sessionId: SESSION_ID })],
    });
  });

  it('applies the boundary to SPA and unknown API requests', async () => {
    const webAsset = { gzipped: new Uint8Array() };
    const guardedApp = await createApp({
      homeDir: fixture.home,
      bindHost: BIND_HOST,
      bindPort: BIND_PORT,
      webAsset,
    });
    for (const path of ['/', '/api/not-a-route']) {
      const response = await guardedApp.request(path, {
        headers: { host: 'attacker.example:3001' },
      });
      expect(response.status).toBe(403);
    }
  });

  it('retains bearer auth and the request boundary for a non-loopback bind', async () => {
    const remoteApp = await createApp({
      homeDir: fixture.home,
      bindHost: '192.0.2.10',
      bindPort: 3001,
      authToken: 'dummy-vis-token',
    });
    const remoteAuthority = '192.0.2.10:3001';
    const remoteOrigin = `http://${remoteAuthority}`;
    const headers = { host: remoteAuthority, origin: remoteOrigin };

    const unauthorized = await remoteApp.request('/api/sessions', { headers });
    expect(unauthorized.status).toBe(401);

    const authorized = await remoteApp.request('/api/sessions', {
      headers: { ...headers, authorization: 'Bearer dummy-vis-token' },
    });
    expect(authorized.status).toBe(200);

    const wrongHost = await remoteApp.request('/api/sessions', {
      headers: { ...headers, host: 'attacker.example:3001', authorization: 'Bearer dummy-vis-token' },
    });
    expect(wrongHost.status).toBe(403);

    const wrongOrigin = await remoteApp.request('/api/sessions', {
      headers: { ...headers, origin: 'http://attacker.example', authorization: 'Bearer dummy-vis-token' },
    });
    expect(wrongOrigin.status).toBe(403);
  });
});
