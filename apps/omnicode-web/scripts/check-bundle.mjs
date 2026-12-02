#!/usr/bin/env node
import { readFileSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';

const dist = resolve(process.argv[2] ?? 'dist');
const manifestPath = join(dist, '.vite', 'manifest.json');
let manifest;
try {
  manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
} catch {
  console.error(`bundle budget: missing or unreadable ${manifestPath}; run the build first`);
  process.exit(1);
}

const size = (file) => {
  try {
    return statSync(join(dist, file)).size;
  } catch {
    return 0;
  }
};

const entries = Object.entries(manifest).filter(([, value]) => value.isEntry);
if (entries.length === 0) {
  console.error('bundle budget: no entry in the Vite manifest');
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
  for (const imported of chunk.imports ?? []) visit(imported);
};
for (const [key] of entries) visit(key);

let jsBytes = 0;
for (const key of initial) {
  const chunk = manifest[key];
  if (typeof chunk?.file === 'string' && chunk.file.endsWith('.js')) jsBytes += size(chunk.file);
}
let cssBytes = 0;
for (const file of css) cssBytes += size(file);

const jsBudget = Number(process.env['OMNICODE_BUNDLE_BUDGET_JS'] ?? 2_450_000);
const cssBudget = Number(process.env['OMNICODE_BUNDLE_BUDGET_CSS'] ?? 460_000);

const failures = [];
if (jsBytes > jsBudget) failures.push(`initial JS ${jsBytes} > ${jsBudget}`);
if (cssBytes > cssBudget) failures.push(`initial CSS ${cssBytes} > ${cssBudget}`);

console.log(`bundle budget: initial JS ${(jsBytes / 1024).toFixed(1)} KB / ${(jsBudget / 1024).toFixed(1)} KB`);
console.log(`bundle budget: initial CSS ${(cssBytes / 1024).toFixed(1)} KB / ${(cssBudget / 1024).toFixed(1)} KB`);

if (failures.length > 0) {
  for (const failure of failures) console.error(`bundle budget exceeded: ${failure}`);
  process.exit(1);
}
