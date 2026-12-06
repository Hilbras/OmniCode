import { describe, expect, it } from 'vitest';

import { RENDERER_CSP } from '../src/main/csp';

const directives = new Map(
  RENDERER_CSP.split(';')
    .map((part) => part.trim())
    .filter((part) => part.length > 0)
    .map((part) => {
      const [name, ...values] = part.split(/\s+/);
      return [name, values] as const;
    }),
);

describe('RENDERER_CSP', () => {
  it('denies everything by default', () => {
    expect(directives.get('default-src')).toEqual(["'none'"]);
  });

  it('allows scripts only from the document origin', () => {
    expect(directives.get('script-src')).toEqual(["'self'"]);
    expect(RENDERER_CSP).not.toContain('unsafe-eval');
    expect(RENDERER_CSP).not.toContain("script-src 'unsafe-inline'");
  });

  it('disables plugin, base, and framing vectors', () => {
    expect(directives.get('object-src')).toEqual(["'none'"]);
    expect(directives.get('base-uri')).toEqual(["'none'"]);
    expect(directives.get('frame-ancestors')).toEqual(["'none'"]);
    expect(directives.get('form-action')).toEqual(["'none'"]);
  });

  it('reaches the in-process server without wildcards', () => {
    const connect = directives.get('connect-src') ?? [];
    expect(connect).toContain("'self'");
    expect(connect).toContain('http://127.0.0.1:*');
    expect(connect).toContain('ws://127.0.0.1:*');
    expect(connect).not.toContain('*');
    expect(connect.some((value) => value.startsWith('https://'))).toBe(false);
  });
});
