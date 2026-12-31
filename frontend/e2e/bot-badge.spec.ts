import { expect, test, type Locator, type Page } from '@playwright/test';
import { axe } from './axe';
import { BOTS, CHALLENGES, LIARS, main, moment, openSave, settings, settled, suspicion, YOU, type TestSeat } from './helpers';

const bubble = (page: Page) => page.locator('[data-part=bot-bubble]');
const badges = (page: Page) => page.locator('[data-part=bot]');
const badge = (page: Page, name: string) => page.locator('[data-part=seats]').getByRole('button', { name: new RegExp(`^${name} is a bot: `) });
const press = (target: Locator) => (test.info().project.use.hasTouch ? target.tap() : target.click());
const slow = (page: Page) => settings(page, { speed: 'slow', wait: true });
const crowd = (n: number) => [YOU, ...BOTS.slice(0, n - 1)];
const bidding = (seats: TestSeat[]) => moment({}, seats, (v) => v.phase === 'bid' && v.round === 0 && v.current_player === 0);
const playing = (seats: TestSeat[]) =>
  moment({}, seats, (v) => v.phase === 'play' && v.current_player === 0 && v.hand!.length === 10 && v.trick.length === seats.length - 1);

/** What is wrong with the open bubble: past an edge, cut off, or under something. */
const misplaced = (page: Page) =>
  bubble(page).evaluate((el) => {
    const box = el.getBoundingClientRect();
    const inset = (side: string) => parseFloat(getComputedStyle(document.documentElement).getPropertyValue(`--inset-${side}`)) || 0;
    const wrong: string[] = [];
    if (box.left < inset('left') || box.right > innerWidth - inset('right')) wrong.push(`from ${box.left} to ${box.right}`);
    if (box.top < inset('top') || box.bottom > innerHeight - inset('bottom')) wrong.push(`down from ${box.top} to ${box.bottom}`);
    if (el.scrollHeight > el.clientHeight + 1) wrong.push('scrolls');
    for (const [x, y] of [[box.left + 5, box.top + 5], [box.right - 5, box.top + 5], [box.left + 5, box.bottom - 5], [box.right - 5, box.bottom - 5]])
      if (!el.contains(document.elementFromPoint(x, y))) wrong.push(`covered at ${x},${y}`);
    return wrong;
  });
const places = (page: Page) =>
  page.locator('[data-seat], .hand-card').evaluateAll((els) => els.map((el) => el.getBoundingClientRect()).map((b) => [b.x, b.y, b.width, b.height].map(Math.round).join()));

test('a tap opens it, and the same tap, another badge, the table or Escape closes it', async ({ page }) => {
  await slow(page);
  await openSave(page, playing(crowd(4)));
  const mia = badge(page, 'Mia');
  await expect(badges(page)).toHaveCount(3);
  await expect(mia).toHaveAccessibleName('Mia is a bot: Steady');
  await expect(mia).toHaveAttribute('aria-expanded', 'false');

  await press(mia);
  await expect(bubble(page)).toContainText(/^Steady.*rated about \d+\..*Bids what/);
  await expect(mia).toHaveAttribute('aria-expanded', 'true');
  expect(await mia.getAttribute('aria-controls')).toBe(await bubble(page).getAttribute('id'));
  // It is still there after everything that a tap sets off.
  await page.waitForTimeout(500);
  await expect(bubble(page)).toBeVisible();
  await axe(page, 'an open bubble');
  await press(mia);
  await expect(bubble(page)).toHaveCount(0);

  await press(mia);
  await press(badge(page, 'Leo'));
  await expect(bubble(page)).toHaveCount(1);
  await expect(bubble(page)).toContainText('Hothead');
  await press(page.getByText(/^Round 1/));
  await expect(bubble(page)).toHaveCount(0);

  await press(mia);
  await page.keyboard.press('Escape');
  await expect(bubble(page)).toHaveCount(0);

  // It is not in the way of the game.
  await press(mia);
  await page.locator('.hand-card[data-state=playable]').first().click({ position: { x: 12, y: 24 } });
  await expect(bubble(page)).toHaveCount(0);
  await expect(main(page, /^(Play|Choose)$/)).toBeVisible();
});

test('a tap on it does not skip the end of a trick', async ({ page }) => {
  await slow(page);
  await openSave(page, playing(crowd(4)));
  await page.locator('.hand-card[data-state=playable]:not([data-card=Wild], [data-card=Change])').first().click({ position: { x: 12, y: 24 } });
  await main(page, 'Play').click();
  await expect(main(page, 'Go on')).toBeVisible();
  await press(badge(page, 'Zoe'));
  await expect(bubble(page)).toBeVisible();
  await press(bubble(page));
  await page.waitForTimeout(900);
  await expect(main(page, 'Go on')).toBeVisible();
  await expect(bubble(page)).toBeVisible();
});

test('a mouse opens it by being there, and a click keeps it', async ({ page, hasTouch }) => {
  test.skip(hasTouch, 'desktop only');
  await slow(page);
  await openSave(page, playing(crowd(4)));
  const away = () => page.mouse.move(2, 2);
  await badge(page, 'Mia').hover();
  await expect(bubble(page)).toContainText('Steady');
  await bubble(page).hover();
  await page.waitForTimeout(400);
  await expect(bubble(page)).toBeVisible();
  await away();
  await expect(bubble(page)).toHaveCount(0);

  await badge(page, 'Mia').click();
  await away();
  await page.waitForTimeout(400);
  await expect(bubble(page)).toBeVisible();
  await badge(page, 'Leo').hover();
  await expect(bubble(page)).toHaveCount(1);
  await expect(bubble(page)).toContainText('Hothead');
  // Closed by a click, it stays closed while the mouse is still there.
  await badge(page, 'Leo').click();
  await badge(page, 'Leo').click();
  await expect(bubble(page)).toHaveCount(0);
  await badge(page, 'Leo').hover({ position: { x: 3, y: 12 } });
  await page.waitForTimeout(300);
  await expect(bubble(page)).toHaveCount(0);

  // A badge that scrolls to a mouse that does not move stays shut too.
  await page.goto('./play');
  await page.setViewportSize({ width: 1000, height: 500 });
  const box = (await badges(page).first().boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2 - 150);
  await page.evaluate(() => window.scrollBy({ top: 150, behavior: 'instant' }));
  await page.waitForTimeout(500);
  await expect(bubble(page)).toHaveCount(0);
});

test('Enter and Space open it, and the focus stays', async ({ page, hasTouch }) => {
  test.skip(hasTouch, 'desktop only');
  await slow(page);
  await openSave(page, playing(crowd(4)));
  const mia = badge(page, 'Mia');
  await mia.focus();
  await expect(bubble(page)).toHaveCount(0);
  for (const key of ['Enter', 'Space']) {
    await page.keyboard.press(key);
    await expect(bubble(page)).toBeVisible();
    await expect(mia).toBeFocused();
    await page.keyboard.press(key);
    await expect(bubble(page)).toHaveCount(0);
  }
  await page.keyboard.press('Enter');
  await page.keyboard.press('Escape');
  await expect(bubble(page)).toHaveCount(0);
  await expect(mia).toBeFocused();
  await page.keyboard.press('Enter');
  await page.keyboard.press('Tab');
  await expect(bubble(page)).toHaveCount(0);

  // In a dialog, Escape closes one thing at a time.
  await page.getByRole('button', { name: 'Scores' }).click();
  const listed = page.getByRole('list', { name: 'Bots at this table' }).getByRole('button').first();
  await listed.focus();
  await page.keyboard.press('Enter');
  await expect(bubble(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(bubble(page)).toHaveCount(0);
  await expect(page.getByRole('dialog')).toBeVisible();
  await expect(listed).toBeFocused();
});

const SIZES = [
  { width: 320, height: 568, inset: [0, 0, 0, 0] },
  { width: 667, height: 375, inset: [0, 0, 0, 0] },
  { width: 844, height: 390, inset: [0, 59, 21, 59] },
  { width: 390, height: 844, inset: [59, 0, 34, 0] },
];
for (const players of [2, 4, 8]) {
  test(`every bubble fits every phone with ${players} players`, async ({ page, hasTouch }) => {
    test.skip(!hasTouch, 'Only for phones');
    test.setTimeout(240_000);
    await slow(page);
    const moments = {
      bidding: bidding(crowd(players)),
      playing: playing(crowd(players)),
      challenge: moment(CHALLENGES, crowd(players), (v) => v.phase === 'challenge_window' && v.can_challenge.length > 0),
    };
    for (const [what, save] of Object.entries(moments)) {
      await openSave(page, save);
      for (const { width, height, inset } of SIZES) {
        await page.setViewportSize({ width, height });
        await page.evaluate(
          (px) => ['top', 'right', 'bottom', 'left'].forEach((side, i) => document.documentElement.style.setProperty(`--inset-${side}`, `${px[i]}px`)),
          inset,
        );
        await page.waitForTimeout(200);
        await settled(page);
        const where = `${what}, ${width}x${height}`;
        const before = await places(page);
        await expect(badges(page)).toHaveCount(players - 1);
        const crossed = await page.locator('[data-part=seats]').evaluate((seats) => {
          const boxes = [...seats.querySelectorAll('button')].map((b) => [b.getAttribute('aria-label'), b.getBoundingClientRect()] as const);
          return boxes.flatMap(([a, p], i) =>
            boxes.slice(i + 1).filter(([, q]) => Math.min(p.right, q.right) - Math.max(p.left, q.left) > 0.5 && Math.min(p.bottom, q.bottom) - Math.max(p.top, q.top) > 0.5).map(([b]) => `${a} and ${b}`),
          );
        });
        // Buttons for a challenge have always reached a little to the side of each other.
        expect(crossed.filter((c) => c.includes('bot')), where).toEqual([]);
        for (const one of await badges(page).all()) {
          await one.tap();
          await expect(bubble(page)).toBeVisible();
          await expect.poll(() => misplaced(page), `${where}, ${await one.getAttribute('aria-label')}`).toEqual([]);
          expect(await places(page), where).toEqual(before);
          // It may lie over the next badge.
          await page.keyboard.press('Escape');
          await expect(bubble(page)).toHaveCount(0);
        }
      }
    }
  });
}

test('a challenge and a badge do not get in each other’s way', async ({ page }) => {
  await slow(page);
  await page.setViewportSize({ width: 320, height: 568 });
  await openSave(page, suspicion([YOU, ...LIARS], 'caught'));
  const challenge = page.getByRole('button', { name: /^Challenge / });
  const who = /^Challenge (\w+),/.exec((await challenge.getAttribute('aria-label'))!)![1];
  await press(badge(page, who));
  await expect(bubble(page)).toBeVisible();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  // The bubble may lie over the button, and goes with a tap beside it.
  await press(page.getByText(/^Round \d/));
  await expect(bubble(page)).toHaveCount(0);
  await press(challenge);
  await page.getByRole('dialog').getByRole('button', { name: 'Challenge' }).click();
  await page.getByRole('dialog', { name: /hand$/ }).getByRole('button', { name: 'Go on' }).click();
  await expect(page.getByRole('button', { name: `See ${who}'s hand again` })).toBeVisible();
  await press(badge(page, who));
  await expect(bubble(page)).toBeVisible();
  await press(page.getByText(/^Round \d/));
  await press(page.getByRole('button', { name: `See ${who}'s hand again` }));
  await expect(page.getByRole('dialog', { name: /hand$/ })).toBeVisible();
});

test('setup, lobby, scores, results and replay have it too', async ({ page }) => {
  await slow(page);
  await page.goto('./play');
  await press(badges(page).first());
  await expect(bubble(page)).toBeVisible();
  await page.evaluate(() => window.scrollBy(0, 200));
  await expect(bubble(page)).toHaveCount(0);

  await openSave(page, moment({}, crowd(4), (v) => v.phase === 'round_over'));
  await expect(badges(page)).toHaveCount(3);
  await press(badges(page).first());
  await expect(bubble(page)).toBeVisible();
  await page.getByRole('button', { name: 'Scores' }).click();
  await expect(bubble(page)).toHaveCount(0);
  await press(page.getByRole('dialog').getByRole('button', { name: 'Leo is a bot: Hothead' }));
  await expect(bubble(page)).toContainText('Always thinks its hand is better');
  expect(await misplaced(page)).toEqual([]);

  await page.goto('./online');
  await page.getByRole('button', { name: 'Start a table' }).click();
  await page.getByRole('button', { name: 'Fill open seats with bots' }).click();
  const mia = page.getByRole('button', { name: 'Mia is a bot: Steady' });
  await press(mia);
  await expect(bubble(page)).toContainText('rated about');
  await expect(page.getByText('Steady bot')).toHaveCount(0);
  // The bubble goes with its seat.
  await page.getByRole('combobox', { name: 'Who plays seat 2' }).evaluate((el: HTMLSelectElement) => {
    el.value = '';
    el.dispatchEvent(new Event('change', { bubbles: true }));
  });
  await expect(mia).toHaveCount(0);
  await expect(bubble(page)).toHaveCount(0);
});

test('a bot in the seat of someone who left, or may come back', async ({ page }) => {
  await slow(page);
  await page.setViewportSize({ width: 320, height: 568 });
  // One table for all of them, since the server limits how many one visitor opens.
  let change: object = {};
  let again = () => {};
  await page.routeWebSocket(/\/api\/rooms\//, (socket) => {
    const server = socket.connectToServer();
    let room = '';
    const send = (text: string) => {
      const message = JSON.parse(text);
      if (message.type === 'RoomState' && message.state.phase === 'in_game')
        Object.assign(message.state.players[1], { name: 'Bartholomew-Longname', connected: false }, change);
      if (message.type === 'GameState') message.state.player_names[1] = 'Bartholomew-Longname';
      socket.send(JSON.stringify(message));
    };
    again = () => send(room);
    socket.onMessage((m) => server.send(m));
    server.onMessage((m) => {
      if (String(m).includes('"type":"RoomState"')) room = String(m);
      send(String(m));
    });
  });
  await page.goto('./online');
  await page.getByRole('combobox', { name: 'Seats' }).selectOption('8');
  await page.getByRole('button', { name: 'Start a table' }).click();
  await page.getByRole('button', { name: 'Fill open seats with bots' }).click();
  await page.getByRole('button', { name: 'Deal the cards' }).click();
  await expect(badges(page)).toHaveCount(7);

  const person = { kind: 'Human' };
  for (const [next, type, text, note] of [
    [{ player_type: { kind: 'Bot', strategy: 'Steady' }, forfeited: true }, 'Steady', 'Playing for Bartholomew-Longname, who left.', 'Left'],
    [{ player_type: person, forfeited: false, away: true, stand_in: 'Steady' }, 'Steady', 'Playing for Bartholomew-Longname while they are away.', 'Away'],
    // An older server does not say which bot it is.
    [{ player_type: person, away: true, stand_in: undefined }, null, 'Playing for Bartholomew-Longname while they are away.', 'Away'],
  ] as const) {
    change = next;
    again();
    const name = `A bot is playing for Bartholomew-Longname${type ? `: ${type}` : ''}`;
    await press(page.locator('[data-part=seats]').getByRole('button', { name, exact: true }));
    await expect(bubble(page)).toContainText(text);
    await expect(bubble(page).locator('p').first()).toHaveText(type ?? 'Bot');
    await expect.poll(() => misplaced(page)).toEqual([]);
    await expect(page.locator('[data-seat="1"]')).toContainText(note);
    await page.keyboard.press('Escape');
    await expect(bubble(page)).toHaveCount(0);
  }
  // Back again: the badge goes, and an open bubble with it.
  await press(page.locator('[data-seat="1"] [data-part=bot]'));
  await expect(bubble(page)).toBeVisible();
  change = { player_type: person, away: false };
  again();
  await expect(bubble(page)).toHaveCount(0);
  await expect(badges(page)).toHaveCount(6);
});
