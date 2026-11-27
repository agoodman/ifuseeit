import { expect, test } from '@playwright/test';

test('shows the title bar and talks to the wasm worker', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'IFU See It' })).toBeVisible();
  await expect(page.getByText(/ifu-core 0\.1\.0/)).toBeVisible();
});
