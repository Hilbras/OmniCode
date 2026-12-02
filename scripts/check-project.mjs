#!/usr/bin/env node
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';

const ROOT = process.cwd();
const JSON_OUTPUT = process.argv.includes('--json');
const errors = [];
const warnings = [];
const facts = {};

function readJson(path) {
  return JSON.parse(readFileSync(path, 'utf8'));
}

function exists(path) {
  return existsSync(join(ROOT, path));
}

function filesUnder(dir) {
  const out = [];
  const walk = (current) => {
    for (const name of readdirSync(current)) {
      const full = join(current, name);
      const stat = statSync(full);
      if (stat.isDirectory()) walk(full);
      else out.push(relative(ROOT, full).split('\\').join('/'));
    }
  };
  walk(join(ROOT, dir));
  return out;
}

function checkNode() {
  const [major = 0, minor = 0] = process.versions.node.split('.').map(Number);
  facts.node = process.versions.node;
  if (major < 22 || (major === 22 && minor < 19)) {
    errors.push(`node ${process.versions.node} is below the required >=22.19`);
  }
}

function checkPackageManager(rootPackage) {
  facts.packageManager = rootPackage.packageManager;
  if (rootPackage.packageManager !== 'pnpm@12.5.1') {
    errors.push(`packageManager must be pnpm@12.5.1, found ${String(rootPackage.packageManager)}`);
  }
}

function checkRequiredFiles() {
  const required = [
    'README.md',
    'FEATURES.md',
    'ROADMAP.md',
    'LICENSE',
    'AGENTS.md',
    'CONTRIBUTING.md',
    'SECURITY.md',
    'docs/en/index.md',
    'docs/zh/index.md',
    'scripts/preflight.mjs',
    'scripts/check-project.mjs',
  ];
  for (const path of required) {
    if (!exists(path)) errors.push(`missing required file: ${path}`);
  }
  facts.requiredFiles = required.length;
}

function checkWorkspacePackages(rootPackage) {
  const manifests = [];
  for (const parent of ['packages', 'apps']) {
    if (!exists(parent)) continue;
    for (const name of readdirSync(join(ROOT, parent))) {
      const path = join(parent, name, 'package.json');
      if (!exists(path)) continue;
      const manifest = readJson(join(ROOT, path));
      if (typeof manifest.name !== 'string' || manifest.name.length === 0) {
        errors.push(`${path}: missing package name`);
        continue;
      }
      manifests.push({ path, name: manifest.name });
    }
  }
  facts.packages = manifests.length;
  if (manifests.length < 30) errors.push(`expected at least 30 workspace packages, found ${manifests.length}`);
  const names = new Set();
  for (const manifest of manifests) {
    if (names.has(manifest.name)) errors.push(`duplicate workspace package name: ${manifest.name}`);
    names.add(manifest.name);
  }
  if (rootPackage.private !== true) errors.push('root package.json must be private');
}

function checkRootScripts(rootPackage) {
  const required = ['build', 'typecheck', 'test', 'lint', 'check:guards', 'preflight', 'check:project'];
  for (const name of required) {
    if (typeof rootPackage.scripts?.[name] !== 'string') errors.push(`missing root script: ${name}`);
  }
  facts.rootScripts = Object.keys(rootPackage.scripts ?? {}).length;
}

const TURBO_TEST_ENV = [
  'OMNICODE_E2E',
  'OMNICODE_E2E_REAL',
  'OMNICODE_E2E_MODEL',
  'OMNICODE_E2E_PROMPT',
  'OMNICODE_E2E_WORKDIR',
  'OMNICODE_CASSETTE_RECORD',
  'OMNICODE_MCP_CONFORMANCE',
];

function checkTurboTestEnv() {
  facts.turboTestEnv = TURBO_TEST_ENV.length;
  const turbo = readJson(join(ROOT, 'turbo.json'));
  const testTask = turbo.tasks?.test;
  if (testTask === null || testTask === undefined) {
    errors.push('turbo.json: missing tasks.test');
    return;
  }
  const declared = Array.isArray(testTask.env) ? testTask.env : [];
  for (const name of TURBO_TEST_ENV) {
    if (!declared.includes(name)) {
      errors.push(`turbo.json: tasks.test.env must declare ${name}`);
    }
  }
}

function checkCliVersion() {
  const cliPackage = readJson(join(ROOT, 'apps/omnicode-cli/package.json'));
  facts.cliVersion = cliPackage.version;
  const changelog = readFileSync(join(ROOT, 'apps/omnicode-cli/CHANGELOG.md'), 'utf8');
  const match = /^##\s+([0-9]+\.[0-9]+\.[0-9]+)/m.exec(changelog);
  if (match === null) {
    errors.push('apps/omnicode-cli/CHANGELOG.md has no version heading');
  } else if (match[1] !== cliPackage.version) {
    errors.push(`CLI changelog top entry ${match[1]} does not match package version ${cliPackage.version}`);
  }
}

function checkDocs() {
  const en = filesUnder('docs/en').filter((path) => path.endsWith('.md'));
  const zh = filesUnder('docs/zh').filter((path) => path.endsWith('.md'));
  facts.docs = { en: en.length, zh: zh.length };
  for (const path of zh) {
    const source = path.replace('docs/zh/', 'docs/en/');
    if (!en.includes(source)) errors.push(`${path}: missing English source ${source}`);
  }
  const requiredPair = [
    'docs/en/index.md',
    'docs/zh/index.md',
    'docs/en/guides/getting-started.md',
    'docs/zh/guides/getting-started.md',
  ];
  for (const path of requiredPair) {
    if (!exists(path)) errors.push(`missing documentation entry: ${path}`);
  }
  const index = readFileSync(join(ROOT, 'docs/en/index.md'), 'utf8');
  for (const path of en) {
    if (path === 'docs/en/index.md') continue;
    const entries = [
      path.replace('docs/en/', ''),
      path.split('/').pop(),
    ];
    if (!entries.some((entry) => index.includes(entry))) {
      warnings.push(`${path}: not linked from docs/en/index.md`);
    }
  }
  const readme = readFileSync(join(ROOT, 'README.md'), 'utf8');
  for (const target of ['FEATURES.md', 'ROADMAP.md', 'docs/en/index.md', 'docs/zh/index.md', 'LICENSE']) {
    if (!readme.includes(target)) errors.push(`README.md does not link ${target}`);
  }
}

function checkStalePaths() {
  const files = ['README.md', 'FEATURES.md', 'ROADMAP.md'];
  for (const path of files) {
    const text = readFileSync(join(ROOT, path), 'utf8');
    for (const stale of ['apps/web', 'Kernel/', '~/.omnicode-v']) {
      if (text.includes(stale)) errors.push(`${path}: stale path reference ${stale}`);
    }
  }
}

checkNode();
const rootPackage = readJson(join(ROOT, 'package.json'));
checkPackageManager(rootPackage);
checkRequiredFiles();
checkWorkspacePackages(rootPackage);
checkRootScripts(rootPackage);
checkTurboTestEnv();
checkCliVersion();
checkDocs();
checkStalePaths();

if (JSON_OUTPUT) {
  console.log(JSON.stringify({ ok: errors.length === 0, facts, errors, warnings }, null, 2));
} else {
  console.log('OmniCode project check');
  console.log(`  node:            ${facts.node}`);
  console.log(`  package manager: ${facts.packageManager}`);
  console.log(`  packages:        ${facts.packages}`);
  console.log(`  CLI version:     ${facts.cliVersion}`);
  console.log(`  docs:            ${facts.docs?.en ?? 0} English, ${facts.docs?.zh ?? 0} Chinese`);
  console.log(`  root scripts:    ${facts.rootScripts}`);
  for (const warning of warnings) console.warn(`  warn: ${warning}`);
  for (const error of errors) console.error(`  ERROR: ${error}`);
  console.log(errors.length === 0 ? 'project check: OK' : `project check: FAILED (${errors.length} error(s))`);
}

if (errors.length > 0) process.exit(1);
