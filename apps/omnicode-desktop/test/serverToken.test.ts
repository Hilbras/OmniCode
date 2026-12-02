import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, describe, expect, it } from 'vitest';

import { readTokenFile } from '../src/main/serverToken';

const homes: string[] = [];

async function tempHome(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), 'omnicode-desktop-token-'));
  homes.push(dir);
  return dir;
}

afterEach(async () => {
  await Promise.all(homes.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

describe('readTokenFile', () => {
  it('returns a trimmed token', async () => {
    const home = await tempHome();
    const path = join(home, 'server.token');
    await writeFile(path, '  tok_value \n', 'utf8');

    await expect(readTokenFile(path)).resolves.toBe('tok_value');
  });

  it('treats a missing or empty token file as absent', async () => {
    const home = await tempHome();
    await expect(readTokenFile(join(home, 'missing.token'))).resolves.toBeUndefined();
    const empty = join(home, 'server.token');
    await writeFile(empty, ' \n', 'utf8');
    await expect(readTokenFile(empty)).resolves.toBeUndefined();
  });
});
