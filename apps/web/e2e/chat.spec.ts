// Playwright e2e (spec 0026c): full chat flow with streaming, cursor-based
// reconnect after a dropped socket, theme/locale persistence across a reload
// and the files panel's policy-error handling.

import { expect, type Page, test } from '@playwright/test';
import { type ScriptedDaemon, startScriptedDaemon } from './mock-daemon';

let daemon: ScriptedDaemon;

test.beforeEach(async () => {
  daemon = await startScriptedDaemon();
});

test.afterEach(async () => {
  await daemon.close();
});

function collectErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(`pageerror: ${error.message}`));
  page.on('console', (message) => {
    if (message.type() !== 'error') return;
    const text = message.text();
    // Deliberate daemon refusals (403 policy) are surfaced by the UI itself.
    if (text.includes('Failed to load resource')) return;
    errors.push(text);
  });
  return errors;
}

async function openApp(page: Page): Promise<string[]> {
  const errors = collectErrors(page);
  await page.goto(`/#token=test-token&api=${encodeURIComponent(daemon.url)}`);
  await expect(page.getByTestId('session-s-1')).toBeVisible();
  await expect(page.getByTestId('connection-status')).toHaveText('live');
  return errors;
}

test('streams a chat turn and reconnects with the seq cursor', async ({ page }) => {
  const errors = await openApp(page);

  const composer = page.getByRole('textbox', { name: 'Message' });
  await composer.fill('hello daemon');
  await composer.press('Enter');

  await expect(page.locator('.card.user')).toContainText('hello daemon');
  await expect(page.locator('.card.assistant strong')).toHaveText('world');
  await expect(page.locator('.card.tool')).toContainText('Bash');
  await expect(page.locator('.card.tool .output')).toHaveText('hi');
  await expect(page.locator('.tokens')).toContainText('1,234 tokens');
  expect(daemon.prompts).toEqual([{ sessionId: 's-1', text: 'hello daemon' }]);
  expect(daemon.subscribeAfters[0]).toBe(0);

  // Drop the socket: the indicator goes offline, then the client reconnects
  // and subscribes from the last applied seq (7).
  await daemon.dropConnections();
  await expect(page.getByTestId('connection-status')).toHaveText('offline');
  await expect(page.getByTestId('connection-status')).toHaveText('live', { timeout: 5000 });
  expect(daemon.subscribeAfters.length).toBeGreaterThanOrEqual(2);
  expect(daemon.subscribeAfters.at(-1)).toBe(7);

  daemon.broadcast('s-1', [
    { kind: 'assistant_delta', seq: 8, payload: { text: 'after reconnect' } },
  ]);
  await expect(page.locator('.card.assistant').last()).toContainText('after reconnect');

  const unexpected = errors.filter((line) => !line.includes('WebSocket connection'));
  expect(unexpected).toEqual([]);
});

test('persists theme and locale across reloads', async ({ page }) => {
  const errors = await openApp(page);

  await page.getByTestId('panel-settings').click();
  await page.getByTestId('theme-light').check();
  await page.getByTestId('locale-select').selectOption('zh');

  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await expect(page.locator('html')).toHaveAttribute('lang', 'zh-CN');
  await expect(page.getByTestId('panel-files')).toHaveText('文件');

  // A fresh document load with the boot fragment again: localStorage keeps
  // the preferences and boot re-applies them before rendering.
  await page.goto('about:blank');
  await page.goto(`/#token=test-token&api=${encodeURIComponent(daemon.url)}`);
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await expect(page.locator('html')).toHaveAttribute('lang', 'zh-CN');
  await expect(page.getByTestId('panel-files')).toHaveText('文件');
  await expect(page.getByTestId('connection-status')).toHaveText('在线');
  expect(errors).toEqual([]);
});

test('browses workspace files and shows policy errors', async ({ page }) => {
  const errors = await openApp(page);

  await page.getByTestId('panel-files').click();
  await expect(page.getByRole('button', { name: /notes\.md/ })).toBeVisible();

  await page.getByRole('button', { name: /notes\.md/ }).click();
  await expect(page.locator('pre.content')).toHaveText('# Notes');

  await page.getByRole('button', { name: /secret\.txt/ }).click();
  const alert = page.locator('[role="alert"]');
  await expect(alert).toContainText('Blocked by path policy (sensitive)');
  await expect(alert).toContainText('path is sensitive');
  await expect(page.locator('pre.content')).toHaveCount(0);
  expect(errors).toEqual([]);
});
