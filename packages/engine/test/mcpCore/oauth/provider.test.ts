import { describe, expect, it, vi } from 'vitest';

import { McpOAuthClientProvider } from '#/mcpCore/oauth/provider';

import { createMemoryMcpOAuthStore } from '../stubs';

const SERVER_NAME = 'notion';
const SERVER_URL = 'https://mcp.example.test/mcp';

function createProvider(allowPrivateNetwork?: boolean): McpOAuthClientProvider {
  return new McpOAuthClientProvider({
    serverName: SERVER_NAME,
    serverUrl: SERVER_URL,
    store: createMemoryMcpOAuthStore(),
    allowPrivateNetwork,
  });
}

function requestUrlText(input: Parameters<typeof fetch>[0]): string {
  if (typeof input === 'string') return input;
  if (input instanceof URL) return input.href;
  return input.url;
}

function jsonFetch(): { readonly fetch: typeof fetch; readonly calls: string[] } {
  const calls: string[] = [];
  const fetchFn = (async (input: Parameters<typeof fetch>[0]) => {
    calls.push(requestUrlText(input));
    return new Response('{}', { status: 200, headers: { 'content-type': 'application/json' } });
  }) as typeof fetch;
  return { fetch: fetchFn, calls };
}

describe('McpOAuthClientProvider.createOAuthFetch', () => {
  it.each([
    ['discovery', 'https://10.0.0.5/.well-known/oauth-protected-resource'],
    ['registration', 'https://10.0.0.5/register'],
    ['token', 'https://169.254.169.254/token'],
    ['refresh', 'https://192.168.1.10/token'],
    ['revoke', 'https://[fd00::1]/revoke'],
  ])('refuses a private or link-local %s endpoint from metadata', async (_flow, url) => {
    const provider = createProvider();
    const base = vi.fn(async () => new Response('{}', { status: 200 }));
    const guarded = provider.createOAuthFetch(base as unknown as typeof fetch);

    await expect(guarded(url)).rejects.toThrow(/allowPrivateNetwork/);
    expect(base).not.toHaveBeenCalled();
  });

  it('does not follow an OAuth redirect to a different origin', async () => {
    const provider = createProvider();
    const base = vi.fn(
      async () =>
        new Response(null, {
          status: 302,
          headers: { location: 'https://169.254.169.254/token' },
        }),
    );
    const guarded = provider.createOAuthFetch(base as unknown as typeof fetch);

    await expect(guarded('http://127.0.0.1:3118/token')).rejects.toThrow(/different origin/);
    expect(base).toHaveBeenCalledOnce();
  });

  it('never asks the underlying fetch to follow a redirect on its own', async () => {
    const provider = createProvider();
    let seenRedirect: RequestInit['redirect'];
    const base = vi.fn(async (_input: Parameters<typeof fetch>[0], init?: RequestInit) => {
      seenRedirect = init?.redirect;
      return new Response('{}', { status: 200 });
    });
    const guarded = provider.createOAuthFetch(base as unknown as typeof fetch);

    await guarded('http://127.0.0.1:3118/token');

    expect(seenRedirect).toBe('manual');
  });

  it('allows a private endpoint only when allowPrivateNetwork is explicit', async () => {
    const provider = createProvider(true);
    const base = vi.fn(async () => new Response('{}', { status: 200 }));
    const guarded = provider.createOAuthFetch(base as unknown as typeof fetch);

    const response = await guarded('https://10.0.0.5/token');

    expect(response.status).toBe(200);
    expect(base).toHaveBeenCalledOnce();
  });

  it('leaves an ordinary loopback OAuth request to the token transaction', async () => {
    const provider = createProvider();
    const target = jsonFetch();
    const guarded = provider.createOAuthFetch(target.fetch);

    const response = await guarded('http://127.0.0.1:3118/token');

    expect(response.status).toBe(200);
    expect(target.calls).toEqual(['http://127.0.0.1:3118/token']);
  });
});