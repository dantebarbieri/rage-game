import { expect, test, type Page } from '@playwright/test';
import { axe } from './axe';
import { BOTS, CHALLENGES, deal, lastOfActions, main, moment, numberCard, openSave, prepare, settings, step, strip, settled, tapCard, YOU } from './helpers';
import type { RuleOptions } from '../src/types';

const over = (page: Page) => page.getByRole('button', { name: 'Play again' });

/** Plays on until the game is over, or until something is so. */
async function play(page: Page, until: () => Promise<boolean> = () => over(page).isVisible()) {
  while (!(await until())) {
    const next = page.getByRole('button', { name: /^Deal round/ });
    if (await next.isVisible()) await next.click();
    else if (!(await step(page))) await page.waitForTimeout(20);
  }
}

test('a whole game, its scores and its replay', async ({ page }) => {
  test.setTimeout(240_000);
  await prepare(page, {}, [YOU, ...BOTS.slice(0, 3)]);
  await deal(page);
  await expect(page.locator('.hand-card')).toHaveCount(10);
  await play(page);
  await expect(page.getByRole('heading', { name: /wins?!?$|share the win/ })).toBeVisible();
  const table = page.getByRole('table');
  await expect(table.getByRole('row')).toHaveCount(12);
  await axe(page, 'the end');

  await page.getByRole('button', { name: 'Watch the replay' }).click();
  await expect(page.getByRole('heading', { name: 'Replay' })).toBeVisible();
  await page.getByRole('slider').fill('30');
  await expect(page.getByRole('region', { name: /hand$/ })).toHaveCount(4);
  await axe(page, 'the replay');
  await page.getByRole('button', { name: 'Review decisions' }).click();
  await expect(page.getByText(/Single-game Elo/)).toBeVisible();
  await expect(page.getByText(/Deal luck/)).toBeVisible();
  const filters = page.getByRole('group', { name: 'Filter decisions' });
  const category = filters.getByRole('button', { name: /^(?!All )\w+ ([2-9]|\d{2,})$/ }).first();
  const count = Number((await category.getAttribute('aria-label'))!.split(' ').at(-1));
  await category.click();
  const links = page.getByRole('button', { name: /^See move / });
  await expect(links).toHaveCount(count);
  const positions = (await links.allTextContents()).map(s => String(Number(s.slice(9)) - 1));
  await links.first().click();
  await expect(page.getByRole('region', { name: /hand$/ })).toHaveCount(1);
  await expect(page.getByRole('slider')).toHaveValue(positions[0]);
  await page.getByRole('button', { name: 'Next insight' }).click();
  await expect(page.getByRole('slider')).toHaveValue(positions[1]);
  await page.getByRole('button', { name: 'Previous insight' }).click();
  await expect(page.getByRole('slider')).toHaveValue(positions[0]);
  await page.getByLabel('See the game as').selectOption('');
  await expect(page.getByRole('region', { name: 'Replay insights' })).toHaveCount(0);
});

const OTHERS: [string, Partial<RuleOptions>, string[]][] = [
  ['classic scoring', { scoring: 'classic' }, ['Classic']],
  ['action cards any time, and Change to choose', { action_cards: 'any_time', change_rage: 'choose' }, ['Any time', 'Choose']],
  ['challenges', CHALLENGES, ['Challenges']],
  [
    'everything different',
    { ruleset: 'challenges', scoring: 'classic', action_cards: 'any_time', change_rage: 'choose', action_tricks: 'nobody' },
    ['Challenges', 'Classic', 'Any time', 'Choose', 'Nobody wins'],
  ],
];
for (const [name, rules, labels] of OTHERS) {
  test(`a whole game with ${name}, set up by hand`, async ({ page }) => {
    test.setTimeout(300_000);
    await prepare(page, {}, [YOU, ...BOTS.slice(0, 2)]);
    await page.goto('./play');
    await page.getByText('More options').click();
    for (const label of labels) await page.getByText(label, { exact: true }).click();
    await page.getByRole('button', { name: 'Deal the cards' }).click();
    await page.waitForURL(/\/play\/.+/);
    const saved = await page.evaluate(() => JSON.stringify({ ...localStorage }));
    for (const value of Object.values(rules)) expect(saved).toContain(value);
    await play(page);
    await expect(page.getByRole('heading', { name: /wins?!?$|share the win/ })).toBeVisible();
  });
}

test('whoever bids sees who starts and when they play', async ({ page }) => {
  await settings(page, { speed: 'slow', wait: true });
  for (const [leader, words, places] of [
    [0, 'You start.', ['Plays 2nd', 'Plays 3rd', 'Plays last', 'Starts']],
    [2, 'Leo starts. You play second to last.', ['Plays last', 'Starts', 'Plays 2nd', 'Plays 3rd']],
    [1, 'Mia starts. You play last.', ['Starts', 'Plays 2nd', 'Plays 3rd', 'Plays last']],
  ] as const) {
    await openSave(page, moment({}, [YOU, ...BOTS.slice(0, 3)], (v) => v.phase === 'bid' && v.current_player === 0 && v.leader === leader));
    await expect(strip(page).getByRole('status')).toContainText(words);
    await expect(page.locator('[data-part=place]')).toHaveText(places);
    // An arrow leads on from everyone but the last.
    await expect(page.locator('[data-seat]:not(:has([data-part=next]))')).toHaveAttribute('data-seat', String((leader + 3) % 4));
    await axe(page, 'a bid');
  }
  // Those who wait for others to bid see it too.
  await openSave(page, moment({}, [YOU, ...BOTS.slice(0, 3)], (v) => v.phase === 'bid' && v.current_player === 0 && v.leader === 0));
  await expect(main(page, 'Bid')).toBeVisible();
  expect(await step(page)).toBe(true);
  await expect(strip(page)).toContainText('is choosing a bid');
  await expect(strip(page)).toContainText('You start.');
});

test('a card that is not allowed says why, and two taps play one that is', async ({ page }) => {
  await settings(page, { speed: 'slow', wait: true });
  await openSave(
    page,
    moment({}, [YOU, ...BOTS.slice(0, 3)], (v) => v.phase === 'play' && v.current_player === 0 && !!v.led && v.choices.length < 4 && v.hand!.length > 7 && v.choices.some((c) => /^\d/.test(c.card))),
  );
  const blocked = page.locator('.hand-card[data-state=blocked]');
  await expect(blocked.first()).toBeVisible();
  const cards = await page.locator('.hand-card').count();
  await blocked.first().click({ position: { x: 12, y: 24 } });
  await expect(strip(page)).toContainText(/You have (\w+), so you must play \1\./);
  await expect(main(page, 'Play')).toHaveCount(0);
  await expect(page.locator('.hand-card')).toHaveCount(cards);

  const code = await numberCard(page, 'playable');
  const card = page.locator(`.hand-card[data-card="${code}"]`);
  await tapCard(page, code);
  await expect(card).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('.hand-card')).toHaveCount(cards);
  await axe(page, 'a turn');
  await main(page, 'Play').click();
  await expect(page.locator('.hand-card')).toHaveCount(cards - 1);
});

test('a finished trick stays until it is tapped', async ({ page }) => {
  await settings(page, { speed: 'fast', wait: true });
  await openSave(
    page,
    moment({}, [YOU, ...BOTS.slice(0, 3)], (v) => v.phase === 'play' && v.round === 0 && v.current_player === 0 && v.trick.length === 3 && v.choices.some((c) => c.legal && /^\d/.test(c.card))),
  );
  const code = await numberCard(page, 'playable');
  await tapCard(page, code);
  await main(page, 'Play').click();
  await expect(strip(page)).toContainText(/wins? the trick/);
  await page.waitForTimeout(1500);
  await expect(page.locator('[data-seat]').getByRole('img')).toHaveCount(4);
  await expect(page.getByText('Won the trick')).toHaveCount(1);
  await page.locator('[data-part=seats] [data-seat]').first().click();
  await expect(page.getByText('Won the trick')).toHaveCount(0);
});

for (const [action_tricks, title, why] of [
  ['first_card', /wins? the trick/, 'Only action cards, so the first card wins.'],
  ['nobody', 'Nobody wins the trick', 'Only action cards, so they are discarded.'],
] as const) {
  test(`a trick of action cards says what becomes of it: ${action_tricks}`, async ({ page }) => {
    await settings(page, { speed: 'slow', wait: true });
    await openSave(page, lastOfActions({ action_tricks }, [YOU, ...BOTS.slice(0, 3)]));
    const code = (await page.locator('.hand-card[data-card=Out], .hand-card[data-card=Bonus], .hand-card[data-card=Mad], .hand-card[data-card=Change]').first().getAttribute('data-card'))!;
    await tapCard(page, code);
    await main(page, 'Play').click();
    await expect(strip(page)).toContainText(title);
    await expect(strip(page)).toContainText(why);
    await expect(page.getByText('Won the trick')).toHaveCount(action_tricks === 'nobody' ? 0 : 1);
    await axe(page, 'a trick of action cards');
    await page.getByRole('button', { name: 'This round so far' }).click();
    await expect(page.getByRole('dialog')).toContainText(why);
    await expect(page.getByRole('dialog').getByText(/, won by nobody$/)).toHaveCount(action_tricks === 'nobody' ? 1 : 0);
  });
}

test('a Wild asks for a color, then offers the two numbers it can be', async ({ page }) => {
  await settings(page, { speed: 'slow', wait: true });
  const save = moment({}, [YOU, ...BOTS.slice(0, 3)], (v) => v.phase === 'play' && v.trick.length > 0 && v.choices.some((c) => c.card === 'Wild' && c.named?.color === 'blue'));
  await openSave(page, save);
  await tapCard(page, 'Wild');
  await main(page, 'Choose').click();
  const dialog = page.getByRole('dialog');
  await expect(dialog.locator('input')).toHaveCount(0);
  await axe(page, 'the colors');
  await dialog.getByRole('button', { name: /^Blue/ }).click();
  await expect(dialog.getByRole('button', { name: /^High: blue 1[67]/ })).toBeVisible();
  await axe(page, 'the numbers');
  await dialog.getByRole('button', { name: 'Back' }).click();
  await dialog.getByRole('button', { name: /^Blue/ }).click();
  await dialog.getByRole('button', { name: /^Low: blue -[12]/ }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.locator('[data-seat="0"]').getByRole('img', { name: /blue minus [12]/i })).toBeVisible();
});

test('a Change lets its player pick the trump, if so set', async ({ page }) => {
  await settings(page, { speed: 'slow', wait: true });
  const save = moment({ change_rage: 'choose' }, [YOU, ...BOTS.slice(0, 3)], (v) => v.phase === 'play' && !!v.trump && v.choices.some((c) => c.card === 'Change'));
  await openSave(page, save);
  await tapCard(page, 'Change');
  await main(page, 'Choose').click();
  const colors = page.getByRole('dialog').locator('button').filter({ hasText: /^(Red|Orange|Yellow|Green|Blue|Purple)$/ });
  await expect(colors).toHaveCount(5);
  const color = (await colors.first().textContent())!.toLowerCase();
  await colors.first().click();
  await expect(page.locator('[data-part=news]')).toContainText(`Trump is now ${color}`);
  // It must not cover anyone's card.
  await settled(page);
  const bottom = await page.locator('[data-part=news]').evaluate((el) => el.getBoundingClientRect().bottom);
  expect(bottom).toBeLessThanOrEqual((await page.locator('[data-part=seats]').boundingBox())!.y);
  await expect(page.locator('[data-part=trump]')).toContainText(color, { ignoreCase: true });
});

test('a game goes on where it was left', async ({ page }) => {
  await prepare(page, {}, [YOU, ...BOTS.slice(0, 3)]);
  await deal(page);
  await play(page, async () => (await page.locator('.hand-card').count()) === 7);
  await page.reload();
  await expect(page.locator('.hand-card')).toHaveCount(7);
  await page.goto('./');
  await page.getByRole('link', { name: 'Continue round 1' }).click();
  await expect(page.locator('.hand-card')).toHaveCount(7);
});

test('two people share a device without seeing each other’s cards', async ({ page }) => {
  await prepare(page, {}, [{ name: 'Ann', strategy: null }, { name: 'Bo', strategy: null }]);
  await deal(page);
  const cover = page.getByRole('dialog', { name: /^Pass the device to/ });
  const seen: string[] = [];
  for (let i = 0; i < 2; i += 1) {
    await expect(cover).toBeVisible();
    await expect(page.locator('.hand-card')).toHaveCount(0);
    await axe(page, 'handing over');
    await cover.getByRole('button').click();
    await expect(page.locator('.hand-card')).toHaveCount(10);
    seen.push((await page.locator('.hand-card').evaluateAll((els) => els.map((e) => (e as HTMLElement).dataset.card))).join());
    await step(page);
  }
  expect(seen[0]).not.toBe(seen[1]);
  await expect(cover).toBeVisible();
});

test('the pages have no accessibility problems', async ({ page }) => {
  for (const colorScheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme });
    for (const path of ['./', './play', './rules', './simulator', './replay', './online']) {
      await page.goto(path);
      await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
      await axe(page, `${path}, ${colorScheme}`);
    }
  }
});
