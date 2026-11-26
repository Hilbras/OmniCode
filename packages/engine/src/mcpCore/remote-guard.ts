import { lookup } from 'node:dns/promises';
import { isIP } from 'node:net';

import { ErrorCodes, Error2 } from '#/errors';

import { checkMcpEndpoint, isPrivateHost, type McpEndpointOptions } from './endpoint-policy';

export function assertMcpEndpointAllowed(raw: string, options: McpEndpointOptions = {}): URL {
  const check = checkMcpEndpoint(raw, options);
  if (!check.ok) {
    throw new Error2(ErrorCodes.CONFIG_INVALID, `MCP endpoint rejected: ${check.reason}`);
  }
  return check.url;
}

export type McpLookupAll = (
  hostname: string,
) => Promise<readonly { readonly address: string }[]>;

const defaultLookupAll: McpLookupAll = (hostname) => lookup(hostname, { all: true });

export async function assertMcpHostnameAllowed(
  endpoint: URL,
  options: McpEndpointOptions = {},
  lookupAll: McpLookupAll = defaultLookupAll,
): Promise<void> {
  if (options.allowPrivateNetwork === true) return;
  const hostname = endpoint.hostname;
  const bare =
    hostname.startsWith('[') && hostname.endsWith(']') ? hostname.slice(1, -1) : hostname;
  if (isIP(bare) !== 0) return;
  let addresses: readonly { readonly address: string }[];
  try {
    addresses = await lookupAll(bare);
  } catch {
    throw new Error2(
      ErrorCodes.CONFIG_INVALID,
      `MCP endpoint host "${hostname}" did not resolve; refusing to connect.`,
    );
  }
  const privateAddress = addresses.find((entry) => isPrivateHost(entry.address));
  if (privateAddress !== undefined) {
    throw new Error2(
      ErrorCodes.CONFIG_INVALID,
      `MCP endpoint host "${hostname}" resolves to the private or link-local address "${privateAddress.address}"; set "allowPrivateNetwork" on the server to allow it deliberately.`,
    );
  }
}

const REDIRECT_STATUSES: ReadonlySet<number> = new Set([301, 302, 303, 307, 308]);

const DEFAULT_OAUTH_MAX_REDIRECTS = 5;

export interface McpOAuthFetchGuardOptions extends McpEndpointOptions {
  readonly lookupAll?: McpLookupAll;
  readonly maxRedirects?: number;
}

function fetchRequestUrl(input: Parameters<typeof fetch>[0]): URL {
  if (input instanceof URL) return input;
  if (typeof input === 'string') return new URL(input);
  return new URL(input.url);
}

export function createMcpOAuthFetchGuard(
  options: McpOAuthFetchGuardOptions = {},
  fetchFn: typeof fetch | undefined = undefined,
): typeof fetch {
  const base = fetchFn ?? ((input, init) => globalThis.fetch(input, init));
  const lookupAll = options.lookupAll ?? defaultLookupAll;
  const maxRedirects = options.maxRedirects ?? DEFAULT_OAUTH_MAX_REDIRECTS;

  return (async (input, init) => {
    let currentUrl = fetchRequestUrl(input);
    let currentInput: Parameters<typeof fetch>[0] = input;
    for (let followed = 0; ; followed += 1) {
      assertMcpEndpointAllowed(currentUrl.href, options);
      await assertMcpHostnameAllowed(currentUrl, options, lookupAll);
      const response = await base(currentInput, { ...init, redirect: 'manual' });
      if (!REDIRECT_STATUSES.has(response.status)) return response;
      const location = response.headers.get('location');
      if (location === null) return response;
      await response.body?.cancel().catch(() => undefined);
      let target: URL;
      try {
        target = new URL(location, currentUrl);
      } catch {
        throw new Error2(
          ErrorCodes.CONFIG_INVALID,
          'The MCP OAuth endpoint returned a redirect to an invalid URL.',
        );
      }
      if (target.origin !== currentUrl.origin) {
        throw new Error2(
          ErrorCodes.CONFIG_INVALID,
          `The MCP OAuth endpoint redirected to a different origin ("${target.origin}"); refusing to follow.`,
        );
      }
      if (followed >= maxRedirects) {
        throw new Error2(
          ErrorCodes.CONFIG_INVALID,
          'The MCP OAuth endpoint redirected too many times.',
        );
      }
      currentUrl = target;
      currentInput = target;
    }
  }) as typeof fetch;
}

export function createMcpRedirectGuardFetch(
  baseUrl: URL,
  fetchFn: typeof fetch | undefined,
): typeof fetch {
  const base = fetchFn ?? ((input, init) => globalThis.fetch(input, init));
  return async (input, init) => {
    const response = await base(input, { ...init, redirect: 'manual' });
    if (!REDIRECT_STATUSES.has(response.status)) return response;
    const location = response.headers.get('location');
    if (location === null) return response;
    let target: URL;
    try {
      target = new URL(location, baseUrl);
    } catch {
      throw new Error2(
        ErrorCodes.CONFIG_INVALID,
        'The MCP server returned a redirect to an invalid URL.',
      );
    }
    if (target.origin !== baseUrl.origin) {
      throw new Error2(
        ErrorCodes.CONFIG_INVALID,
        `The MCP server redirected to a different origin ("${target.origin}"); refusing to send credentials there.`,
      );
    }
    return base(target, { ...init, redirect: 'manual' });
  };
}
