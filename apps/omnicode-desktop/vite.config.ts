import { fileURLToPath } from 'node:url';

import { defineConfig } from 'vite';

import { createOmnicodeWebViteConfig } from '../omnicode-web/vite.config';

export default defineConfig(
  createOmnicodeWebViteConfig({
    desktop: true,
    title: 'OmniCode',
    outDir: fileURLToPath(new URL('./desktop-dist', import.meta.url)),
    port: 5174,
    strictPort: true,
  }),
);
