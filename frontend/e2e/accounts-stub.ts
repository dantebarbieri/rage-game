import type { Page } from '@playwright/test';

interface Account {
  id: string;
  name: string;
  kind: 'full' | 'guest';
}
export const ROBIN: Account = { id: '00000000-0000-4000-8000-000000000001', name: 'Robin', kind: 'full' };
export const SAM: Account = { id: '00000000-0000-4000-8000-000000000002', name: 'Sam', kind: 'full' };
const GUEST: Account = { id: '00000000-0000-4000-8000-000000000003', name: 'Guest 12', kind: 'guest' };

/**
 * Stands in for the accounts service, and for what the game server says about it. `game` is a player
 * whom a real server knows.
 */
export async function signIn(page: Page, who: 'full' | 'guest' | null = 'full', game?: { account: string; token: string }) {
  const service = {
    /** Who is signed in. */
    account: who && { ...(who === 'full' ? ROBIN : GUEST), ...(game && { id: game.account }) },
    state: { state: 'none' } as Record<string, unknown>,
    queued: null as unknown,
    saved: [] as unknown[],
    /** What the page asked the session for: `ensure`, `guest` or `logout`. */
    sessions: [] as string[],
    /** The tables where the account has a seat. */
    rooms: [] as { room_code: string; session_token: string }[],
    /** Turn players away from the queue. */
    refuse: false,
    /** While false, the accounts service cannot be reached. */
    up: true,
    /** How long an access token lasts. The page asks for a new one two minutes before. */
    seconds: 3600,
  };
  await page.route('**/api/meta', async (route) => {
    const accounts = {
      public_url: 'https://accounts.invalid',
      rated_pool: 'rage:ffa',
      casual_pool: 'rage:casual',
      variant: 'standard',
      rules_version: '1',
    };
    await route.fulfill({ json: { engine_rev: 1, accounts } });
  });
  await page.route('**/api/me/rooms', (route) => route.fulfill({ json: service.rooms }));
  await page.route('**/api/history/local', (route) => {
    service.saved.push(route.request().postDataJSON());
    return route.fulfill({ json: { status: 'stored' } });
  });
  await page.route('**/accounts/v1/**', (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname.slice('/accounts/v1'.length);
    if (!service.up) return route.abort();
    if (path.startsWith('/session/')) {
      const action = path.slice('/session/'.length);
      service.sessions.push(action);
      if (action === 'guest') service.account ??= GUEST;
      if (action === 'logout') service.account = null;
      const { account, seconds } = service;
      if (!account) return route.fulfill({ json: { account: null } });
      const { scope } = request.postDataJSON() as { scope: string };
      return route.fulfill({
        json: {
          access_token: game?.token ?? `token-${scope}-${account.name}`,
          expires_at: Date.now() / 1000 + seconds,
          account: { ...account, flag: 'US' },
        },
      });
    }
    if (path === '/events') return route.fulfill({ contentType: 'text/event-stream', body: ':\n\n' });
    if (path === '/me/games') return route.fulfill({ json: { games: [] } });
    if (path === '/matchmaking/queue' && service.refuse) {
      return route.fulfill({ status: 403, json: { error: 'forbidden' } });
    }
    if (path === '/matchmaking/queue') {
      service.queued = request.method() === 'POST' ? request.postDataJSON() : null;
      service.state = { state: service.queued ? 'queued' : 'none' };
    }
    if (path.endsWith('/accept')) service.state = { ...service.state, state: 'creating' };
    return route.fulfill({ json: service.state });
  });
  return service;
}
