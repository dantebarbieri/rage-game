import http from 'node:http';
import type { AddressInfo } from 'node:net';
import { expect, test, type Page } from '@playwright/test';
import { hand, over, person, round, start, step } from './helpers';
import { startHost } from './host';

let host: Awaited<ReturnType<typeof startHost>>;
let site: string;
test.beforeEach(async () => {
  host = await startHost();
  site = `${host.origin}/rage/`;
});
test.afterEach(() => {
  const outside = host.asked.filter((path) => !/^\/(rage(\/.*)?|accounts\/v1\/session\/ensure|skyjo\/)?$/.test(path));
  host.close();
  expect(outside).toEqual([]);
});

const linksStayInside = async (page: Page) => {
  const paths = await page.$$eval('a[href]', (links) =>
    (links as HTMLAnchorElement[]).filter((a) => a.origin === location.origin).map((a) => a.pathname),
  );
  expect(paths.filter((path) => !/^\/(rage\/.*|accounts\/(login|settings))?$/.test(path)), page.url()).toEqual([]);
};
/** Deals, and plays until the bots have moved after the person's first card. */
async function localGame(page: Page) {
  await page.goto(`${site}play`);
  await page.getByRole('button', { name: 'Deal the cards' }).click();
  await page.waitForURL(/\/rage\/play\/.+/);
  await expect(hand(page)).toHaveCount(10);
  await expect(async () => {
    await step(page);
    expect(await hand(page).count()).toBeLessThan(9);
  }).toPass({ timeout: 60_000, intervals: [50] });
}

test('it lives under its own path and leaves the other games alone', async ({ browser }) => {
  const { page, context } = await person(browser, 'Ann', { serviceWorkers: 'allow' });
  // This page stays open: WebKit under Playwright empties caches that no page uses.
  const other = await context.newPage();
  await other.goto(`${host.origin}/skyjo/`);
  await other.evaluate(async () => {
    for (const name of ['skyjo-precache-v2-/skyjo/', 'old-assets'])
      await (await caches.open(name)).put('/skyjo/x', new Response('kept'));
    localStorage.setItem('skyjo:settings', 'kept');
  });

  await page.goto(`${host.origin}/rage`);
  await expect(page.getByRole('link', { name: 'Play against bots' })).toBeVisible();
  expect(page.url()).toBe(site);
  await expect(page.getByRole('link', { name: 'All games' })).toHaveAttribute('href', '/');
  await page.evaluate(async () => void (await navigator.serviceWorker.ready));
  const scopes = () => page.evaluate(async () => (await navigator.serviceWorker.getRegistrations()).map((r) => r.scope));
  expect(await scopes()).toEqual([site]);
  const manifest = await page.evaluate(async () =>
    (await fetch(document.querySelector<HTMLLinkElement>('link[rel=manifest]')!.href)).json(),
  );
  expect([manifest.id, manifest.start_url, manifest.scope]).toEqual(['/rage/', '/rage/', '/rage/']);
  for (const { src } of manifest.icons)
    expect((await fetch(host.origin + src)).headers.get('content-type'), src).toMatch(/^image\//);

  for (const path of ['', 'play', 'online', 'rules', 'simulator', 'replay', 'online?x=1']) {
    await page.goto(site + path);
    await page.reload();
    await expect(page.locator('h1').first()).toBeAttached();
    expect(page.url()).toBe(site + path);
    await linksStayInside(page);
  }
  await localGame(page);
  const before = await hand(page).count();
  await page.reload();
  await expect(hand(page)).toHaveCount(before);

  await page.goto(site);
  await page.waitForFunction(() => navigator.serviceWorker.controller);
  for (const path of ['/', '/skyjo/']) {
    await page.goto(host.origin + path);
    expect(await page.evaluate(() => navigator.serviceWorker.controller), path).toBeNull();
  }
  const left = await page.evaluate(async () => {
    const urls: Record<string, string[]> = {};
    for (const name of await caches.keys())
      urls[name] = (await (await caches.open(name)).keys()).map(({ url }) => new URL(url).pathname);
    return { urls, keys: Object.keys(localStorage) };
  });
  const own = Object.entries(left.urls).filter(([name]) => name.startsWith('rage-'));
  const theirs = Object.entries(left.urls).filter(([name]) => !name.startsWith('rage-'));
  expect(theirs.sort()).toEqual([
    ['old-assets', ['/skyjo/x']],
    ['skyjo-precache-v2-/skyjo/', ['/skyjo/x']],
  ]);
  expect(own.length).toBeGreaterThan(0);
  expect(own.flatMap(([, urls]) => urls).filter((url) => !/^\/rage\/(?!rage\/)/.test(url))).toEqual([]);
  expect(left.keys.filter((key) => !key.startsWith('rage.') && key !== 'theme')).toEqual(['skyjo:settings']);
  await context.close();
});

test('it starts and plays against bots while the host cannot be reached', async ({ browser }) => {
  const { page, context } = await person(browser, 'Ann', { serviceWorkers: 'allow' });
  await page.goto(site);
  await page.evaluate(async () => void (await navigator.serviceWorker.ready));
  host.down = true;
  await page.reload();
  await expect(page.getByRole('link', { name: 'Play against bots' })).toBeVisible();
  await page.goto(`${site}rules`);
  await expect(page.locator('h1').first()).toBeAttached();
  await localGame(page);
  const party = await page.goto(`${site}party/${crypto.randomUUID()}`).catch(() => null);
  expect(party).toBeNull();
  host.down = false;
  await context.close();
});

test('friends with nothing but names meet by invitation, play and share the replay', async ({ browser }) => {
  test.setTimeout(600_000);
  const options = { serviceWorkers: 'allow' } as const;
  const [ann, ben, eve] = await Promise.all(['Ann', 'Ben', 'Eve'].map((name) => person(browser, name, options)));
  await ann.page.addInitScript(() => {
    Object.defineProperty(navigator, 'share', { value: undefined });
    const writeText = async (text: string) => void Object.assign(window, { copied: text });
    Object.defineProperty(navigator, 'clipboard', { value: { writeText } });
  });
  await ann.page.goto(`${site}online`);
  await ann.page.getByRole('combobox', { name: 'Seats' }).selectOption('2');
  await ann.page.getByRole('button', { name: 'Start a table' }).click();
  await ann.page.getByRole('button', { name: 'Invite people' }).click();
  await expect(ann.page.getByText('Link copied')).toBeVisible();
  const invite = await ann.page.evaluate(() => (window as unknown as { copied: string }).copied);
  expect(invite).toMatch(new RegExp(`^${site}rooms/[A-Z0-9]+$`));

  await ben.page.goto(invite);
  await ben.page.getByRole('button', { name: 'Take a seat' }).click();
  await expect(ben.page.getByText('(you)')).toBeVisible();
  await start(ann.page);
  await expect(hand(ben.page)).toHaveCount(10);
  let reloaded = false;
  while (!(await over(ben.page).isVisible())) {
    await round([ann.page, ben.page]);
    if (reloaded || (await hand(ben.page).count()) !== 6) continue;
    await ben.page.reload();
    await expect(hand(ben.page).first()).toBeVisible();
    reloaded = true;
  }
  expect(reloaded).toBe(true);
  expect(host.asked.some((path) => /^\/rage\/api\/rooms\/\w+\/ws$/.test(path))).toBe(true);

  await ben.page.getByRole('link', { name: 'Watch the replay' }).click();
  await ben.page.waitForURL(/\/rage\/replay\/[\w-]+$/);
  await eve.page.goto(ben.page.url());
  await expect(eve.page.getByRole('region', { name: /hand$/ })).toHaveCount(2);

  const party = `${site}party/${crypto.randomUUID()}`;
  await eve.page.goto(`${party}#name=Mom`);
  await expect(eve.page.getByText('(you)')).toBeVisible();
  await ann.page.goto(party);
  await expect(ann.page.getByText('(you)')).toBeVisible();
  expect(ann.page.url()).toBe(eve.page.url());
  await expect(ann.page.getByText('Mom', { exact: true })).toBeVisible();
  for (const { context } of [ann, ben, eve]) await context.close();
});

test('a shared replay opens for anyone with the link, also one from before the move', async ({ browser }) => {
  const share = await startHost(`http://127.0.0.1:${process.env.SHARE_API_PORT ?? 3203}`);
  const old = http.createServer((request, response) =>
    response.writeHead(308, { location: `${share.origin}/rage${request.url}` }).end(),
  );
  await new Promise<void>((resolve) => old.listen(0, resolve));
  const { page, context } = await person(browser, 'Eve', { serviceWorkers: 'allow' });
  try {
    const app = `${share.origin}/rage/`;
    const game = await (await context.request.post(`${app}api/test/game`)).json();
    const headers = { Authorization: `Bearer ${game.token}` };
    const { url } = await (await context.request.post(`${app}api/replays/${game.id}/share`, { headers })).json();
    await page.goto(app);
    await page.evaluate(async () => void (await navigator.serviceWorker.ready));
    await page.reload();
    await page.waitForFunction(() => navigator.serviceWorker.controller);
    await page.goto('about:blank');
    share.asked.length = 0;

    for (const from of [`${app.slice(0, -1)}${url}`, `http://localhost:${(old.address() as AddressInfo).port}${url}`]) {
      await page.goto(from);
      await expect(page.getByRole('heading', { name: 'A game shared by Robin' })).toBeVisible();
      expect(page.url()).toBe(`${app.slice(0, -1)}${url}`);
    }
    await expect(page.getByRole('link', { name: 'this game as data (JSON)' })).toHaveAttribute('href', `/rage/api${url}`);
    expect(share.asked.filter((path) => path === `/rage${url}`)).toHaveLength(2);
    expect(share.asked.filter((path) => path === `/rage/api${url}`)).toHaveLength(2);
    // Someone who only watches is not asked who they are.
    expect(share.asked.filter((path) => !path.startsWith('/rage/'))).toEqual([]);
    const cached = await page.evaluate(async () => {
      const caches_ = await Promise.all((await caches.keys()).map((name) => caches.open(name)));
      return (await Promise.all(caches_.map((cache) => cache.keys()))).flat().map((request) => request.url);
    });
    expect(cached.length).toBeGreaterThan(0);
    expect(cached.filter((address) => address.includes('/shared/'))).toEqual([]);
  } finally {
    await context.close();
    share.close();
    old.close();
  }
});
