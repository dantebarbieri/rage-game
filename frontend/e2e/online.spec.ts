import { expect, test, type Browser, type Page } from '@playwright/test';
import { signIn } from './accounts-stub';
import { challengeValues, hand, main, numberCard, step, strip, tapCard } from './helpers';

/** A person with their own browser. */
async function person(browser: Browser, name: string, reducedMotion: 'reduce' | 'no-preference' = 'reduce') {
  const context = await browser.newContext({ reducedMotion });
  context.setDefaultTimeout(20_000);
  await context.addInitScript((who) => {
    localStorage.setItem('rage.name', who);
    if (!localStorage.getItem('rage.settings')) {
      localStorage.setItem('rage.settings', '{"speed":"instant"}');
    }
  }, name);
  const page = await context.newPage();
  const urls: string[] = [];
  page.on('request', (r) => urls.push(r.url()));
  const sent: string[] = [];
  page.on('websocket', (ws) => {
    urls.push(ws.url());
    ws.on('framesent', (frame) => sent.push(String(frame.payload)));
  });
  return { page, context, urls, sent };
}

async function openTable(page: Page, rules: string, seats: number) {
  await page.goto('/online');
  await page.getByText(rules, { exact: true }).first().click();
  await page.getByRole('combobox', { name: 'Seats' }).selectOption(String(seats));
  await page.getByRole('button', { name: 'Start a table' }).click();
  await page.waitForURL(/\/rooms\/.+/);
  return page.url().split('/').at(-1)!;
}

async function sit(page: Page, code: string) {
  await page.goto(`/rooms/${code}`);
  await page.getByRole('button', { name: 'Take a seat' }).click();
  await expect(page.getByText('(you)')).toBeVisible();
}

const start = (page: Page) => page.getByRole('button', { name: 'Deal the cards' }).click();
const mine = (page: Page) => page.locator('[data-part=status][data-mine]').count();
const ready = (page: Page) => page.getByRole('button', { name: /^Ready for round/ });
const over = (page: Page) => page.getByRole('heading', { name: /wins?!?$|share the win/ });
const cards = (page: Page) => hand(page).evaluateAll((els) => els.map((el) => el.getAttribute('data-card')).sort());

/** Everyone does what is asked of them, once. */
async function round(pages: Page[]) {
  let moved = false;
  for (const page of pages) {
    if (await ready(page).isVisible()) {
      await ready(page).click({ timeout: 3000 }).catch(() => {});
      moved = true;
    } else if (await step(page)) moved = true;
  }
  if (!moved) await pages[0].waitForTimeout(30);
}

test('two people play a whole game, and one drops out and returns', async ({ browser }) => {
  test.setTimeout(600_000);
  const ann = await person(browser, 'Ann');
  const ben = await person(browser, 'Ben');
  const code = await openTable(ann.page, 'Fair Play', 2);
  await sit(ben.page, code);
  await start(ann.page);
  await expect(hand(ann.page)).toHaveCount(10);
  await expect(hand(ben.page)).toHaveCount(10);

  let dropped = false;
  while (!(await over(ann.page).isVisible())) {
    await round([ann.page, ben.page]);
    // Ben's page may hear of his own card a little later than Ann's.
    if (!dropped && (await mine(ann.page)) && !(await mine(ben.page)) && (await hand(ben.page).count()) === 6) {
      dropped = true;
      const before = await cards(ben.page);
      await ben.page.close();
      await expect(ann.page.getByText('Offline')).toBeVisible();
      ben.page = await ben.context.newPage();
      await ben.page.goto('/online');
      await ben.page.getByRole('link', { name: `Return to table ${code}` }).click();
      await expect(hand(ben.page)).toHaveCount(6);
      expect(await cards(ben.page)).toEqual(before);
      await expect(ann.page.getByText('Offline')).toHaveCount(0);
    }
  }
  expect(dropped).toBe(true);
  await expect(over(ben.page)).toBeVisible();
  await expect(ann.page.getByRole('table').getByRole('row')).toHaveCount(12);

  await ben.page.getByRole('link', { name: 'Watch the replay' }).click();
  await ben.page.waitForURL(/\/replay\/.+/);
  await expect(ben.page.getByRole('region', { name: /hand$/ })).toHaveCount(2);

  const secret = await ann.page.evaluate(() => JSON.parse(localStorage.getItem('rage.rooms')!)[0][1]);
  expect(secret.length).toBeGreaterThan(20);
  expect(ann.urls.filter((url) => url.includes(secret))).toEqual([]);
  expect(ann.urls.some((url) => url.startsWith('ws'))).toBe(true);
  await ann.context.close();
  await ben.context.close();
});

test('challenges between people: shown, given in, wrong, and out of time', async ({ browser }) => {
  test.setTimeout(600_000);
  const values = challengeValues();
  const people = await Promise.all(['Ann', 'Ben', 'Eve'].map((name) => person(browser, name)));
  const [ann, ben, eve] = people.map((p) => p.page);
  const code = await openTable(ann, 'Challenges', 2);
  await sit(ben, code);
  await start(ann);
  await expect(hand(ann)).toHaveCount(10);
  await eve.goto(`/rooms/${code}`);
  await eve.getByRole('button', { name: 'Just watch' }).click();
  await expect(eve.getByText('You are watching.')).toBeVisible();

  const goals = ['shown', 'gave in', 'wrong', 'out of time'];
  while (goals.length) {
    expect(await over(ann).isVisible(), `still to come: ${goals}`).toBe(false);
    const goal = goals[0];
    const at = (await mine(ann)) ? 0 : (await mine(ben)) ? 1 : -1;
    const me = [ann, ben][at];
    // A replacement always has to follow the rules.
    const playing = me && (await strip(me).getByText('Your turn', { exact: true }).count()) > 0;
    const blocked = playing && me.locator('.hand-card[data-state=blocked]');
    const lying = goal !== 'wrong' && !!blocked && (await blocked.and(me.locator(':not([data-card=Wild], [data-card=Change], [data-card=Out], [data-card=Bonus], [data-card=Mad])')).count()) > 0;
    // An allowed card on another color is what a wrong challenge needs.
    const odd =
      goal === 'wrong' &&
      playing &&
      !/none yet/.test((await me.locator('[data-part=led]').textContent())!) &&
      /You have no/.test((await strip(me).textContent())!);
    if (!lying && !odd) {
      await round([ann, ben]);
      continue;
    }
    const other = [ben, ann][at];
    const [name, by] = at ? ['Ben', 'Ann'] : ['Ann', 'Ben'];
    await tapCard(me, await numberCard(me, lying ? 'blocked' : 'playable'));
    await main(me, 'Play').click();
    if (lying) await me.getByRole('button', { name: 'Play it anyway' }).click();
    await other.getByRole('button', { name: `Challenge ${name}`, exact: false }).click();
    await other.getByRole('dialog').getByRole('button', { name: 'Challenge' }).click();

    await expect(strip(me)).toContainText(`${by} challenges your card`);
    await expect(me.getByText('If time runs out, you show your hand.')).toBeVisible();
    await expect(strip(other)).toContainText(`${name} is deciding`);
    await expect(strip(eve)).toContainText(`${name} is deciding`);
    const answers = me.getByRole('group', { name: 'Your answer' }).getByRole('button');
    if (goal === 'gave in') await answers.last().click();
    else if (goal !== 'out of time') await answers.first().click();

    const shown = other.getByRole('dialog', { name: `${name}'s hand` });
    if (goal === 'gave in') {
      await expect(strip(me)).toContainText('You gave in.');
      await expect(shown).toHaveCount(0);
      await expect(other.locator('[data-part=news]')).toContainText(`${name} gave in`);
    } else {
      await expect(shown).toBeVisible({ timeout: 25_000 });
      await expect(shown).toContainText(goal === 'wrong' ? `You lose ${values.wrong} point` : `You get ${values.right} point`);
      await expect(shown).not.toContainText(/time/);
      await shown.getByRole('button', { name: 'Go on' }).click();
      await expect(other.getByRole('button', { name: `See ${name}'s hand again` })).toBeVisible();
    }
    // Someone watching learns the verdict and nothing else.
    await eve.getByRole('button', { name: 'This round so far' }).click();
    await expect(eve.getByRole('dialog')).toContainText(
      goal === 'gave in' ? `${name} gave in` : goal === 'wrong' ? `${by} was wrong` : `${name} was caught`,
    );
    await expect(eve.getByRole('dialog')).not.toContainText(/time/);
    await eve.getByRole('button', { name: 'Close' }).click();
    await expect(eve.getByRole('button', { name: /hand again$/ })).toHaveCount(0);
    goals.shift();
  }
  for (const { context } of people) await context.close();
});

test('a table with bots, and someone watching', async ({ browser }) => {
  const ann = await person(browser, 'Ann');
  const eve = await person(browser, 'Eve');
  const code = await openTable(ann.page, 'Fair Play', 4);
  await ann.page.getByRole('button', { name: 'Fill open seats with bots' }).click();
  await start(ann.page);
  await expect(hand(ann.page)).toHaveCount(10);

  await eve.page.goto(`/rooms/${code}`);
  await eve.page.getByRole('button', { name: 'Just watch' }).click();
  await expect(eve.page.getByText('You are watching.')).toBeVisible();
  await expect(eve.page.getByRole('group', { name: 'Your hand' })).toHaveCount(0);

  while ((await hand(ann.page).count()) > 7) await round([ann.page]);
  await ann.context.close();
  await eve.context.close();
});

test('the table can be sent again while cards are moving', async ({ browser }) => {
  test.setTimeout(120_000);
  const ann = await person(browser, 'Ann', 'no-preference');
  const problems: string[] = [];
  ann.page.on('pageerror', (e) => problems.push(e.message));
  await ann.page.addInitScript(() => localStorage.setItem('rage.settings', '{"speed":"slow"}'));
  let drop = () => {};
  let connections = 0;
  await ann.page.routeWebSocket(/\/api\/rooms\//, (page) => {
    const server = page.connectToServer();
    connections += 1;
    page.onMessage((m) => server.send(m));
    // Every state of the game arrives three times, the copies in the middle of the animation.
    server.onMessage((m) => {
      page.send(m);
      // An old state of the lobby would switch its buttons off again.
      if (!String(m).includes('"type":"GameState"')) return;
      for (const ms of [90, 260]) setTimeout(() => page.send(m), ms);
    });
    drop = () => void page.close({ code: 3000 }).then(() => server.close());
  });
  await openTable(ann.page, 'Fair Play', 4);
  await ann.page.getByRole('button', { name: 'Fill open seats with bots' }).click();
  await start(ann.page);
  await expect(hand(ann.page)).toHaveCount(10);
  for (let i = 0; i < 6; i += 1) {
    await ann.page.waitForTimeout(500 + i * 170);
    await step(ann.page);
    await ann.page.waitForTimeout(60 + i * 60);
    drop();
    await expect.poll(() => connections).toBeGreaterThan(i + 1);
  }
  await expect(hand(ann.page).first()).toBeVisible();
  await expect(ann.page.getByText('Round 1 of 10')).toBeVisible();
  expect(problems).toEqual([]);
  await ann.context.close();
});

test('a signed-in player is matched and taken to the table', async ({ page, request }) => {
  const service = await signIn(page);
  const { room_code } = await (
    await request.post('/api/rooms', { data: { player_name: 'Sam', num_players: 2 } })
  ).json();

  await page.goto('/online');
  await expect(page.getByText('Robin')).toBeVisible();
  await expect(page.getByLabel('Your name')).toHaveCount(0);
  const match = page.getByRole('region', { name: 'Find a match' });
  await match.getByText('Rated', { exact: true }).click();
  await match.getByRole('button', { name: 'Find players' }).click();
  await expect(page.getByText('Looking for players…')).toBeVisible();
  expect(service.queued).toEqual({
    game: 'rage',
    variant: 'standard',
    pool: 'rage:ffa',
    rated: true,
    rules_version: '1',
  });

  // It follows them around the site.
  await page.getByRole('link', { name: 'Rules', exact: true }).click();
  service.state = { state: 'reserved', request_id: 'r1' };
  await page.getByRole('button', { name: 'Accept' }).click({ timeout: 40_000 });
  service.state = { state: 'assigned', request_id: 'r1', url: `/rooms/${room_code}` };
  await page.waitForURL(`**/rooms/${room_code}`, { timeout: 40_000 });
  await expect(page.getByText('(you)')).toBeVisible();
});

test('a party link brings everyone to one table', async ({ browser }) => {
  const link = `/party/${crypto.randomUUID()}`;
  const [ann, ben, eve] = await Promise.all(['Ann', 'Ben', 'Eve'].map((name) => person(browser, name)));
  await Promise.all([ann.page.goto(`${link}#name=Mom`), ben.page.goto(link)]);
  for (const { page } of [ann, ben]) {
    await page.waitForURL(/\/rooms\/[^#]+$/);
    await expect(page.getByText('(you)')).toBeVisible();
    await expect(page.getByText('Open seat', { exact: true }).locator('visible=true')).toHaveCount(6);
  }
  expect(ann.page.url()).toBe(ben.page.url());
  await expect(ben.page.getByText('Mom', { exact: true })).toBeVisible();

  // Opening it again is no second seat.
  await ben.page.goto(link);
  await expect(ben.page.getByText('(you)')).toBeVisible();
  const [host, guest] = (await ann.page.getByRole('button', { name: 'Remove open seats' }).count())
    ? [ann, ben]
    : [ben, ann];
  await host.page.getByRole('button', { name: 'Remove open seats' }).click();
  await start(host.page);
  await expect(hand(guest.page)).toHaveCount(10);

  await eve.page.goto(link);
  await expect(eve.page.getByRole('alert')).toContainText('That game has already started');
  await eve.page.getByRole('button', { name: 'Just watch' }).click();
  await expect(eve.page.getByText('You are watching.')).toBeVisible();
  for (const { context } of [ann, ben, eve]) await context.close();
});

test('someone whose seat was freed while they were away is seated again', async ({ browser }) => {
  const link = `/party/${crypto.randomUUID()}`;
  const [ann, ben] = await Promise.all(['Ann', 'Ben'].map((name) => person(browser, name)));
  await ann.page.goto(link);
  await expect(ann.page.getByText('(you)')).toBeVisible();
  let away = false;
  let drop = () => {};
  await ben.page.routeWebSocket(/\/api\/rooms\//, (page) => {
    if (away) return void page.close({ code: 3000 });
    const server = page.connectToServer();
    drop = () => void page.close({ code: 3000 }).then(() => server.close());
  });
  await ben.page.goto(link);
  await expect(ben.page.getByText('(you)')).toBeVisible();

  away = true;
  drop();
  await expect(ann.page.getByText('Not connected')).toBeVisible();
  await expect(ben.page.getByText('You are offline. Reconnecting…')).toBeVisible();
  await ann.page.getByRole('button', { name: 'Remove Ben' }).click();
  await expect(ann.page.getByRole('button', { name: 'Remove Ben' })).toHaveCount(0);

  away = false;
  await ben.page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
  await expect(ann.page.getByRole('button', { name: 'Remove Ben' })).toBeVisible();
  await expect(ben.page.getByText('(you)')).toBeVisible();
  await expect(ben.page.getByText('You are offline. Reconnecting…')).toHaveCount(0);
  for (const { context } of [ann, ben]) await context.close();
});

test('the host can remove someone, who is told why', async ({ browser }) => {
  const ann = await person(browser, 'Ann');
  const ben = await person(browser, 'Ben');
  const code = await openTable(ann.page, 'Fair Play', 3);
  await sit(ben.page, code);
  await ann.page.getByRole('button', { name: 'Remove Ben' }).click();
  await expect(ben.page.getByRole('heading', { name: 'You are not at this table' })).toBeVisible();
  await ben.page.getByRole('button', { name: 'Try to join again' }).click();
  await expect(ben.page.getByRole('button', { name: 'Take a seat' })).toBeVisible();
  await ben.page.goto('/rooms/NOSUCH');
  await expect(ben.page.getByRole('alert')).toContainText('There is no room with that code');
  await ann.context.close();
  await ben.context.close();
});
