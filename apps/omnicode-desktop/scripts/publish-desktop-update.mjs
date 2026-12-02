#!/usr/bin/env node
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const appRoot = resolve(here, '..');
const pkg = JSON.parse(readFileSync(join(appRoot, 'package.json'), 'utf8'));
const canary = pkg.version.includes('-canary.');
const channel = canary ? 'canary' : 'latest';
const tag = canary ? 'desktop-canary-latest' : 'desktop-latest';
const repo = 'Hilbras/OmniCode';
const dist = join(appRoot, 'dist-app');

if (!existsSync(dist)) {
  throw new Error(`[publish-desktop-update] ${dist} is missing — run "pnpm dist" first`);
}

const files = readdirSync(dist)
  .filter((name) => name !== 'builder-debug.yml')
  .filter((name) => name.endsWith('.yml') || /\.(AppImage|deb|rpm|dmg|zip|exe|blockmap)$/.test(name))
  .map((name) => join(dist, name));

if (files.length === 0) {
  throw new Error(`[publish-desktop-update] no installers or channel metadata found in ${dist}`);
}

const view = spawnSync('gh', ['release', 'view', tag, '--repo', repo], { stdio: 'ignore' });
if (view.status !== 0) {
  execFileSync(
    'gh',
    [
      'release',
      'create',
      tag,
      '--repo',
      repo,
      '--title',
      `OmniCode Desktop updates (${channel})`,
      '--prerelease',
      '--notes',
      `Rolling ${channel} update feed for OmniCode Desktop. Assets are replaced on every publish; do not use as a versioned release.`,
    ],
    { stdio: 'inherit' },
  );
}

console.log(`[publish-desktop-update] uploading ${files.length} file(s) to ${repo}@${tag}`);
execFileSync('gh', ['release', 'upload', tag, ...files, '--repo', repo, '--clobber'], {
  stdio: 'inherit',
});
console.log(`[publish-desktop-update] published ${channel} feed at ${tag}`);
