#!/usr/bin/env node
// Bundle budget gate (WEB-21): checks the built SPA against the performance
// limits in `.tmp/STACK.md` — initial JS/CSS gzip, max chunk size and no
// production source maps.

import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';
import { gzipSync } from 'node:zlib';

const root = new URL('..', import.meta.url).pathname;
const dist = join(root, 'dist');
const MB = 1024 * 1024;

function walk(dir) {
  const files = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    const stat = statSync(full);
    if (stat.isDirectory()) files.push(...walk(full));
    else files.push(full);
  }
  return files;
}

if (!statSync(dist).isDirectory()) {
  console.error('bundle: dist/ missing — run `npm run web:build` first');
  process.exit(1);
}

const files = walk(dist);
const maps = files.filter((file) => file.endsWith('.map'));
if (maps.length) {
  console.error(
    `bundle: production source maps found: ${maps.map((f) => relative(dist, f)).join(', ')}`,
  );
  process.exit(1);
}

const index = readFileSync(join(dist, 'index.html'), 'utf8');
const initialJs = [...index.matchAll(/<script[^>]+src="([^"]+)"/g)].map((match) => match[1]);
const initialCss = [...index.matchAll(/<link[^>]+href="([^"]+\.css)"/g)].map((match) => match[1]);
const gz = (path) => gzipSync(readFileSync(join(dist, path.replace(/^\//, '')))).length;
const kb = (bytes) => `${(bytes / 1024).toFixed(1)} KiB`;

let failed = false;
const check = (label, value, limit, detail) => {
  const ok = value <= limit;
  console.log(
    `${ok ? 'ok' : 'FAIL'}  ${label}: ${detail ?? `${kb(value)} gz`} (limit ${kb(limit)} gz)`,
  );
  if (!ok) failed = true;
};

const jsTotal = initialJs.reduce((sum, path) => sum + gz(path), 0);
const cssTotal = initialCss.reduce((sum, path) => sum + gz(path), 0);
check('initial JS', jsTotal, 250 * 1024);
check('initial CSS', cssTotal, 60 * 1024);

let maxGzip = { path: '', size: 0 };
let maxRaw = { path: '', size: 0 };
for (const file of files) {
  if (!/\.(js|css)$/.test(file)) continue;
  const rel = relative(dist, file);
  const raw = readFileSync(file);
  const compressed = gzipSync(raw).length;
  if (compressed > maxGzip.size) maxGzip = { path: rel, size: compressed };
  if (raw.length > maxRaw.size) maxRaw = { path: rel, size: raw.length };
  if (compressed > 500 * 1024) {
    console.error(`FAIL  chunk ${rel}: ${kb(compressed)} exceeds 500 KiB gz`);
    failed = true;
  }
  if (raw.length > 2 * MB) {
    console.error(`FAIL  chunk ${rel}: ${(raw.length / 1024).toFixed(1)} KiB raw exceeds 2 MiB`);
    failed = true;
  }
}
console.log(
  `max chunk: ${maxGzip.path} ${kb(maxGzip.size)} gz, ${maxRaw.path} ${kb(maxRaw.size)} raw`,
);
console.log(
  `files: ${files.length}, dist: ${(files.reduce((sum, file) => sum + statSync(file).size, 0) / MB).toFixed(1)} MiB`,
);
if (failed) {
  console.error('bundle: budget FAILED');
  process.exit(1);
}
console.log('bundle: budget OK');
