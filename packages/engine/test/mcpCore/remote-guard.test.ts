import { describe, expect, it, vi } from 'vitest';

import { createMcpOAuthFetchGuard, type McpLookupAll } from '#/mcpCore/remote-guard';

const lookupPublic: McpLookupAll = async () => [{ address: '93.184.216.34' }];

function responseOk(): Response {
  return new Response('{}', { status: 200 });
}

function requestUrlText(input: Parameters<typeof fetch>[0]): string {
  if (typeof input === 'string') return input;
  if (input instanceof URL) return input.href;
  return input.url;
}

describe('createMcpOAuthFetchGuard', () => {
  it('never asks the underlying fetch to follow a redirect on its own', async () => {
    const base = vi.fn(async (_input: Parameters<typeof fetch>[0], init?: RequestInit) => {
      expect(init?.redirect).toBe('manual');
      return responseOk();
    });

    const guarded = createMcpOAuthFetchGuard({ lookupAll: lookupPublic }, base as typeof fetch);
    const response = await guarded('https://mcp.example.com/token');

    expect(response.status).toBe(200);
    expect(base).toHaveBeenCalledOnce();
  });

  it('refuses a link-local endpoint before contacting it', async () => {
    const base = vi.fn(async () => responseOk());
    const guarded = createMcpOAuthFetchGuard({ lookupAll: lookupPublic }, base as typeof fetch);

    await expect(guarded('https://169.254.169.254/latest/meta-data')).rejects.toThrow(
      /allowPrivateNetwork/,
    );
    expect(base).not.toHaveBeenCalled();
  });

  it.each([
    'https://10.0.0.5/token',
    'https://192.168.1.10/token',
    'https://172.16.4.4/register',
    'https://[fd00::1]/revoke',
    'https://[::ffff:10.0.0.5]/token',
  ])('refuses the private endpoint %s before contacting it', async (url) => {
    const base = vi.fn(async () => responseOk());
    const guarded = createMcpOAuthFetchGuard({ lookupAll: lookupPublic }, base as typeof fetch);

    await expect(guarded(url)).rejects.toThrow(/allowPrivateNetwork/);
    expect(base).not.toHaveBeenCalled();
  });

  it('refuses a hostname that resolves to a private address', async () => {
    const base = vi.fn(async () => responseOk());
    const guarded = createMcpOAuthFetchGuard(
      { lookupAll: async () => [{ address: '10.0.0.5' }] },
      base as typeof fetch,
    );

    await expect(guarded('https://auth.example.com/token')).rejects.toThrow(/private or link-local/);
    expect(base).not.toHaveBeenCalled();
  });

  it('fails closed when the hostname does not resolve', async () => {
    const base = vi.fn(async () => responseOk());
    const guarded = createMcpOAuthFetchGuard(
      {
        lookupAll: async () => {
          throw new Error('ENOTFOUND');
        },
      },
      base as typeof fetch,
    );

    await expect(guarded('https://auth.example.com/token')).rejects.toThrow(/did not resolve/);
    expect(base).not.toHaveBeenCalled();
  });

  it('allows a private endpoint when allowPrivateNetwork is explicit', async () => {
    const base = vi.fn(async () => responseOk());
    const guarded = createMcpOAuthFetchGuard(
      { allowPrivateNetwork: true, lookupAll: lookupPublic },
      base as typeof fetch,
    );

    const response = await guarded('https://10.0.0.5/token');

    expect(response.status).toBe(200);
    expect(base).toHaveBeenCalledOnce();
  });

  it('refuses a redirect to a different origin without contacting the target', async () => {
    const seen: string[] = [];
    const base = vi.fn(async (input: Parameters<typeof fetch>[0]) => {
      seen.push(requestUrlText(input));
      return new Response(null, {
        status: 302,
        headers: { location: 'https://169.254.169.254/token' },
      });
    });
    const guarded = createMcpOAuthFetchGuard({ lookupAll: lookupPublic }, base as typeof fetch);

    await expect(guarded('https://mcp.example.com/token')).rejects.toThrow(/different origin/);
    expect(seen).toEqual(['https://mcp.example.com/token']);
  });

  it('follows a same-origin redirect after re-admitting the target', async () => {
    const seen: string[] = [];
    const base = vi.fn(async (input: Parameters<typeof fetch>[0]) => {
      seen.push(requestUrlText(input));
      if (seen.length === 1) {
        return new Response(null, {
          status: 307,
          headers: { location: 'https://mcp.example.com/token2' },
        });
      }
      return responseOk();
    });
    const guarded = createMcpOAuthFetchGuard({ lookupAll: lookupPublic }, base as typeof fetch);

    const response = await guarded('https://mcp.example.com/token');

    expect(response.status).toBe(200);
    expect(seen).toEqual([
      'https://mcp.example.com/token',
      'https://mcp.example.com/token2',
    ]);
  });

  it('fails closed after too many same-origin redirects', async () => {
    const base = vi.fn(
      async () =>
        new Response(null, {
          status: 307,
          headers: { location: 'https://mcp.example.com/loop' },
        }),
    );
    const guarded = createMcpOAuthFetchGuard(
      { lookupAll: lookupPublic, maxRedirects: 2 },
      base as typeof fetch,
    );

    await expect(guarded('https://mcp.example.com/token')).rejects.toThrow(/too many times/);
    expect(base).toHaveBeenCalledTimes(3);
  });

  it('skips resolution for IP literals', async () => {
    let lookups = 0;
    const guarded = createMcpOAuthFetchGuard(
      {
        lookupAll: async () => {
          lookups += 1;
          return [{ address: '93.184.216.34' }];
        },
      },
      (async () => responseOk()) as typeof fetch,
    );

    await guarded('http://127.0.0.1:3118/token');
    await guarded('https://10.0.0.5/token', { method: 'POST' }).catch(() => undefined);

    expect(lookups).toBe(0);
  });
});