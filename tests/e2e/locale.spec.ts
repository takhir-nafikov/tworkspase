import { expect, test } from '@playwright/test';

test('switches the interface language', async ({ page }) => {
  await page.goto('/');
  await page.locator('select').first().selectOption('en');
  await expect(page.getByText('Project name')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Create project' })).toBeVisible();
});