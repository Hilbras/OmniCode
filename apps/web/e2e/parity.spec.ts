// Playwright parity smoke (WEB-23): right-dock panel launcher, keyboard
// shortcut, workspace files and closing the dock tab.

import { expect, test } from '@playwright/test';
import { startScriptedDaemon } from './mock-daemon';

test('opens the files panel in the right dock via shortcut and closes the tab', async ({
  page,
}) => {
  const daemon = await startScriptedDaemon();
  try {
    await page.goto(`/#token=test-token&api=${encodeURIComponent(daemon.url)}`);
    await expect(page.getByTestId('session-s-1')).toBeVisible();
    await expect(page.getByTestId('connection-status')).toHaveText('live');

    await page.keyboard.press('Control+Shift+E');
    await expect(page.locator('.dock')).toBeVisible();
    await expect(page.getByRole('button', { name: /notes\.md/ })).toBeVisible();
    await expect(page.locator('.dock')).toContainText('Files');

    await page.locator('.dock button[aria-label="Close tab"]').click();
    await expect(page.locator('.dock')).toHaveCount(0);
  } finally {
    await daemon.close();
  }
});
