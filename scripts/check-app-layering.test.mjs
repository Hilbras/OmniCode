import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const script = readFileSync(join(here, 'check-app-layering.mjs'), 'utf8');

function fixture(files) {
  const root = mkdtempSync(join(tmpdir(), 'app-layering-'));
  mkdirSync(join(root, 'scripts'), { recursive: true });
  writeFileSync(join(root, 'scripts', 'check-app-layering.mjs'), script);
  for (const [path, content] of Object.entries(files)) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), content);
  }
  return root;
}

test('accepts the current app package graph', () => {
  execFileSync(process.execPath, ['scripts/check-app-layering.mjs'], {
    cwd: join(here, '..'),
    stdio: 'pipe',
  });
});

test('rejects a composer dependency back on app-client', () => {
  const root = fixture({
    'packages/app-composer/package.json': JSON.stringify({
      name: '@hilbras/app-composer',
      devDependencies: { '@hilbras/app-client': 'workspace:*' },
    }),
  });
  try {
    const result = spawnSync(process.execPath, ['scripts/check-app-layering.mjs'], {
      cwd: root,
      encoding: 'utf8',
    });
    assert.equal(result.status, 1);
    assert.match(result.stderr, /must not depend on @hilbras\/app-client/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('rejects an app-core source import of app-components', () => {
  const root = fixture({
    'packages/app-core/package.json': JSON.stringify({ name: '@hilbras/app-core' }),
    'packages/app-core/src/index.ts': "export { Button } from '@hilbras/app-components';\n",
  });
  try {
    const result = spawnSync(process.execPath, ['scripts/check-app-layering.mjs'], {
      cwd: root,
      encoding: 'utf8',
    });
    assert.equal(result.status, 1);
    assert.match(result.stderr, /must not import @hilbras\/app-components/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});