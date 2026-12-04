import { expect, test } from '@playwright/test';

test('renders the project start screen', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'T Workspace' })).toBeVisible();
  await expect(page.getByRole('textbox')).toBeVisible();
  expect(errors).toEqual([]);
});