import { spawn } from 'node:child_process';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const appRoot = fileURLToPath(new URL('..', import.meta.url));
const pnpmCommand = process.platform === 'win32' ? 'pnpm.cmd' : 'pnpm';
const children = new Set();

function run(command, args, options = {}) {
  const child = spawn(command, args, {
    cwd: appRoot,
    stdio: 'inherit',
    ...options,
  });
  children.add(child);
  child.on('exit', () => children.delete(child));
  return child;
}

function runChecked(command, args) {
  return new Promise((resolve, reject) => {
    const child = run(command, args);
    child.on('exit', (code) => {
      if (code === 0) resolve();
      else reject(new Error(`${command} ${args.join(' ')} exited with ${code}`));
    });
    child.on('error', reject);
  });
}

function shutdown(code = 0) {
  for (const child of children) {
    try {
      child.kill('SIGTERM');
    } catch {}
  }
  process.exit(code);
}

async function waitForServer(url, timeoutMs = 30_000) {
  const startedAt = Date.now();
  while (Date.now() - startedAt < timeoutMs) {
    try {
      const response = await fetch(url);
      if (response.ok) return;
    } catch {}
    await new Promise((resolve) => setTimeout(resolve, 200));
  }
  throw new Error(`Vite did not start at ${url}`);
}

process.on('SIGINT', () => shutdown(0));
process.on('SIGTERM', () => shutdown(0));

await runChecked(pnpmCommand, ['run', 'build:main']);

const viteBin = fileURLToPath(new URL('../node_modules/vite/bin/vite.js', import.meta.url));
const devUrl = 'http://127.0.0.1:5174';
run(process.execPath, [viteBin, '--config', 'vite.config.ts', '--port', '5174', '--strictPort']);
await waitForServer(devUrl);

const electronBinary = require('electron');
const electron = run(electronBinary, ['.'], {
  env: {
    ...process.env,
    OMNICODE_DESKTOP_DEV: '1',
    OMNICODE_DESKTOP_RENDERER_URL: devUrl,
  },
});
electron.on('exit', (code) => shutdown(code ?? 0));
