import type { Page } from '@playwright/test';

const ACCOUNTS = 'https://accounts.test';
const frame = (kind: string, seconds: number) => `<script>
addEventListener('message', async ({ data, origin, source }) => {
  if (data?.type !== 'token') return;
  const reply = { protocol: data.protocol, id: data.id };
  if (!(await fetch('/session').catch(() => null))) {
    return source.postMessage({ ...reply, type: 'error', code: 'unavailable' }, origin);
  }
  source.postMessage({ ...reply, type: 'token', result: {
    access_token: 'token-' + data.scope, expires_at: Date.now() / 1000 + ${seconds},
    account: { id: '00000000-0000-4000-8000-000000000001', name: 'Robin', kind: '${kind}', flag: 'US' },
  } }, origin);
});
</script>`;

/** Stands in for the accounts service, and for what the game server says about it. */
export async function signIn(page: Page, kind: 'full' | 'guest' = 'full') {
  const service = {
    state: { state: 'none' } as Record<string, unknown>,
    queued: null as unknown,
    saved: [] as unknown[],
    /** Turn players away from the queue. */
    refuse: false,
    /** While false, the accounts service cannot be reached. */
    up: true,
    /** How long an access token lasts. The page asks for a new one two minutes before. */
    seconds: 3600,
  };
  await page.route('**/api/meta', async (route) => {
    const accounts = {
      public_url: ACCOUNTS,
      rated_pool: 'rage:ffa',
      casual_pool: 'rage:casual',
      variant: 'standard',
      rules_version: '1',
    };
    await route.fulfill({ json: { engine_rev: 1, accounts } });
  });
  await page.route('**/api/me/rooms', (route) => route.fulfill({ json: [] }));
  await page.route('**/api/history/local', (route) => {
    service.saved.push(route.request().postDataJSON());
    return route.fulfill({ json: { status: 'stored' } });
  });
  await page.route(`${ACCOUNTS}/**`, (route) => {
    const request = route.request();
    const { pathname } = new URL(request.url());
    const headers = {
      'Access-Control-Allow-Origin': '*',
      'Access-Control-Allow-Headers': '*, Authorization, Content-Type, Last-Event-ID',
      'Access-Control-Allow-Methods': 'GET, POST, DELETE',
    };
    if (!service.up) return route.abort();
    if (request.method() === 'OPTIONS') return route.fulfill({ status: 204, headers });
    if (pathname === '/frame') return route.fulfill({ contentType: 'text/html', body: frame(kind, service.seconds) });
    if (pathname === '/v1/events') return route.fulfill({ headers, contentType: 'text/event-stream', body: ':\n\n' });
    if (pathname === '/v1/me/games') return route.fulfill({ headers, json: { games: [] } });
    if (pathname === '/v1/matchmaking/queue' && service.refuse) {
      return route.fulfill({ status: 403, headers, json: { error: 'forbidden' } });
    }
    if (pathname === '/v1/matchmaking/queue') {
      service.queued = request.method() === 'POST' ? request.postDataJSON() : null;
      service.state = { state: service.queued ? 'queued' : 'none' };
    }
    if (pathname.endsWith('/accept')) service.state = { ...service.state, state: 'creating' };
    return route.fulfill({ headers, json: service.state });
  });
  return service;
}
