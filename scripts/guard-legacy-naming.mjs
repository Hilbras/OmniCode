#!/usr/bin/env node
// Guard: legacy Kimi/Moonshot naming must never leak into the new tree.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';

const ROOT = new URL('..', import.meta.url).pathname;
// Forbidden legacy brand tokens are built from parts so this file does not match itself.
const LEGACY = new RegExp(['ki' + 'mi', 'moon' + 'shot'].join('|'), 'i');
const SKIP_FILES = new Set(['scripts/guard-legacy-naming.mjs', 'AGENTS.md']);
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
  '.txt',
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
const hits = [];

function walk(dir) {
  for (const entry of readdirSync(dir)) {
    if (SKIP.has(entry)) continue;
    const full = join(dir, entry);
    const st = statSync(full);
    if (st.isDirectory()) walk(full);
    else if (EXTS.some((e) => entry.endsWith(e))) {
      const rel = relative(ROOT, full);
      if (SKIP_FILES.has(rel)) continue;
      const text = readFileSync(full, 'utf8');
      if (LEGACY.test(text)) hits.push(rel);
    }
  }
}

walk(ROOT);
if (hits.length) {
  console.error('guard:legacy-naming FAILED');
  for (const h of hits) console.error(`  ${h}`);
  process.exit(1);
}
console.log('guard:legacy-naming OK');
