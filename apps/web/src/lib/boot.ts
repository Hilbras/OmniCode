// Boot parameters (spec 0026): the daemon origin and token come from the URL
// fragment (`#token=…&api=…`) and are removed from the address bar. The token
// lives in memory only (never localStorage).

export interface BootConfig {
  baseUrl: string;
  token: string;
}

export function readBoot(fallbackBase = 'http://127.0.0.1:4040'): BootConfig {
  const hash = window.location.hash.replace(/^#/, '');
  const params = new URLSearchParams(hash);
  const token = params.get('token') ?? '';
  const baseUrl = params.get('api') ?? fallbackBase;
  if (hash) {
    window.history.replaceState(null, '', `${window.location.pathname}${window.location.search}`);
  }
  return { baseUrl, token };
}
