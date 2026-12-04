import { expect, test } from '@playwright/test';
import { installTauriMock } from './tauri-mock';

test('opens a project and the AI settings without the native shell', async ({ page }) => {
  await installTauriMock(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Open project' }).click();
  await expect(page.getByRole('button', { name: 'Configure AI' })).toBeVisible();
  await page.getByRole('button', { name: 'Configure AI' }).click();
  await expect(page.getByText('No AI providers configured.')).toBeVisible();
});