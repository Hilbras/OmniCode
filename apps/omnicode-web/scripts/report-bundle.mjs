#!/usr/bin/env node
import { readFileSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';

const dist = resolve(process.argv[2] ?? 'dist');
const manifestPath = join(dist, '.vite', 'manifest.json');
let manifest;
try {
  manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
} catch {
  console.error(`bundle report: missing or unreadable ${manifestPath}; run the build first`);
  process.exit(1);
}

const size = (file) => {
  try {
    return statSync(join(dist, file)).size;
  } catch {
    return 0;
  }
};
const kb = (bytes) => `${(bytes / 1024).toFixed(1)} KB`;

const entries = Object.entries(manifest).filter(([, value]) => value.isEntry);
if (entries.length === 0) {
  console.error('bundle report: no entry in the Vite manifest');
  process.exit(1);
}

const initial = new Set();
const css = new Set();
const visit = (key) => {
  if (initial.has(key)) return;
  const chunk = manifest[key];
  if (chunk === undefined) return;
  initial.add(key);
  for (const name of chunk.css ?? []) css.add(name);
  for (const key of chunk.imports ?? []) visit(key);
};

let jsBytes = 0;
for (const [key, entry] of entries) {
  visit(key);
  if (typeof entry.file === 'string') initial.add(key);
}
for (const key of initial) {
  const chunk = manifest[key];
  if (typeof chunk?.file === 'string' && chunk.file.endsWith('.js')) jsBytes += size(chunk.file);
}
let cssBytes = 0;
for (const file of css) cssBytes += size(file);

const all = new Map();
for (const chunk of Object.values(manifest)) {
  for (const file of [chunk.file, ...(chunk.css ?? []), ...(chunk.assets ?? [])]) {
    if (typeof file === 'string' && !all.has(file)) all.set(file, size(file));
  }
}
const sorted = [...all.entries()].sort((a, b) => b[1] - a[1]);
const totalBytes = sorted.reduce((sum, [, bytes]) => sum + bytes, 0);

console.log(`bundle report: ${dist}`);
console.log(`initial js  ${kb(jsBytes)} across ${initial.size} chunks`);
console.log(`initial css ${kb(cssBytes)}`);
console.log(`manifest assets ${sorted.length} files, ${kb(totalBytes)}`);
console.log('top chunks:');
for (const [file, bytes] of sorted.slice(0, 12)) console.log(`  ${kb(bytes).padStart(10)}  ${file}`);
