import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import path from 'node:path';

const MARKER = 'OMNICODE_FUSE_PROBE';
const appRoot = path.resolve(import.meta.dirname, '..');

const candidates = [
  process.argv[2],
  path.join(appRoot, 'dist-app/linux-unpacked/omnicode'),
  path.join(appRoot, 'dist-app/win-unpacked/OmniCode.exe'),
  path.join(appRoot, 'dist-app/mac/OmniCode.app/Contents/MacOS/OmniCode'),
  path.join(appRoot, 'dist-app/mac-arm64/OmniCode.app/Contents/MacOS/OmniCode'),
].filter((candidate) => typeof candidate === 'string' && candidate.length > 0);

const binary = candidates.find((candidate) => existsSync(candidate));
if (binary === undefined) {
  console.error('check:fuses — no packaged binary found. Run `pnpm dist:desktop` first.');
  process.exit(2);
}

const probe = spawnSync(binary, ['-e', `console.log('${MARKER}')`], {
  env: { ...process.env, ELECTRON_RUN_AS_NODE: '1' },
  encoding: 'utf8',
  timeout: 20_000,
});

const output = `${probe.stdout ?? ''}${probe.stderr ?? ''}`;
if (output.includes(MARKER)) {
  console.error(`check:fuses — FAIL: ${binary} still honours ELECTRON_RUN_AS_NODE.`);
  process.exit(1);
}

console.log(`check:fuses — PASS: ${binary} refuses ELECTRON_RUN_AS_NODE.`);
