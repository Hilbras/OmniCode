import { describe, expect, it } from 'vitest';

import { fileIconName } from '../src/vendor/app-components/src/chat/tool-calls/fileIcon';

describe('fileIconName', () => {
  it('maps common source extensions', () => {
    expect(fileIconName('src/main.ts')).toBe('typescript');
    expect(fileIconName('app.vue')).toBe('vue');
    expect(fileIconName('README.md')).toBe('readme');
    expect(fileIconName('Cargo.toml')).toBe('rust');
    expect(fileIconName('script.py')).toBe('python');
  });

  it('maps well-known file names', () => {
    expect(fileIconName('package.json')).toBe('npm');
    expect(fileIconName('pnpm-lock.yaml')).toBe('pnpm');
    expect(fileIconName('Dockerfile')).toBe('docker');
    expect(fileIconName('dockerfile.dev')).toBe('docker');
    expect(fileIconName('tsconfig.build.json')).toBe('typescript');
    expect(fileIconName('LICENSE')).toBe('license');
    expect(fileIconName('.gitignore')).toBe('git');
  });

  it('falls back to a document icon and marks directories', () => {
    expect(fileIconName('notes.unknownext')).toBe('document');
    expect(fileIconName('Makefile')).toBe('makefile');
    expect(fileIconName('src/components/')).toBe('folder');
  });
});
