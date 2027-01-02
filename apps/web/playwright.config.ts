// Playwright e2e (spec 0026c): the built SPA against the scripted daemon.
// Locally set PLAYWRIGHT_CHROMIUM_PATH to reuse an installed Chromium-family
// browser; CI installs Playwright's bundled Chromium.

import { defineConfig } from '@playwright/test';

const executablePath = process.env.PLAYWRIGHT_CHROMIUM_PATH;

export default defineConfig({
  testDir: './e2e',
  testIgnore: ['live.spec.ts'],
  timeout: 30_000,
  fullyParallel: false,
  workers: 1,
  reporter: [['list']],
  use: {
    baseURL: 'http://127.0.0.1:4173',
    headless: true,
    viewport: { width: 1280, height: 800 },
    ...(executablePath ? { launchOptions: { executablePath, args: ['--no-sandbox'] } } : {}),
  },
  webServer: {
    // Bind IPv4 explicitly: on CI runners `localhost` may resolve to ::1,
    // while the checks below and the page target 127.0.0.1.
    command: 'npm run build && npm run preview -- --host 127.0.0.1 --port 4173 --strictPort',
    url: 'http://127.0.0.1:4173',
    reuseExistingServer: !process.env.CI,
    timeout: 120_000,
  },
});
