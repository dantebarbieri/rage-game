import { expect, test } from '@playwright/test';

test.use({ serviceWorkers: 'allow' });

test('the app opens and simulates without a network', async ({ page, context, browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright cannot take WebKit offline with a service worker');
  await page.goto('./');
  await page.evaluate(async () => {
    await navigator.serviceWorker.ready;
  });
  await context.setOffline(true);
  await page.goto('./simulator');
  await page.getByLabel(/^Games/).fill('5');
  await page.getByRole('button', { name: 'Run' }).click();
  await expect(page.getByText(/^5 of 5 games/)).toBeVisible({ timeout: 15_000 });

  await page.goto('./play');
  await page.getByRole('button', { name: 'Deal the cards' }).click();
  await expect(page.getByText('Round 1 of 10')).toBeVisible();
  await expect(page.getByRole('group', { name: 'Your hand' }).getByRole('button')).toHaveCount(10);
});

test('party links always go to the network', async ({ page, context, browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright cannot take WebKit offline with a service worker');
  await page.goto('./');
  await page.evaluate(async () => {
    await navigator.serviceWorker.ready;
  });
  await page.reload();
  await context.setOffline(true);
  for (const path of ['./party/3f1c9a52-7a0e-4d53-9d9c-0f3f6f0f7a11', './api/meta'])
    await expect(page.goto(path)).rejects.toThrow(/ERR_INTERNET_DISCONNECTED/);
});
