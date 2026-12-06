import { describe, expect, it } from 'vitest';

import { redactLogText } from '../src/main/logRedaction';

describe('redactLogText', () => {
  it('redacts bearer tokens', () => {
    expect(redactLogText('Authorization: Bearer abc123def456ghi')).toBe(
      'Authorization: Bearer [redacted]',
    );
  });

  it('redacts provider keys', () => {
    expect(redactLogText('using sk-abcdefghijklmnop')).toBe('using sk-[redacted]');
    expect(redactLogText('ghp_abcdefghijklmnopqrstuvwxyz')).toBe('gh-[redacted]');
  });

  it('redacts JWTs', () => {
    const jwt = 'eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U';
    expect(redactLogText(`token ${jwt} here`)).toBe('token [redacted-jwt] here');
  });

  it('redacts key=value secrets', () => {
    expect(redactLogText('{"token":"supersecretvalue"}')).toBe('{"token":"[redacted]"}');
    expect(redactLogText('api_key=abcdef123456')).toBe('api_key=[redacted]');
  });

  it('leaves ordinary text alone', () => {
    expect(redactLogText('renderer mounted in 42ms')).toBe('renderer mounted in 42ms');
  });
});
