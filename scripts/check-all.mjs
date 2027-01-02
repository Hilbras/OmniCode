#!/usr/bin/env node
// Unified verification runner (spec 0056 R18): stages run sequentially, stop
// on the first failure, and print per-stage timings. `--full` adds schema
// drift, rustfmt/clippy/workspace tests and the live daemon+Spa e2e; `--list`
// prints the plan without executing anything.

import { spawnSync } from 'node:child_process';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');

function stage(name, command, args) {
  return { name, command, args };
}

function buildStages({ full, skipRust, skipE2e }) {
  const stages = [
    stage('project consistency', 'node', ['scripts/check-project.mjs']),
    stage('guard: file size', 'node', ['scripts/guard-file-size.mjs']),
    stage('guard: legacy naming', 'node', ['scripts/guard-legacy-naming.mjs']),
    stage('guard: layering', 'node', ['scripts/guard-layering.mjs']),
    stage('prompt surface', 'node', ['scripts/prompt_surface.mjs', '--check']),
    stage('web typecheck', 'npm', ['run', 'web:typecheck']),
    stage('web lint', 'npm', ['run', 'web:lint']),
    stage('web tests', 'npm', ['run', 'web:test']),
    stage('web build', 'npm', ['run', 'web:build']),
    stage('web bundle budget', 'npm', ['run', 'web:budget']),
    stage('docs site build', 'npm', ['run', 'site:build']),
  ];
  if (!skipE2e) {
    stages.push(stage('web e2e (mock daemon)', 'npm', ['run', 'web:e2e']));
  }
  if (full && !skipRust) {
    stages.push(
      stage('schema drift: sdk', 'cargo', ['run', '-q', '-p', 'omnicode', '--', 'sdk', 'schema', '--check']),
      stage('schema drift: daemon', 'cargo', ['run', '-q', '-p', 'omnicode', '--', 'daemon', 'schema', '--check']),
      stage('rustfmt', 'cargo', ['fmt', '--all', '--check']),
      stage('clippy (-D warnings)', 'cargo', ['clippy', '--workspace', '--all-targets', '--', '-D', 'warnings']),
      stage('rust workspace tests', 'cargo', ['test', '--workspace']),
    );
  }
  if (full && !skipE2e && !skipRust) {
    stages.push(stage('live daemon + SPA e2e', 'npm', ['run', 'web:e2e:live']));
  }
  return stages;
}

function render(stages) {
  for (const [index, entry] of stages.entries()) {
    console.log(`${String(index + 1).padStart(2)}. ${entry.name}: ${entry.command} ${entry.args.join(' ')}`);
  }
}

function main() {
  const args = process.argv.slice(2);
  const options = {
    full: args.includes('--full'),
    skipRust: args.includes('--skip-rust'),
    skipE2e: args.includes('--skip-e2e'),
    list: args.includes('--list'),
  };
  const unknown = args.filter(
    (arg) => !['--full', '--skip-rust', '--skip-e2e', '--list'].includes(arg),
  );
  if (unknown.length) {
    console.error(`check-all: unknown arguments: ${unknown.join(' ')}`);
    process.exit(2);
  }
  const stages = buildStages(options);
  if (options.list) {
    console.log(
      `verify mode: ${options.full ? 'full' : 'fast'}${options.skipRust ? ' (skip rust)' : ''}${options.skipE2e ? ' (skip e2e)' : ''}`,
    );
    render(stages);
    return;
  }
  const started = Date.now();
  const results = [];
  for (const entry of stages) {
    const begin = Date.now();
    console.log(`\n==> ${entry.name}: ${entry.command} ${entry.args.join(' ')}`);
    const result = spawnSync(entry.command, entry.args, { cwd: ROOT, stdio: 'inherit' });
    const seconds = (Date.now() - begin) / 1000;
    if (result.error) {
      console.error(`check-all: could not run '${entry.command}': ${result.error.message}`);
      printSummary(results, entry.name);
      process.exit(1);
    }
    results.push({ name: entry.name, seconds, status: result.status ?? 1 });
    if (result.status !== 0) {
      printSummary(results, entry.name);
      process.exit(result.status ?? 1);
    }
  }
  printSummary(results, null);
}

function printSummary(results, failed) {
  console.log('\n--- verification summary ---');
  for (const row of results) {
    console.log(`${row.status === 0 ? 'PASS' : 'FAIL'}  ${row.seconds.toFixed(1).padStart(7)}s  ${row.name}`);
  }
  if (failed) {
    console.error(`verify FAILED at: ${failed}`);
  } else {
    console.log(`verify OK (${results.length} stages, ${results.reduce((sum, row) => sum + row.seconds, 0).toFixed(1)}s)`);
  }
}

main();
