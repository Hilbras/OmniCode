export const PROVIDER_BODY_LIMIT = 5 * 1024 * 1024;

const HEADER_DENYLIST = new Set(['cookie', 'origin', 'referer', 'host', 'proxy-authorization']);

function normalizedHost(hostname: string): string {
  return hostname.replace(/^\[|\]$/g, '').toLowerCase();
}

export function isLoopbackHost(hostname: string): boolean {
  const host = normalizedHost(hostname);
  return host === '127.0.0.1' || host === '::1' || host === 'localhost';
}

export function isBlockedProviderHost(hostname: string): boolean {
  const host = normalizedHost(hostname);
  return (
    host === '0.0.0.0' ||
    host === '::' ||
    host === '169.254.169.254' ||
    host.startsWith('169.254.') ||
    host.startsWith('fe80:') ||
    host.startsWith('fec0:')
  );
}

export function parseProviderUrl(raw: string): URL | null {
  try {
    const parsed = new URL(raw);
    if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') return null;
    if (isBlockedProviderHost(parsed.hostname)) return null;
    if (parsed.protocol === 'http:' && !isLoopbackHost(parsed.hostname)) return null;
    return parsed;
  } catch {
    return null;
  }
}

export function isRedirectStatus(status: number): boolean {
  return status === 301 || status === 302 || status === 303 || status === 307 || status === 308;
}

export function sanitizeProviderHeaders(value: unknown): Record<string, string> {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return {};
  const sanitized: Record<string, string> = {};
  for (const [name, headerValue] of Object.entries(value)) {
    if (typeof headerValue !== 'string') continue;
    if (HEADER_DENYLIST.has(name.toLowerCase())) continue;
    sanitized[name] = headerValue;
  }
  return sanitized;
}
