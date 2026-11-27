import { expect, SYNTHETIC_ID, test } from './fixtures';

test('browses, filters and opens a dataset, then goes back', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'IFU See It' })).toBeVisible();
  await expect(page.getByText('Showing 4 of 4 MaNGA DR17 galaxies')).toBeVisible();
  await expect(page.getByRole('button', { name: /Back/ })).toHaveCount(0);

  await page.getByRole('button', { name: '127' }).click();
  await expect(page.getByText('Showing 1 of 4')).toBeVisible();
  await page.getByRole('button', { name: '127' }).click();

  await page.getByPlaceholder('Search plate-IFU or MaNGA ID').fill('99999');
  await expect(page.getByText('Showing 1 of 4')).toBeVisible();
  await page.getByRole('row', { name: new RegExp(SYNTHETIC_ID) }).click();

  await expect(page).toHaveURL(new RegExp(`#/dataset/${SYNTHETIC_ID}$`));
  await expect(page.getByRole('heading', { name: SYNTHETIC_ID })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Back to datasets' })).toBeVisible();

  await page.getByRole('button', { name: 'Back to datasets' }).click();
  await expect(page.getByText('Showing 1 of 4')).toBeVisible();
  // Filters survive the round trip.
  await expect(page.getByPlaceholder('Search plate-IFU or MaNGA ID')).toHaveValue('99999');
});

test('sorts by redshift', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'z', exact: true }).click();
  await page.getByRole('button', { name: /^z ▲$/ }).click();
  const first = page.getByRole('row').nth(1);
  await expect(first).toContainText('10002-3701');
});

test('deep links work and unknown datasets explain themselves', async ({ page }) => {
  await page.goto(`/#/dataset/${SYNTHETIC_ID}`);
  await expect(page.getByRole('heading', { name: SYNTHETIC_ID })).toBeVisible();
  await page.getByRole('button', { name: 'Back to datasets' }).click();
  await expect(page).toHaveURL(/#\/$/);
  await page.goto('/#/dataset/1-1');
  await expect(page.getByText(/No dataset named/)).toBeVisible();
});
