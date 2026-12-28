import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';

// Web renderer — Vue 3 (Vapor where stable). Talks to the local Rust daemon.
export default defineConfig({
  plugins: [vue()],
  server: { port: 5175, strictPort: true },
  build: { target: 'es2024', sourcemap: false },
});
