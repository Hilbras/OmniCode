import { fileURLToPath } from 'node:url';
import { defineConfig, mergeConfig } from 'vitest/config';
import viteConfig from './vite.config';

export default mergeConfig(
  viteConfig,
  defineConfig({
    test: {
      name: 'omnicode-web',
      root: fileURLToPath(new URL('.', import.meta.url)),
      include: ['test/**/*.test.ts'],
      environment: 'node',
    },
  }),
);
