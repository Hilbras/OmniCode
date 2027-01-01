// The web app compiles against the daemon's generated contract: this test
// fails when specs/daemon is regenerated and the copies are not updated.

import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8');

describe('generated contract', () => {
  it('client.ts and models.ts match specs/daemon', () => {
    expect(read('../src/api/client.ts')).toBe(read('../../../specs/daemon/client.ts'));
    expect(read('../src/api/models.ts')).toBe(read('../../../specs/daemon/client-http.ts'));
  });
});
