// Full-stack live spec (spec 0056 R14–R15): built SPA served by the real
// daemon, cookie bootstrap, real provider turn, reload replay and real Write
// approval through the browser. Run with `npm run web:e2e:live`.

import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, type Page, test } from '@playwright/test';
import { type LiveDaemon, startLiveDaemon, textStep, toolCallStep } from './live-daemon';

function collectErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(`pageerror: ${error.message}`));
  page.on('console', (message) => {
    if (message.type() !== 'error') return;
    const text = message.text();
    if (text.includes('Failed to load resource')) return;
    errors.push(text);
  });
  return errors;
}

async function openLive(page: Page, daemon: LiveDaemon, sessionId: string): Promise<string[]> {
  const errors = collectErrors(page);
  const response = await page.goto(daemon.bootstrapUrl);
  expect(response?.headers()['content-security-policy'] ?? '').toContain("script-src 'self'");
  await expect(page.getByTestId(`session-${sessionId}`)).toBeVisible({ timeout: 15_000 });
  await expect(page.getByTestId('connection-status')).toHaveText('live');
  expect(page.url()).not.toContain('#token=');
  return errors;
}

test('boots via cookie, streams a real provider turn and replays after reload', async ({
  page,
}) => {
  const daemon = await startLiveDaemon({
    responses: [textStep('LIVE_DAEMON_REPLY')],
    mode: 'yolo',
  });
  try {
    const sessionId = await daemon.createSession('Live chat');
    const errors = await openLive(page, daemon, sessionId);

    const auth = (await page.evaluate(async () => {
      const response = await fetch('/api/v1/auth/session', { credentials: 'same-origin' });
      return response.json();
    })) as { data?: { credential?: string; grant?: string } };
    expect(auth.data?.credential).toBe('session');
    expect(auth.data?.grant).toBe('interactive');

    const composer = page.getByRole('textbox', { name: 'Message' });
    await composer.fill('live hello');
    await composer.press('Enter');
    await expect(page.locator('.card.user').last()).toContainText('live hello');
    await expect(page.locator('.card.assistant').last()).toContainText('LIVE_DAEMON_REPLY', {
      timeout: 20_000,
    });
    expect(daemon.providerRequests).toHaveLength(1);
    expect(JSON.stringify(daemon.providerRequests[0])).toContain('live hello');

    // Reload without the fragment: cookie auth + durable event replay.
    await page.reload();
    await expect(page.getByTestId(`session-${sessionId}`)).toBeVisible({ timeout: 15_000 });
    await expect(page.getByTestId('connection-status')).toHaveText('live');
    await expect(page.locator('.card.user').last()).toContainText('live hello');
    await expect(page.locator('.card.assistant').last()).toContainText('LIVE_DAEMON_REPLY', {
      timeout: 15_000,
    });
    const storage = await page.evaluate(() => JSON.stringify(localStorage));
    expect(storage).not.toContain(daemon.token);
    expect(errors.filter((line) => !line.includes('WebSocket connection'))).toEqual([]);
  } finally {
    await daemon.close();
  }
});

test('real Write approval dialog writes the workspace file and shows it in Files', async ({
  page,
}) => {
  const daemon = await startLiveDaemon({
    responses: [
      toolCallStep('live-write', 'Write', {
        path: 'live-approval.txt',
        content: 'approved by browser\n',
      }),
      textStep('LIVE_APPROVED'),
    ],
    mode: 'manual',
  });
  try {
    const sessionId = await daemon.createSession('Live approval');
    const errors = await openLive(page, daemon, sessionId);

    const composer = page.getByRole('textbox', { name: 'Message' });
    await composer.fill('write live-approval.txt');
    await composer.press('Enter');

    await expect(page.locator('dialog.approval')).toBeVisible({ timeout: 20_000 });
    await expect(page.getByRole('heading', { name: 'Write this file?' })).toBeVisible();
    await page.getByRole('button', { name: /Approve once/ }).click();

    await expect(page.locator('.card.assistant').last()).toContainText('LIVE_APPROVED', {
      timeout: 20_000,
    });
    expect(readFileSync(join(daemon.work, 'live-approval.txt'), 'utf8')).toBe(
      'approved by browser\n',
    );
    expect(daemon.providerRequests).toHaveLength(2);
    expect(JSON.stringify(daemon.providerRequests[1])).toContain('live-approval.txt');

    await page.getByTestId('panel-files').click();
    await expect(page.getByRole('button', { name: /live-approval\.txt/ })).toBeVisible({
      timeout: 15_000,
    });
    expect(errors.filter((line) => !line.includes('WebSocket connection'))).toEqual([]);
  } finally {
    await daemon.close();
  }
});
