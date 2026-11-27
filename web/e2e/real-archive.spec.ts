/**
 * Opt-in smoke test against the real SDSS archive through the Vite proxy:
 *
 *   REAL_ARCHIVE=1 REAL_IDS=8485-1901 pnpm exec playwright test real-archive
 *
 * Needs network access and the generated catalog (`cargo xtask catalog`).
 * Downloads each cube (39–212 MB) into the test browser's cache.
 */
import { expect, test } from '@playwright/test';

const ids = (process.env.REAL_IDS ?? '8485-1901').split(',');

test.skip(!process.env.REAL_ARCHIVE, 'set REAL_ARCHIVE=1 to run against data.sdss.org');

for (const id of ids) {
  test(`fetches, loads and fits ${id} from the archive`, async ({ page }) => {
    test.setTimeout(15 * 60_000);
    page.on('pageerror', (e) => console.log('pageerror:', e.message));
    await page.goto(`/#/dataset/${id}`);
    await page.getByRole('button', { name: /^Fetch/ }).click();
    const t0 = Date.now();
    await expect(page.getByText('cached', { exact: true })).toBeVisible({ timeout: 14 * 60_000 });
    const loaded = page.getByText(/loaded in [\d.]+ s/);
    await expect(loaded).toBeVisible({ timeout: 120_000 });
    console.log(`${id}: downloaded in ${((Date.now() - t0) / 1000).toFixed(0)} s; ${await loaded.textContent()}`);
    await page.getByRole('button', { name: 'Run rotation fit' }).click();
    const status = page.getByTestId('fit-status');
    await expect(status).toBeVisible({ timeout: 120_000 });
    console.log(`${id}: ${await status.textContent()}`);
    const results = page.getByTestId('rotation-results');
    if (await results.isVisible()) {
      for (const row of await results.getByRole('row').all()) console.log('   ', (await row.textContent())?.trim());
    }
    await page.screenshot({ path: `test-results/real-${id}.png`, fullPage: true });
  });
}
