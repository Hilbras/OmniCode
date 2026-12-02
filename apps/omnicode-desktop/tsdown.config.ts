import { defineConfig, type UserConfig } from 'tsdown';

import { rawTextPlugin } from '../../build/raw-text-plugin.mjs';

const shared: UserConfig = {
  format: ['cjs'],
  platform: 'node',
  target: 'node22',
  outDir: 'out',
  dts: false,
  fixedExtension: true,
  plugins: [rawTextPlugin()],
  deps: {
    alwaysBundle: [/.*/],
    neverBundle: ['electron', 'electron-updater', 'node-pty', 'canvas'],
  },
};

export default defineConfig([
  {
    ...shared,
    entry: { main: 'src/main/index.ts' },
    clean: true,
    outputOptions: {
      codeSplitting: false,
      entryFileNames: 'main.cjs',
    },
  },
  {
    ...shared,
    entry: { preload: 'src/main/preload.ts' },
    clean: false,
    outputOptions: {
      codeSplitting: false,
      entryFileNames: 'preload.cjs',
    },
  },
  {
    ...shared,
    entry: { server: 'src/server/main.ts' },
    clean: false,
    outputOptions: {
      codeSplitting: false,
      entryFileNames: 'server.cjs',
    },
  },
]);
