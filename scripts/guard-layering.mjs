#!/usr/bin/env node
// Guard: workspace dependency direction — lower crates may not import higher ones.
//   prompt (leaf) < protocol ← kernel ← session < sdk < tui
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const ROOT = new URL('..', import.meta.url).pathname;
const RANK = { prompt: 0, protocol: 1, kernel: 2, session: 3, auth: 4, sdk: 10, tui: 11 };
const violations = [];

const cratesDir = join(ROOT, 'crates');
for (const crate of readdirSync(cratesDir)) {
  if (!RANK[crate]) continue;
  const cargo = join(cratesDir, crate, 'Cargo.toml');
  const text = readFileSync(cargo, 'utf8');
  for (const dep of Object.keys(RANK)) {
    if (dep === crate) continue;
    const re = new RegExp(`omnicode-${dep}\\s*=`);
    if (re.test(text) && RANK[dep] > RANK[crate]) {
      violations.push(`crates/${crate}/Cargo.toml depends on higher-layer omnicode-${dep}`);
    }
  }
}

// apps may depend on crates; crates may not depend on apps.
for (const crate of Object.keys(RANK)) {
  for (const f of readdirSync(join(cratesDir, crate, 'src'))) {
    if (!f.endsWith('.rs')) continue;
    const text = readFileSync(join(cratesDir, crate, 'src', f), 'utf8');
    if (text.includes('omnicode::') || text.includes('apps/')) {
      violations.push(`crates/${crate}/src/${f} references the CLI app`);
    }
  }
}

if (violations.length) {
  console.error('guard:layering FAILED');
  for (const v of violations) console.error(`  ${v}`);
  process.exit(1);
}
console.log('guard:layering OK');
