#!/usr/bin/env node
// Guard: every source file stays small and readable (owner rule ≤ ~400 lines).
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';

const ROOT = new URL('..', import.meta.url).pathname;
const LIMIT = 400;
// Machine-generated, never hand-edited: lockfiles and the daemon contract
// (`omnicode daemon schema` regenerates specs/daemon/*).
const ALLOWED = new Set([
  'Cargo.lock',
  'package-lock.json',
  'specs/daemon/openapi.json',
  'specs/daemon/asyncapi.json',
  'specs/daemon/client.ts',
  'specs/daemon/client-http.ts',
  'apps/web/src/api/client.ts',
  'apps/web/src/api/models.ts',
]);
const EXTS = [
  '.rs',
  '.ts',
  '.tsx',
  '.vue',
  '.js',
  '.mjs',
  '.astro',
  '.json',
  '.toml',
  '.md',
  '.yaml',
  '.yml',
];
const SKIP = new Set([
  'node_modules',
  'target',
  'dist',
  'build',
  '.git',
  '.tmp',
  '.astro',
  '.cache',
]);

const violations = [];

function walk(dir) {
  for (const entry of readdirSync(dir)) {
    if (SKIP.has(entry)) continue;
    const full = join(dir, entry);
    const st = statSync(full);
    if (st.isDirectory()) walk(full);
    else if (
      EXTS.some((e) => entry.endsWith(e)) &&
      !ALLOWED.has(entry) &&
      !ALLOWED.has(relative(ROOT, full))
    ) {
      const lines = readFileSync(full, 'utf8').split('\n').length;
      if (lines > LIMIT) violations.push(`${relative(ROOT, full)}: ${lines} lines`);
    }
  }
}

walk(ROOT);
if (violations.length) {
  console.error(`guard:file-size FAILED (limit ${LIMIT})`);
  for (const v of violations) console.error(`  ${v}`);
  process.exit(1);
}
console.log(`guard:file-size OK (≤${LIMIT} lines)`);
