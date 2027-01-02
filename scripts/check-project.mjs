#!/usr/bin/env node
// Project consistency gate (spec 0056 R1): verifies workspace members, crate
// tables, docs links/sidebar slugs, package scripts, generated contract copies
// and CI gates from the repository tree. `--self-test` exercises the checker
// against synthetic fixtures; `--root <dir>` checks another checkout.

import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');

function read(root, rel) {
  return readFileSync(join(root, rel), 'utf8');
}

function exists(root, rel) {
  return existsSync(join(root, rel));
}

function isDir(root, rel) {
  try {
    return statSync(join(root, rel)).isDirectory();
  } catch {
    return false;
  }
}

function walk(dir, filter, out = []) {
  if (!existsSync(dir)) return out;
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (['node_modules', '.git', '.astro', 'dist', 'target', '.tmp'].includes(entry.name)) continue;
    const full = join(dir, entry.name);
    if (entry.isDirectory()) walk(full, filter, out);
    else if (!filter || filter(full)) out.push(full);
  }
  return out;
}

function workspaceMembers(root) {
  const cargo = read(root, 'Cargo.toml');
  const block = cargo.match(/members\s*=\s*\[([\s\S]*?)\]/);
  if (!block) return { error: 'Cargo.toml has no [workspace].members array' };
  const members = new Set();
  for (const match of block[1].matchAll(/"([^"]+)"/g)) {
    const pattern = match[1];
    if (pattern.endsWith('/*')) {
      const base = pattern.slice(0, -2);
      if (exists(root, base)) {
        for (const entry of readdirSync(join(root, base), { withFileTypes: true })) {
          if (entry.isDirectory() && exists(root, `${base}/${entry.name}/Cargo.toml`)) {
            members.add(`${base}/${entry.name}`);
          }
        }
      }
    } else if (exists(root, `${pattern}/Cargo.toml`)) {
      members.add(pattern);
    }
  }
  return { members };
}

function expectedUnits(root) {
  const crates = [];
  if (exists(root, 'crates')) {
    for (const entry of readdirSync(join(root, 'crates'), { withFileTypes: true })) {
      if (entry.isDirectory() && exists(root, `crates/${entry.name}/Cargo.toml`)) {
        crates.push(`crates/${entry.name}`);
      }
    }
  }
  const apps = [];
  if (exists(root, 'apps')) {
    for (const entry of readdirSync(join(root, 'apps'), { withFileTypes: true })) {
      if (!entry.isDirectory()) continue;
      if (exists(root, `apps/${entry.name}/Cargo.toml`) || exists(root, `apps/${entry.name}/package.json`)) {
        apps.push(`apps/${entry.name}`);
      }
    }
  }
  crates.sort();
  apps.sort();
  return { crates, apps };
}

function checkTables(root, errors, crates, apps) {
  const agents = read(root, 'AGENTS.md');
  const readme = read(root, 'README.md');
  const tableUnits = new Set();
  for (const match of agents.matchAll(/^\|\s*`((?:crates|apps)\/[a-z0-9-]+)`\s*\|/gm)) {
    tableUnits.add(match[1]);
  }
  for (const unit of [...crates, ...apps]) {
    if (!tableUnits.has(unit)) errors.push(`AGENTS.md workspace table missing ${unit}`);
  }
  const readmeUnits = new Set();
  for (const match of readme.matchAll(/^\s*((?:crates|apps)\/[a-z0-9-]+)\s+/gm)) {
    readmeUnits.add(match[1]);
  }
  for (const unit of [...crates, ...apps]) {
    if (!readmeUnits.has(unit)) errors.push(`README.md crate/app list missing ${unit}`);
  }
}

function checkScripts(root, errors) {
  const pkg = JSON.parse(read(root, 'package.json'));
  const scripts = pkg.scripts ?? {};
  const referenced = new Set();
  for (const file of ['AGENTS.md', 'README.md']) {
    const text = read(root, file);
    for (const match of text.matchAll(/npm run ([A-Za-z0-9:_-]+)/g)) {
      referenced.add(match[1]);
    }
  }
  for (const script of [...referenced].sort()) {
    if (!(script in scripts)) errors.push(`package script referenced by docs is missing: ${script}`);
  }
}

function checkSidebar(root, errors) {
  const configPath = 'apps/site/astro.config.mjs';
  if (!exists(root, configPath)) {
    errors.push(`missing ${configPath}`);
    return;
  }
  const text = read(root, configPath);
  const slugs = new Set();
  for (const match of text.matchAll(/slug:\s*['"]([^'"]+)['"]/g)) slugs.add(match[1]);
  if (text.includes("link: '/'")) {
    if (!exists(root, 'docs/index.mdx') && !exists(root, 'docs/index.md')) {
      errors.push("docs-site sidebar link '/' has no docs/index.mdx");
    }
  }
  for (const slug of [...slugs].sort()) {
    const base = `docs/${slug}`;
    if (!exists(root, `${base}.md`) && !exists(root, `${base}.mdx`)) {
      errors.push(`docs-site sidebar slug has no page: ${slug}`);
    }
  }
}

function stripCodeBlocks(text) {
  const out = [];
  let fence = false;
  for (const line of text.split(/\r?\n/)) {
    if (/^\s*(```|~~~)/.test(line)) {
      fence = !fence;
      out.push('');
      continue;
    }
    out.push(fence ? '' : line.replace(/`[^`]*`/g, ''));
  }
  return out.join('\n');
}

function checkMarkdownLinks(root, errors) {
  const files = [join(root, 'README.md'), ...walk(join(root, 'docs'), (f) => /\.(md|mdx)$/.test(f))];
  for (const full of files) {
    const rel = relative(root, full);
    const text = stripCodeBlocks(readFileSync(full, 'utf8'));
    for (const match of text.matchAll(/!?\[[^\]]*\]\(\s*<?([^)\s>]+)>?(?:\s+["'][^"']*["'])?\s*\)/g)) {
      const target = match[1];
      if (!target || /^(https?:|mailto:|tel:|data:|#|\/)/.test(target)) continue;
      const clean = target.split('#')[0].split('?')[0];
      if (!clean) continue;
      const resolved = resolve(dirname(full), decodeURIComponent(clean));
      if (!existsSync(resolved)) {
        errors.push(`${rel}: broken relative link '${target}'`);
      }
    }
  }
}

function checkGenerated(root, errors) {
  const pairs = [
    ['specs/daemon/client.ts', 'apps/web/src/api/client.ts'],
    ['specs/daemon/client-http.ts', 'apps/web/src/api/models.ts'],
  ];
  for (const [spec, copy] of pairs) {
    if (!exists(root, spec) || !exists(root, copy)) {
      errors.push(`generated contract file missing (${spec} or ${copy})`);
      continue;
    }
    if (readFileSync(join(root, spec)).compare(readFileSync(join(root, copy))) !== 0) {
      errors.push(`generated contract copy differs from spec: ${copy} != ${spec}`);
    }
  }
}

const REQUIRED_CI = [
  'scripts/check-project.mjs',
  'scripts/guard-file-size.mjs',
  'scripts/guard-legacy-naming.mjs',
  'scripts/guard-layering.mjs',
  'scripts/prompt_surface.mjs --check',
  'npm run web:budget',
  'npm run web:e2e',
  'npm run web:e2e:live',
];

function checkCi(root, errors) {
  const path = '.github/workflows/ci.yml';
  if (!exists(root, path)) {
    errors.push(`missing ${path}`);
    return;
  }
  const text = read(root, path);
  for (const token of REQUIRED_CI) {
    if (!text.includes(token)) errors.push(`CI workflow is missing gate '${token}'`);
  }
}

export function checkProject(root) {
  const errors = [];
  const { members, error } = workspaceMembers(root);
  if (error) errors.push(error);
  const { crates, apps } = expectedUnits(root);
  if (error && (crates.length || apps.length)) errors.push('workspace members could not be validated');
  if (members) {
    for (const member of [...crates, ...apps]) {
      if (member === 'apps/web' || member === 'apps/site') continue;
      if (!members.has(member)) errors.push(`workspace member not covered by Cargo.toml: ${member}`);
    }
    for (const member of members) {
      if (!exists(root, `${member}/Cargo.toml`)) errors.push(`workspace member missing Cargo.toml: ${member}`);
    }
  }
  checkTables(root, errors, crates, apps);
  checkScripts(root, errors);
  checkSidebar(root, errors);
  checkMarkdownLinks(root, errors);
  checkGenerated(root, errors);
  checkCi(root, errors);
  return { errors, crates, apps };
}

function materialize(dir, files) {
  for (const [rel, content] of files) {
    const full = join(dir, rel);
    mkdirp(dirname(full));
    writeFileSync(full, content);
  }
}

function mkdirp(dir) {
  mkdirSync(dir, { recursive: true });
}

export function selfTest() {
  const failures = [];
  const base = () => new Map([
    ['Cargo.toml', '[workspace]\nmembers = ["crates/*", "apps/cli"]\n'],
    ['crates/alpha/Cargo.toml', '[package]\nname = "alpha"\n'],
    ['apps/cli/Cargo.toml', '[package]\nname = "cli"\n'],
    ['apps/web/package.json', '{"name":"web"}'],
    ['apps/site/package.json', '{"name":"site"}'],
    ['AGENTS.md', '| `crates/alpha` | x |\n| `apps/cli` | x |\n| `apps/web` | x |\n| `apps/site` | x |\nCommands: npm run test\n'],
    ['README.md', 'crates/alpha x\napps/cli x\napps/web x\napps/site x\nSee [docs](docs/index.mdx).\n'],
    ['docs/index.mdx', '# Home\n\nSee [guide](guides/a.md#part).\n'],
    ['docs/guides/a.md', '# A\n'],
    ['apps/site/astro.config.mjs', "sidebar: [{ label: 'Home', link: '/' }, { slug: 'guides/a' }]\n"],
    ['package.json', JSON.stringify({ scripts: { test: 'node -e 0' } })],
    ['specs/daemon/client.ts', 'same\n'],
    ['specs/daemon/client-http.ts', 'same\n'],
    ['apps/web/src/api/client.ts', 'same\n'],
    ['apps/web/src/api/models.ts', 'same\n'],
    ['.github/workflows/ci.yml', REQUIRED_CI.map((line) => `- run: ${line}`).join('\n')],
  ]);
  const check = (name, mutate, expectError) => {
    const dir = mkdtempSync(join(tmpdir(), 'omnicode-check-'));
    try {
      const files = base();
      mutate?.(files);
      materialize(dir, files);
      const result = checkProject(dir);
      if (expectError === null) {
        if (result.errors.length) failures.push(`${name}: expected clean, got ${result.errors.join('; ')}`);
        return;
      }
      if (!result.errors.some((line) => line.includes(expectError))) {
        failures.push(`${name}: expected '${expectError}', got [${result.errors.join('; ')}]`);
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  };
  check('clean fixture', null, null);
  check('crate missing from AGENTS', (f) => f.set('AGENTS.md', f.get('AGENTS.md').replace('| `crates/alpha` | x |\n', '')), 'missing crates/alpha');
  check('crate missing from README', (f) => f.set('README.md', f.get('README.md').replace('crates/alpha x\n', '')), 'missing crates/alpha');
  check('broken markdown link', (f) => f.set('docs/index.mdx', '# Home\n\n[gone](guides/zzz.md)\n'), 'broken relative link');
  check('sidebar slug missing', (f) => f.set('apps/site/astro.config.mjs', "sidebar: [{ link: '/' }, { slug: 'guides/zzz' }]\n"), 'guides/zzz');
  check('generated copy drift', (f) => f.set('apps/web/src/api/client.ts', 'drift\n'), 'differs from spec');
  check('missing package script', (f) => f.set('package.json', JSON.stringify({ scripts: {} })), 'missing: test');
  check('CI missing gate', (f) => f.set('.github/workflows/ci.yml', 'node scripts/guard-file-size.mjs\n'), 'web:e2e:live');
  check('missing workspace member', (f) => f.set('Cargo.toml', '[workspace]\nmembers = ["apps/cli"]\n'), 'workspace member not covered');
  if (failures.length) {
    for (const failure of failures) console.error(`self-test FAIL: ${failure}`);
    console.error(`check-project self-test FAILED (${failures.length})`);
    process.exit(1);
  }
  console.log('check-project self-test OK');
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  if (args.includes('--self-test')) {
    selfTest();
  } else {
    const rootIndex = args.indexOf('--root');
    const root = rootIndex >= 0 ? resolve(args[rootIndex + 1]) : ROOT;
    const { errors, crates, apps } = checkProject(root);
    if (errors.length) {
      console.error('check-project FAILED');
      for (const error of errors) console.error(`  ${error}`);
      process.exit(1);
    }
    console.log(`check-project OK (${crates.length} crates, ${apps.length} apps)`);
  }
}
