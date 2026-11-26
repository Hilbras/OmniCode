// Builds the OmniCode chat web app and copies it into the CLI's `dist-web`
// directory, which the daemon serves at / when `omnicode web` starts.
// The output is a normal multi-file Vite build; no generated TS module is
// needed (that mechanism is only for the single-file `omnicode vis` asset).
import { execSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, '..', '..', '..');
const webDist = join(repoRoot, 'apps', 'omnicode-web', 'dist');
const out = join(here, '..', 'dist-web');

console.log('[build-web-asset] building apps/omnicode-web…');
try {
  // execSync uses the platform shell so pnpm.cmd resolves on Windows; the
  // command is static and carries no user input.
  execSync('pnpm --filter @hilbras/omnicode-web run build', {
    stdio: 'inherit',
    cwd: repoRoot,
  });
} catch (err) {
  throw new Error(
    `[build-web-asset] failed to build apps/omnicode-web via pnpm (is pnpm on PATH?): ${err instanceof Error ? err.message : String(err)}`,
  );
}

const indexPath = join(webDist, 'index.html');
if (!existsSync(indexPath)) {
  throw new Error(`[build-web-asset] ${indexPath} is missing — the web build may have failed`);
}
const html = readFileSync(indexPath, 'utf8');
if (!html.toLowerCase().includes('<!doctype html')) {
  throw new Error(`[build-web-asset] ${indexPath} is not an HTML document`);
}

rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
cpSync(webDist, out, { recursive: true });

if (!existsSync(join(out, 'index.html'))) {
  throw new Error(`[build-web-asset] copy to ${out} failed`);
}
console.log(`[build-web-asset] wrote ${out}`);
