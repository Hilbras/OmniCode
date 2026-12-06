import { describe, expect, it } from 'vitest';

import {
  isBlockedProviderHost,
  isRedirectStatus,
  parseProviderUrl,
  sanitizeProviderHeaders,
} from '../src/main/providerFetchPolicy';

describe('parseProviderUrl', () => {
  it('allows https to any host', () => {
    expect(parseProviderUrl('https://api.openai.com/v1/models')?.hostname).toBe('api.openai.com');
  });

  it('allows http only to loopback', () => {
    expect(parseProviderUrl('http://127.0.0.1:11434/api/tags')?.hostname).toBe('127.0.0.1');
    expect(parseProviderUrl('http://localhost:8080/v1/models')?.hostname).toBe('localhost');
    expect(parseProviderUrl('http://[::1]:8080/v1/models')?.hostname).toBe('[::1]');
  });

  it('rejects http to a non-loopback host', () => {
    expect(parseProviderUrl('http://example.com/v1/models')).toBeNull();
    expect(parseProviderUrl('http://10.0.0.5/v1/models')).toBeNull();
  });

  it('rejects link-local and metadata addresses', () => {
    expect(parseProviderUrl('http://169.254.169.254/latest/meta-data')).toBeNull();
    expect(parseProviderUrl('https://169.254.169.254/latest/meta-data')).toBeNull();
    expect(parseProviderUrl('http://[fe80::1]:80/')).toBeNull();
  });

  it('rejects non-http schemes', () => {
    expect(parseProviderUrl('file:///etc/passwd')).toBeNull();
    expect(parseProviderUrl('data:text/html,<script>')).toBeNull();
    expect(parseProviderUrl('not a url')).toBeNull();
  });
});

describe('isBlockedProviderHost', () => {
  it('flags wildcard binds and link-local ranges', () => {
    expect(isBlockedProviderHost('0.0.0.0')).toBe(true);
    expect(isBlockedProviderHost('169.254.1.1')).toBe(true);
    expect(isBlockedProviderHost('fe80::1')).toBe(true);
    expect(isBlockedProviderHost('fec0::1')).toBe(true);
  });

  it('does not flag ordinary hosts or loopback', () => {
    expect(isBlockedProviderHost('127.0.0.1')).toBe(false);
    expect(isBlockedProviderHost('api.anthropic.com')).toBe(false);
  });
});

describe('sanitizeProviderHeaders', () => {
  it('drops ambient-credential headers case-insensitively', () => {
    expect(
      sanitizeProviderHeaders({
        Authorization: 'Bearer sk-test',
        Cookie: 'a=b',
        origin: 'https://evil.test',
        Referer: 'https://evil.test/',
        Host: 'evil.test',
        'Proxy-Authorization': 'basic x',
      }),
    ).toEqual({ Authorization: 'Bearer sk-test' });
  });

  it('ignores non-string values and non-object input', () => {
    expect(sanitizeProviderHeaders({ 'x-num': 1, ok: 'v' })).toEqual({ ok: 'v' });
    expect(sanitizeProviderHeaders(null)).toEqual({});
    expect(sanitizeProviderHeaders(['a'])).toEqual({});
    expect(sanitizeProviderHeaders('nope')).toEqual({});
  });
});

describe('isRedirectStatus', () => {
  it('recognizes redirect codes only', () => {
    for (const status of [301, 302, 303, 307, 308]) expect(isRedirectStatus(status)).toBe(true);
    for (const status of [200, 204, 304, 400, 404, 500]) expect(isRedirectStatus(status)).toBe(false);
  });
});
