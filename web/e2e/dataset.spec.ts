import { expect, SYNTHETIC_ID, test } from './fixtures';

test('fetches, explores and analyzes a dataset', async ({ page }) => {
  await page.goto(`/#/dataset/${SYNTHETIC_ID}`);
  await page.getByRole('button', { name: /^Fetch/ }).click();
  await expect(page.getByText('cached', { exact: true })).toBeVisible({ timeout: 30_000 });

  // Explorer: the stack appears with a channel near redshifted Hα selected.
  const strip = page.getByTestId('spectrum-strip');
  await expect(strip).toBeVisible({ timeout: 30_000 });
  const selected = page.getByTestId('selected-channel');
  await expect(selected).toContainText('λ 676');

  // Hovering shows the cursor label (drawn on canvas; check the ARIA state
  // and that clicking selects the hovered channel).
  await strip.scrollIntoViewIfNeeded();
  const box = (await strip.boundingBox())!;
  await page.mouse.move(box.x + box.width * 0.3, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.up();
  const before = await strip.getAttribute('aria-valuenow');
  await expect(selected).not.toContainText('λ 676');

  // Keyboard stepping.
  await strip.focus();
  await page.keyboard.press('ArrowRight');
  await expect(strip).toHaveAttribute('aria-valuenow', String(Number(before) + 1));

  // The slice canvas has image content.
  const painted = await page.getByTestId('slice-canvas').evaluate((c: HTMLCanvasElement) => {
    const d = c.getContext('2d')!.getImageData(0, 0, c.width, c.height).data;
    let n = 0;
    for (let i = 3; i < d.length; i += 4) if (d[i]! > 0) n++;
    return n;
  });
  expect(painted).toBeGreaterThan(100);

  // Drag-to-zoom narrows the view.
  await page.mouse.move(box.x + box.width * 0.4, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * 0.6, box.y + box.height / 2, { steps: 5 });
  await page.mouse.up();
  const end = Number(await strip.getAttribute('data-view-end'));
  const start = Number(await strip.getAttribute('data-view-start'));
  expect(end - start).toBeLessThan(200);
  await strip.dblclick();
  await expect(strip).toHaveAttribute('data-view-start', '0');

  // Rotation analysis.
  await page.getByRole('button', { name: 'Run rotation fit' }).click();
  await expect(page.getByTestId('fit-status')).toContainText('Fit succeeded', { timeout: 30_000 });
  const results = page.getByTestId('rotation-results');
  await expect(results).toContainText('Kinematic PA');
  await expect(results).toContainText('Rotation-plane normal');
  await expect(page.getByRole('combobox', { name: 'Layer' })).toHaveValue('velocity');

  // Results and cache survive a reload.
  await page.reload();
  await expect(page.getByTestId('fit-status')).toContainText('Fit succeeded', { timeout: 30_000 });
  await page.getByRole('button', { name: /^Cache:/ }).click();
  const dialog = page.getByRole('dialog', { name: 'Manage cache' });
  await expect(dialog).toContainText(SYNTHETIC_ID);
  await dialog.getByRole('button', { name: `Remove ${SYNTHETIC_ID} from cache` }).click();
  await expect(page.getByRole('button', { name: /^Fetch/ })).toBeVisible();
});

test('reports a missing cube', async ({ page }) => {
  await page.goto('/#/dataset/10001-12701');
  await page.getByRole('button', { name: /^Fetch/ }).click();
  await expect(page.getByRole('alert')).toContainText('no cube at this address');
});
