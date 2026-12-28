#!/usr/bin/env node
// Prompt-surface drift gate (spec 0042b).
//
// Thin wrapper over `omnicode sdk prompt-surface`: renders the model-facing
// surface (system prompt + tools[]) for surfaces × model families × code flag
// with pinned clock/paths/OS/shell and no network, writing fixtures or
// checking them (--check exits non-zero on drift and prints a compact summary).
// The binary is taken from --bin / $OMNICODE_BIN / a debug build, else cargo run.
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const args = process.argv.slice(2);
const check = args.includes('--check');
const valueOf = (flag) => {
  const index = args.indexOf(flag);
  return index >= 0 ? args[index + 1] : undefined;
};
const out = valueOf('--out');
const binArg = valueOf('--bin');

function resolveCommand() {
  if (binArg) return { cmd: binArg, prefix: [] };
  if (process.env.OMNICODE_BIN) return { cmd: process.env.OMNICODE_BIN, prefix: [] };
  const targetDir = process.env.CARGO_TARGET_DIR || join(root, 'target');
  const debugBin = join(targetDir, 'debug', 'omnicode');
  if (existsSync(debugBin)) return { cmd: debugBin, prefix: [] };
  return { cmd: 'cargo', prefix: ['run', '-q', '-p', 'omnicode', '--'] };
}

const { cmd, prefix } = resolveCommand();
const cliArgs = [...prefix, 'sdk', 'prompt-surface'];
if (out) cliArgs.push('--out', out);
if (check) cliArgs.push('--check');

const result = spawnSync(cmd, cliArgs, {
  cwd: root,
  encoding: 'utf8',
  stdio: ['ignore', 'pipe', 'pipe'],
});

if (result.error) {
  console.error(`prompt-surface: failed to run ${cmd}: ${result.error.message}`);
  process.exit(1);
}
if (result.status === 0) {
  process.stdout.write(result.stdout || '');
  process.exit(0);
}

// Compact drift summary: keep the CLI's concise first lines only.
const text = `${result.stdout || ''}${result.stderr || ''}`.trim();
if (text) {
  const lines = text.split('\n');
  const shown = lines.slice(0, 32);
  console.error(shown.join('\n'));
  if (lines.length > shown.length) {
    console.error(`… (${lines.length - shown.length} more lines)`);
  }
}
process.exit(result.status ?? 1);
