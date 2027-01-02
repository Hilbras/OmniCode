// Boot parameters (spec 0026, 0055): the daemon origin and token come from the
// URL fragment (`#token=…&api=…`) and are removed from the address bar. When
// served by the daemon same-origin, the fragment token is exchanged for an
// HttpOnly session cookie and never kept in memory or localStorage; the dev
// server keeps the `api` override + bearer token flow.

export interface BootConfig {
  baseUrl: string;
  token: string;
  /** True when the app is served by the daemon itself (same origin). */
  sameOrigin: boolean;
}

export function readBoot(fallbackBase = 'http://127.0.0.1:4040'): BootConfig {
  const hash = window.location.hash.replace(/^#/, '');
  const params = new URLSearchParams(hash);
  const token = params.get('token') ?? '';
  const api = params.get('api');
  const baseUrl = api ?? window.location.origin ?? fallbackBase;
  const sameOrigin = api === null;
  if (hash) {
    window.history.replaceState(null, '', `${window.location.pathname}${window.location.search}`);
  }
  return { baseUrl, token, sameOrigin };
}

/** Exchange a fragment token for the HttpOnly session cookie (same-origin). */
export async function exchangeBootToken(token: string): Promise<boolean> {
  if (!token) return false;
  try {
    const response = await fetch('/api/v1/auth/exchange', {
      method: 'POST',
      credentials: 'same-origin',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ token, grant: 'interactive' }),
    });
    if (!response.ok) return false;
    const envelope = (await response.json()) as { ok?: boolean };
    return envelope.ok === true;
  } catch {
    return false;
  }
}
