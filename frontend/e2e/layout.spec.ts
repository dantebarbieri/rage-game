import { expect, test, type Page } from '@playwright/test';
import { audit } from './audit';
import { accusation, BOTS, CHALLENGES, lastOfActions, LIARS, main, moment, openSave, settings, suspicion, tapCard, YOU } from './helpers';

// The smallest phone, a usual one on its side, and one with a notch on its side and upright.
const SIZES = [
  { width: 320, height: 568, inset: [0, 0, 0, 0] },
  { width: 667, height: 375, inset: [0, 0, 0, 0] },
  { width: 844, height: 390, inset: [0, 59, 21, 59] },
  { width: 390, height: 844, inset: [59, 0, 34, 0] },
  { width: 390, height: 660, inset: [0, 0, 0, 0] },
  { width: 820, height: 1180, inset: [0, 0, 0, 0] },
];

const LONG = ['Guest-8f3a21bc', 'Bartholomew-Longname', 'Alexandria_Whitmore1', 'WWWWWWWWWWWWWWWWWWWW'];
const crowd = [YOU, ...BOTS].map((seat, i) => ({ ...seat, name: LONG[i] ?? seat.name }));

test.beforeEach(({}, { project }) => {
  test.skip(project.name.startsWith('desktop'), 'Only for phones');
});

/** Turns one page through every size, as turning a phone does, and lists what is wrong. */
async function findings(page: Page) {
  const all: string[] = [];
  for (const { width, height, inset } of SIZES) {
    await page.setViewportSize({ width, height });
    await page.evaluate(
      (px) =>
        ['top', 'right', 'bottom', 'left'].forEach((side, i) =>
          document.documentElement.style.setProperty(`--inset-${side}`, `${px[i]}px`),
        ),
      inset,
    );
    // Cards slide to their new places, late on a slow machine. Only what stays wrong counts.
    let found = await page.evaluate(audit);
    for (let i = 0; i < 25 && (i < 2 || found.length); i++) {
      await page.waitForTimeout(200);
      found = await page.evaluate(audit);
    }
    for (const f of found) all.push(`${width}x${height} ${f.kind}: ${f.what}, ${f.detail}`);
  }
  return all;
}

for (const players of [2, 4, 8]) {
  test(`bidding, playing and the scores fit every phone with ${players} players`, async ({ page }) => {
    test.setTimeout(240_000);
    await settings(page, { speed: 'slow', wait: true });
    const seats = crowd.slice(0, players);
    // The viewer starts, the longest name does, or the viewer has the longest words.
    for (const leader of new Set([0, Math.min(3, players - 1), Math.min(2, players - 1)])) {
      await openSave(page, moment({}, seats, (v) => v.phase === 'bid' && v.round === 0 && v.current_player === 0 && v.leader === leader));
      await expect(page.locator(`[data-seat="${leader}"] [data-part=place]`)).toHaveText('Starts');
      await page.getByRole('button', { name: 'Bid 10', exact: true }).click();
      expect(await findings(page), `bidding, ${leader} starts`).toEqual([]);
    }

    const full = (hand: number) =>
      moment({}, seats, (v) => v.phase === 'play' && v.current_player === 0 && v.hand!.length === hand && v.trick.length === players - 1);
    await openSave(page, full(10));
    await page.locator('.hand-card[data-state=playable]').first().click({ position: { x: 12, y: 24 } });
    expect(await findings(page), 'playing').toEqual([]);

    await page.getByRole('button', { name: 'Scores' }).click();
    await expect(page.getByRole('dialog')).toBeVisible();
    await expect(page.getByRole('list', { name: 'Bots at this table' }).getByRole('listitem')).toHaveCount(players - 1);
    expect(await findings(page), 'scores').toEqual([]);
    await page.getByRole('button', { name: 'Close' }).click();
    await page.getByRole('button', { name: 'Options' }).click();
    expect(await findings(page), 'options').toEqual([]);

    await openSave(page, moment({}, seats, (v) => v.phase === 'play' && v.round === 9 && v.current_player === 0 && v.trick.length === players - 1));
    await tapCard(page, (await page.locator('.hand-card').getAttribute('data-card'))!);
    await main(page, /^(Play|Choose)$/).click();
    if (await page.getByRole('dialog').isVisible()) {
      await page.getByRole('dialog').locator('button').filter({ hasText: /^(Red|Blue|High)/ }).first().click();
      const high = page.getByRole('button', { name: /^High/ });
      if (await high.isVisible()) await high.click();
    }
    await main(page, 'Go on').click();
    await expect(page.getByRole('heading', { name: /win/ })).toBeVisible();
    expect(await findings(page), 'the end').toEqual([]);
  });
}

test('the challenge screens fit every phone', async ({ page }) => {
  test.setTimeout(240_000);
  await settings(page, { speed: 'slow', wait: true });
  await openSave(
    page,
    moment(CHALLENGES, crowd, (v) => v.phase === 'challenge_window' && v.round < 2 && v.can_challenge.length > 1),
  );
  await expect(main(page, 'Pass')).toBeVisible();
  await page.getByRole('button', { name: /^Challenge / }).first().click();
  expect(await findings(page), 'before a challenge').toEqual([]);

  await openSave(page, accusation(crowd, true));
  expect(await findings(page), 'answering').toEqual([]);

  await openSave(page, suspicion([YOU, ...LIARS], 'caught'));
  await page.getByRole('button', { name: /^Challenge / }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Challenge' }).click();
  await expect(page.getByRole('dialog', { name: /hand$/ })).toBeVisible();
  expect(await findings(page), 'a shown hand').toEqual([]);
  await page.getByRole('button', { name: 'Go on' }).click();
  expect(await findings(page), 'after it').toEqual([]);
});

for (const action_tricks of ['first_card', 'nobody'] as const) {
  test(`a trick of action cards fits every phone: ${action_tricks}`, async ({ page }) => {
    test.setTimeout(120_000);
    await settings(page, { speed: 'slow', wait: true });
    await openSave(page, moment({ action_tricks }, crowd, (v) => v.phase === 'bid' && v.round === 0 && v.current_player === 0 && v.leader === 3));
    expect(await findings(page), 'bidding').toEqual([]);
    await openSave(page, lastOfActions({ action_tricks }, crowd.slice(0, 4)));
    await page.locator('.hand-card[data-card=Out], .hand-card[data-card=Bonus], .hand-card[data-card=Mad], .hand-card[data-card=Change]').first().click({ position: { x: 12, y: 24 } });
    await main(page, 'Play').click();
    await expect(page.getByText(/^Only action cards/).first()).toBeVisible();
    expect(await findings(page), 'its end').toEqual([]);
  });
}

test('the Wild fits every phone', async ({ page }) => {
  await settings(page, { speed: 'slow', wait: true });
  await openSave(
    page,
    moment({}, crowd.slice(0, 4), (v) => v.phase === 'play' && v.choices.some((c) => c.card === 'Wild' && c.named?.color !== v.led)),
  );
  await tapCard(page, 'Wild');
  await main(page, 'Choose').click();
  expect(await findings(page)).toEqual([]);
  await page.getByRole('dialog').getByRole('button', { name: /^Red/ }).click();
  await expect(page.getByRole('button', { name: /^High: red/ })).toBeVisible();
  expect(await findings(page)).toEqual([]);
});

test('trump, the led color and what the trick is worth share one line', async ({ page }) => {
  await settings(page, { speed: 'slow', wait: true });
  const long = ['orange', 'purple', 'yellow'];
  await openSave(
    page,
    moment(
      {},
      crowd.slice(0, 4),
      (v) =>
        v.phase === 'play' &&
        v.current_player === 0 &&
        v.trump !== v.led &&
        long.includes(v.trump!) &&
        long.includes(v.led!) &&
        v.trick.some((p) => p.card === 'Mad' || p.card === 'Bonus'),
    ),
  );
  await expect(page.getByRole('note', { name: /^Whoever wins this trick (gets|loses) \d+ points/ })).toHaveText(/^Trick: [+-]\d+$/);
  expect(await findings(page)).toEqual([]);
  await page.setViewportSize({ width: 320, height: 568 });
  const tops = await page
    .locator('[data-part=trump], [data-part=led], [data-part=stakes]')
    .evaluateAll((parts) => parts.map((p) => p.getBoundingClientRect()).map((b) => Math.round(b.top + b.height / 2)));
  expect(tops).toHaveLength(3);
  expect(Math.max(...tops) - Math.min(...tops)).toBeLessThan(6);
});

for (const path of ['./', './play', './online', './rules', './simulator', './replay', './party/broken']) {
  test(`${path} fits every phone`, async ({ page }) => {
    await page.goto(path);
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
    expect(await findings(page)).toEqual([]);
  });
}

for (const players of [2, 8]) {
  test(`a scorecard with challenges fits every phone with ${players} players`, async ({ page }) => {
    test.setTimeout(120_000);
    const seats = crowd.slice(0, players).map(({ name }, i) => ({ seatId: `s${i + 1}`, name }));
    const entry = { bid: 10, tricks: 10, bonus: 3, mad: 0, challenge: -50 };
    const full = {
      scores: Object.fromEntries(seats.map((s) => [s.seatId, -15])),
      entries: Object.fromEntries(seats.map((s) => [s.seatId, entry])),
    };
    const sheet = {
      version: 1, kind: 'manual', game: 'rage', id: 'x1', startedAt: '2026-12-31T20:00:00Z', finishedAt: null, result: null,
      players: seats, firstDealer: 0, details: CHALLENGES,
      rounds: Array.from({ length: 10 }, (_, r) => (r < 2 ? full : { scores: {}, entries: {} })),
    };
    await page.addInitScript((text) => localStorage.setItem('rage.scorecards', text), JSON.stringify([sheet]));
    await page.goto('scorecard/x1');
    await expect(page.getByRole('heading', { name: 'Round 3' })).toBeVisible();
    expect(await findings(page)).toEqual([]);
    await page.getByRole('button', { name: 'Round 1, done' }).click();
    expect(await findings(page)).toEqual([]);
  });
}
