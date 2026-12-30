import { expect, test, type Page } from '@playwright/test';
import { caughtCost } from '../src/lib/challenge-values';
import { axe } from './axe';
import { accusation, BOTS, CARELESS, CHALLENGES, cardInHand, challengeValues, LIARS, main, moment, numberCard, openSave, settings, strip, suspicion, tapCard, YOU } from './helpers';

const values = challengeValues();
const news = (page: Page) => page.locator('[data-part=news]');
const answer = (page: Page) => page.getByRole('group', { name: 'Your answer' });
/** A player's points from challenges in this round, as the score sheet has them. */
async function changes(page: Page) {
  await page.getByRole('button', { name: 'Scores' }).click();
  const cells = page.getByRole('dialog').getByRole('row', { name: /^Now/ }).getByRole('cell');
  const all = (await cells.allTextContents()).map(Number);
  await page.getByRole('button', { name: 'Close' }).click();
  return all;
}
async function challenge(page: Page) {
  const button = page.getByRole('button', { name: /^Challenge / });
  const who = /^Challenge (\w+),/.exec((await button.getAttribute('aria-label'))!)![1];
  await button.click();
  const dialog = page.getByRole('dialog', { name: `Challenge ${who}?` });
  await expect(dialog).toContainText(`Right: +${values.right}`);
  await expect(dialog).toContainText(`Wrong: -${values.wrong} for you, but you have seen the hand`);
  await axe(page, 'before a challenge');
  await dialog.getByRole('button', { name: 'Challenge' }).click();
  return who;
}

test.beforeEach(({ page }) => settings(page, { speed: 'normal', wait: true }));

for (const outcome of ['caught', 'wrong'] as const) {
  test(`a challenged bot shows its hand and was ${outcome === 'caught' ? 'lying' : 'honest'}`, async ({ page }) => {
    await openSave(page, suspicion([YOU, ...LIARS], outcome));
    const who = await challenge(page);
    const shown = page.getByRole('dialog', { name: `${who}'s hand` });
    await expect(shown).toBeVisible();
    await expect(shown).toContainText(outcome === 'caught' ? `${who} was caught` : 'You were wrong');
    const cards = await shown.getByRole('listitem').count();
    expect(cards).toBeGreaterThan(0);
    await axe(page, 'the shown hand');
    await shown.getByRole('button', { name: 'Go on' }).click();
    const [mine, ...others] = await changes(page);
    expect(mine).toBe(outcome === 'caught' ? values.right : -values.wrong);
    expect(others.reduce((a, b) => a + b, 0)).toBe(outcome === 'caught' ? -values.shown : 0);

    // It can be opened again, for the rest of the round.
    await page.getByRole('button', { name: `See ${who}'s hand again` }).click();
    await expect(shown).toBeVisible();
  });
}

test('a challenged bot gives in, and its hand stays hidden', async ({ page }) => {
  await openSave(page, suspicion([YOU, ...CARELESS], 'gave_in'));
  const who = await challenge(page);
  await expect(news(page)).toContainText(`${who} gave in`);
  await expect(news(page)).not.toContainText(/rules|allowed|legal/);
  await expect(page.getByRole('button', { name: /hand again$/ })).toHaveCount(0);
  const [mine, ...others] = await changes(page);
  expect(mine).toBe(values.right);
  expect(others.reduce((a, b) => a + b, 0)).toBe(-values.gave_in);
  await page.getByRole('button', { name: 'This round so far' }).click();
  await expect(page.getByRole('dialog')).toContainText(`${who} gave in`);
  await expect(page.getByRole('dialog')).not.toContainText(/broke|allowed/);
});

for (const [legal, show] of [[true, true], [true, false], [false, true], [false, false]]) {
  test(`you are challenged for ${legal ? 'an allowed' : 'an illegal'} card and ${show ? 'show your hand' : 'give in'}`, async ({ page }) => {
    await openSave(page, accusation([YOU, ...BOTS.slice(0, 3)], legal));
    await expect(strip(page)).toContainText(/challenges your card/);
    await expect(strip(page)).toContainText(legal ? 'That was allowed.' : 'That broke the rules.');
    const by = /^(\w+) challenges/.exec((await strip(page).textContent())!)![1];
    const options = answer(page).getByRole('button');
    await expect(options.first()).toContainText(
      legal ? `You lose nothing. Only ${by} sees it, and loses ${values.wrong}.` : `You lose ${values.shown}. Only ${by} sees it.`,
    );
    await expect(options.last()).toContainText(`You lose ${values.gave_in}. Your hand stays hidden.`);
    await axe(page, 'answering');
    await options[show ? 'first' : 'last']().click();
    const safe = legal && show;
    if (!safe) {
      await expect(strip(page)).toContainText('Pick another card');
      await expect(strip(page)).toContainText(show ? 'You were caught.' : 'You gave in.');
      // Only cards that are allowed can replace it.
      await expect(page.getByRole('button', { name: 'Play it anyway' })).toHaveCount(0);
      const card = page.locator('.hand-card[data-state=playable]').first();
      await card.click({ position: { x: 12, y: 24 } });
      await expect(main(page, /^(Play|Choose)$/)).toBeVisible();
    } else {
      await expect(answer(page)).toHaveCount(0);
      await expect(news(page)).toContainText(`${by} was wrong`);
    }
    const [mine, ...others] = await changes(page);
    expect(mine).toBe(safe ? 0 : show ? -values.shown : -values.gave_in);
    expect(others.reduce((a, b) => a + b, 0)).toBe(safe ? -values.wrong : values.right);
  });
}

test('a card against the rules needs a second yes, which only its player sees', async ({ page }) => {
  await openSave(
    page,
    moment(CHALLENGES, [YOU, ...BOTS.slice(0, 3)], (v) => v.phase === 'play' && v.current_player === 0 && v.round === 0 && v.choices.some((c) => !c.legal && /^\d/.test(c.card))),
  );
  const code = await numberCard(page, 'blocked');
  const cards = await page.locator('.hand-card').count();
  await tapCard(page, code);
  await main(page, 'Play').click();
  const warning = page.getByRole('dialog', { name: 'This breaks the rules' });
  await expect(warning).toContainText(`If someone challenges, you lose ${caughtCost(values)} points.`);
  await axe(page, 'the warning');
  await warning.getByRole('button', { name: 'Pick another card' }).click();
  await expect(page.locator('.hand-card')).toHaveCount(cards);
  await expect(cardInHand(page, code)).toBeVisible();
  await tapCard(page, code);
  if (await main(page, 'Play').isHidden()) await tapCard(page, code);
  await main(page, 'Play').click();
  await warning.getByRole('button', { name: 'Play it anyway' }).click();
  await expect(page.locator('.hand-card')).toHaveCount(cards - 1);
  await expect(page.locator('[data-seat="0"]')).not.toContainText(/rules|illegal/);
});

test('after the last card there is time to challenge, or to pass', async ({ page }) => {
  await openSave(
    page,
    moment(CHALLENGES, [YOU, ...BOTS.slice(0, 3)], (v) => v.phase === 'challenge_window' && v.round === 0 && v.can_challenge.length > 0),
  );
  await expect(strip(page)).toContainText('Challenge a card?');
  await expect(page.getByRole('timer')).toBeVisible();
  await axe(page, 'the pause');
  await main(page, 'Pass').click();
  await expect(strip(page)).toContainText(/wins? the trick/);
});

test('on a shared device only the challenger sees the hand', async ({ page }) => {
  const people = [{ name: 'Ann', strategy: null }, { name: 'Bo', strategy: null }];
  // Seat 0 follows its rule, so look for a moment in which seat 1, a bot for now, was just suspicious.
  const save = moment(CHALLENGES, [people[0], { name: 'Bo', strategy: 'Steady' }], (v) => v.phase === 'challenge_window' && v.can_challenge.includes(1));
  await openSave(page, JSON.stringify({ ...JSON.parse(save), seats: people }));
  const cover = page.getByRole('dialog', { name: /^Pass the device to/ });
  await page.getByRole('button', { name: /^Challenge Bo/ }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Ann challenges' }).click();
  await expect(cover).toContainText('Bo');
  await expect(cover).toContainText('Ann challenges your card.');
  await cover.getByRole('button').click();
  await answer(page).getByRole('button', { name: /^Show/ }).click();
  await expect(cover).toContainText('Bo shows a hand that only you may see.');
  await expect(page.getByRole('dialog', { name: "Bo's hand" })).toHaveCount(0);
  await cover.getByRole('button').click();
  await expect(page.getByRole('dialog', { name: "Bo's hand" })).toBeVisible();
});
