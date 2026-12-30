import { expect, test, type Page } from '@playwright/test';
import { signIn } from './accounts-stub';
import { audit } from './audit';
import { BOTS, deal, prepare, step, YOU } from './helpers';

test('a guest learns that rated games need a saved account before trying one', async ({ page }) => {
  const service = await signIn(page, 'guest');
  await page.goto('/online');
  const match = page.getByRole('region', { name: 'Find a match' });
  const find = match.getByRole('button', { name: 'Find players' });
  await expect(find).toBeEnabled();
  await match.getByText('Rated', { exact: true }).click();
  await expect(match.getByText(/Rated games need a saved account/)).toBeVisible();
  await expect(find).toHaveCount(0);
  await expect(match.getByRole('link', { name: 'Save account' })).toHaveAttribute('href', /\/login\?op=upgrade/);
  expect(service.queued).toBeNull();
  await match.getByText('Casual', { exact: true }).click();
  await find.click();
  await expect(page.getByText('Looking for players…')).toBeVisible();
});

test('a refused rated game says why', async ({ page }) => {
  const service = await signIn(page);
  service.refuse = true;
  await page.goto('/online');
  const match = page.getByRole('region', { name: 'Find a match' });
  await match.getByText('Rated', { exact: true }).click();
  await match.getByRole('button', { name: 'Find players' }).click();
  await expect(match.getByRole('alert')).toContainText('They need a saved account');
});

async function finish(page: Page) {
  const again = page.getByRole('button', { name: 'Play again' });
  while (!(await again.isVisible())) {
    const next = page.getByRole('button', { name: /^Deal round/ });
    if (await next.isVisible()) await next.click();
    else await step(page);
  }
}

for (const late of [false, true]) {
  const when = late ? ' even if it ends before the account connects' : '';
  test(`a finished game against a bot goes to the account’s history${when}`, async ({ page }) => {
    test.setTimeout(120_000);
    const service = await signIn(page);
    service.up = !late;
    await prepare(page, {}, [YOU, BOTS[0]]);
    await deal(page);
    await finish(page);
    if (late) {
      expect(service.saved).toHaveLength(0);
      service.up = true;
      await page.goto('/');
      const ask = page.getByText('Add the game finished here to your history?');
      await expect(ask).toBeVisible();
      expect(service.saved).toHaveLength(0);
      await page.getByRole('button', { name: 'Add', exact: true }).click();
      await expect(ask).toHaveCount(0);
    }
    await expect.poll(() => service.saved.length).toBe(1);
    expect(service.saved[0]).toMatchObject({ schema: 1, human_seat: 0, record: { rules: { ruleset: 'fair_play' } } });
  });
}

test('a game that ends after the connection was lost is sent once it is back', async ({ page }) => {
  test.setTimeout(120_000);
  const service = await signIn(page);
  service.seconds = 100;
  await page.goto('/online');
  await expect(page.getByText('Robin')).toBeVisible();
  await prepare(page, {}, [YOU, BOTS[0]]);
  await deal(page);
  service.up = false;
  await finish(page);
  const note = page.getByText('This game is waiting to be added to your history.');
  await expect(note).toBeVisible();
  await note.scrollIntoViewIfNeeded();
  expect((await page.evaluate(audit)).filter((f) => f.what.includes('This game is waiting'))).toEqual([]);
  expect(service.saved).toHaveLength(0);

  service.up = true;
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await expect.poll(() => service.saved.length).toBe(1);
  await expect(note).toHaveCount(0);
});

test('nobody waits long for accounts that cannot be reached', async ({ page, context }) => {
  const other = await context.newPage();
  for (const p of [page, other]) (await signIn(p)).up = false;
  await page.addInitScript(() => localStorage.setItem('rage.name', 'Ann'));
  await page.goto('/online');
  await page.getByRole('button', { name: 'Start a table' }).click();
  await page.waitForURL(/\/rooms\/.+/, { timeout: 10_000 });
  await other.addInitScript(() => localStorage.removeItem('rage.rooms'));
  await other.goto(page.url());
  await other.getByRole('button', { name: 'Take a seat' }).click({ timeout: 10_000 });
  await expect(other.getByText('(you)')).toBeVisible({ timeout: 10_000 });
});
