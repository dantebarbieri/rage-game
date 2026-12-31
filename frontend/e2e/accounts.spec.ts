import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { ROBIN, SAM, signIn } from './accounts-stub';
import { audit } from './audit';
import { BOTS, deal, prepare, step, YOU } from './helpers';

test('a guest learns that rated games need a saved account before trying one', async ({ page }) => {
  const service = await signIn(page, 'guest');
  await page.goto('./online');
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
  await page.goto('./online');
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
      await page.goto('./');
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
  await page.goto('./online');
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
  await page.goto('./online');
  await page.getByRole('button', { name: 'Start a table' }).click();
  await page.waitForURL(/\/rooms\/.+/, { timeout: 10_000 });
  await other.addInitScript(() => localStorage.removeItem('rage.rooms'));
  await other.goto(page.url());
  await other.getByRole('button', { name: 'Take a seat' }).click({ timeout: 10_000 });
  await expect(other.getByText('(you)')).toBeVisible({ timeout: 10_000 });
});

/** A table of somebody else's, and a seat there with its session. */
async function table(request: APIRequestContext) {
  const ask = async (path: string, name: string) => {
    const res = await request.post(`./api/rooms${path}`, { data: { player_name: name, num_players: 4 } });
    return (await res.json()) as { room_code: string; session_token: string };
  };
  const { room_code } = await ask('', 'Host');
  return { code: room_code, seat: (name: string) => ask(`/${room_code}/join`, name) };
}
const hold = (page: Page, code: string, session: string, account: string | null) =>
  page.addInitScript(
    (rooms) => localStorage.getItem('rage.rooms') ?? localStorage.setItem('rage.rooms', rooms),
    JSON.stringify([[code, session, null, account]]),
  );
/** The audit is meant for fingers. */
const fits = async (page: Page) => {
  if (test.info().project.use.hasTouch) expect(await page.evaluate(audit)).toEqual([]);
};
/** Someone signed in, in another tab or with the sign-in page. */
const arrive = (page: Page) => page.evaluate(() => window.dispatchEvent(new Event('focus')));

test('someone signed out plays by name, and never becomes a guest unasked', async ({ page, browser }) => {
  const service = await signIn(page, null);
  const headers: (string | undefined)[] = [];
  page.on('request', (r) => r.url().includes('/rage/api/rooms') && headers.push(r.headers().authorization));
  await page.goto('./');
  await page.getByRole('link', { name: 'Play online' }).first().click();
  const match = page.getByRole('region', { name: 'Find a match' });
  await expect(match.getByText('you need an account')).toBeVisible();
  await expect(match.getByRole('button', { name: 'Find players' })).toHaveCount(0);
  const back = new URL((await match.getByRole('link', { name: 'Sign in' }).getAttribute('href'))!);
  expect([back.pathname, back.searchParams.get('return_to')]).toEqual(['/accounts/login', '/rage/online']);
  await page.getByLabel('Your name').fill('Ann');
  await page.getByRole('button', { name: 'Start a table' }).click();
  await expect(page.getByText('(you)')).toBeVisible();

  const context = await browser.newContext();
  const ben = await context.newPage();
  const theirs = await signIn(ben, null);
  await ben.goto(page.url());
  await expect(ben.getByRole('link', { name: 'Sign in to get back to it' })).toBeVisible();
  await ben.getByLabel('Your name').fill('Ben');
  await fits(ben);
  await ben.getByRole('button', { name: 'Take a seat' }).click();
  await expect(ben.getByText('(you)')).toBeVisible();
  await expect(page.getByText('Ben', { exact: true })).toBeVisible();
  for (const { sessions } of [service, theirs]) {
    expect(sessions.length).toBeGreaterThan(0);
    expect(sessions.filter((action) => action !== 'ensure')).toEqual([]);
  }
  expect(headers.length).toBeGreaterThan(0);
  expect(headers.filter(Boolean)).toEqual([]);
  await context.close();
});

test('a guest is someone who asked to be one', async ({ page }) => {
  const service = await signIn(page, null);
  await page.goto('./online');
  await page.getByRole('button', { name: 'Continue as guest' }).click();
  await expect(page.getByText('Guest 12')).toBeVisible();
  expect(service.sessions.filter((action) => action === 'guest')).toHaveLength(1);
  await expect(page.getByRole('button', { name: 'Find players' })).toBeEnabled();
});

test('a turn alert opens the seat of whoever is signed in, on a new device too', async ({ page, request }) => {
  const { code, seat } = await table(request);
  const service = await signIn(page);
  service.rooms = [await seat('Robin')];
  await page.goto(`./rooms/${code}`);
  await expect(page.getByText('Robin (you)')).toBeVisible();
});

test('a seat of an account waits for its sign-in', async ({ page, request }) => {
  const { code, seat } = await table(request);
  const { session_token } = await seat('Robin');
  const service = await signIn(page, null);
  await hold(page, code, session_token, ROBIN.id);
  await page.goto(`./rooms/${code}`);
  await expect(page.getByRole('heading', { name: 'Sign in to get back to your seat' })).toBeVisible();
  const link = new URL((await page.getByRole('link', { name: 'Sign in' }).getAttribute('href'))!);
  expect(link.searchParams.get('return_to')).toBe(`/rage/rooms/${code}`);
  await fits(page);
  service.account = ROBIN;
  await arrive(page);
  await expect(page.getByText('(you)')).toBeVisible();
});

test('a seat taken by name is not given up for the account’s without asking', async ({ page, request }) => {
  const { code, seat } = await table(request);
  const [mine, named] = [await seat('Robin'), await seat('Nick')];
  const service = await signIn(page);
  service.rooms = [mine];
  await hold(page, code, named.session_token, null);
  const held = () => page.evaluate(() => JSON.parse(localStorage.getItem('rage.rooms')!)[0][1]);
  const ask = page.getByRole('heading', { name: 'Which seat do you want?' });

  await page.goto('./online');
  await expect(page.getByRole('link', { name: `Return to table ${code}` })).toBeVisible();
  await expect(page.getByText('Robin')).toBeVisible();
  expect(await held()).toBe(named.session_token);

  await page.goto(`./rooms/${code}`);
  await expect(ask).toBeVisible();
  await fits(page);
  await page.getByRole('button', { name: 'Keep the other seat' }).click();
  await expect(page.getByText('Nick (you)')).toBeVisible();
  expect(await held()).toBe(named.session_token);
  await page.reload();
  await page.getByRole('button', { name: 'Play as Robin' }).click();
  await expect(page.getByText('Robin (you)')).toBeVisible();
  expect(await held()).toBe(mine.session_token);
});

test('a seat of another account says so, and one can join without it', async ({ page, request }) => {
  const { code, seat } = await table(request);
  const { session_token } = await seat('Sam');
  await signIn(page);
  await hold(page, code, session_token, SAM.id);
  await page.routeWebSocket(/\/api\/rooms\//, (ws) => void ws.close({ code: 1008 }));
  await page.goto(`./rooms/${code}`);
  await expect(page.getByRole('alert')).toContainText('belongs to another account');
  await page.getByRole('button', { name: 'Join without it' }).click();
  await expect(page.getByText('Playing as Robin.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Take a seat' })).toBeEnabled();
});

test('while an account cannot be checked, its seat is kept and tried again', async ({ page, request }) => {
  const { code, seat } = await table(request);
  const { session_token } = await seat('Robin');
  await signIn(page);
  await hold(page, code, session_token, ROBIN.id);
  let busy = true;
  await page.routeWebSocket(/\/api\/rooms\//, (ws) => {
    if (busy) return void ws.close({ code: 1013 });
    ws.connectToServer();
  });
  await page.goto(`./rooms/${code}`);
  await expect(page.getByText('Your account cannot be checked right now')).toBeVisible();
  busy = false;
  await expect(page.getByText('(you)')).toBeVisible({ timeout: 20_000 });
});

test('a session that has ended is noticed, and the next try is by name', async ({ page }) => {
  const service = await signIn(page);
  await page.addInitScript(() => localStorage.setItem('rage.name', 'Ann'));
  let open = 0;
  await page.route('**/api/rooms', async (route) => {
    if (route.request().headers().authorization) {
      open += 1;
      service.account = null;
      return route.fulfill({ status: 401, body: 'unauthorized' });
    }
    return route.continue();
  });
  await page.goto('./online');
  await expect(page.getByText('Robin')).toBeVisible();
  await page.getByRole('button', { name: 'Start a table' }).click();
  await expect(page.getByRole('alert')).toContainText('You are not signed in anymore');
  expect(open).toBe(1);
  await page.getByRole('button', { name: 'Start a table' }).click();
  await expect(page.getByText('(you)')).toBeVisible();
});

test('a busy server is asked again with the same account', async ({ page }) => {
  await signIn(page);
  const asked: (string | undefined)[] = [];
  await page.route('**/api/rooms', (route) => {
    asked.push(route.request().headers().authorization);
    return asked.length < 3 ? route.fulfill({ status: 503, body: 'accounts_unreachable' }) : route.continue();
  });
  await page.goto('./online');
  await expect(page.getByText('Robin')).toBeVisible();
  await page.getByRole('button', { name: 'Start a table' }).click();
  await expect(page.getByText('(you)')).toBeVisible();
  expect(asked).toEqual(Array(3).fill('Bearer token-game-Robin'));
});
