import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import { omnicodeRendererViteConfig } from '@hilbras/vite-preset';

const renderer = omnicodeRendererViteConfig({
  root: fileURLToPath(new URL('.', import.meta.url)),
  iconsDir: fileURLToPath(new URL('../app-client/src/icons/omnicode', import.meta.url)),
  defines: {
    __OMNICODE_WEB_DESKTOP__: JSON.stringify(false),
  },
});

const webPort = Number(process.env['WEB_PORT']) || 5175;

export default defineConfig({
  ...renderer,
  server: {
    port: webPort,
    strictPort: false,
  },
  build: {
    ...renderer.build,
    outDir: 'dist',
    emptyOutDir: true,
  },
});
