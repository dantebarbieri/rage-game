import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { SiteHeader } from '@/components/site-header';
import { heldSeat, holdRoom, savedName, saveName } from '@/lib/server';
import PartyRoute from '@/routes/party';

const online = vi.hoisted(() => ({
  meta: {} as object | null,
  account: null as { id: string; name: string } | null,
  status: 'idle',
  getToken: async (): Promise<string | null> => null,
}));
vi.mock('@/lib/accounts', () => ({
  useOnline: () => ({ meta: online.meta, unreachable: false }),
  useAccount: () => ({
    account: online.account,
    status: online.status,
    ask: async (request: (token: string | null, account: string | null) => unknown) =>
      request(await online.getToken(), online.account?.id ?? null),
  }),
}));

const ID = '3f0c8a52-9d3e-4c1b-8a77-2f5f4c0e9b11';
/** The party's table on the server, if there is one. */
let table: { room_code: string; joinable: boolean } | null;
let refusal: [status: number, text: string] | null;
let sent: { path: string; token?: string; body: Record<string, unknown> }[];

const Where = () => <p data-testid="where">{useLocation().pathname + useLocation().hash}</p>;
const where = () => screen.getByTestId('where').textContent;
const open = (hash = '') =>
  render(
    <MemoryRouter initialEntries={[`/party/${ID}${hash}`]}>
      <Where />
      <Routes>
        <Route path="party/:id" element={<PartyRoute />} />
        <Route path="*" element={null} />
      </Routes>
    </MemoryRouter>,
  );

beforeEach(() => {
  localStorage.clear();
  Object.assign(online, { meta: {}, account: null, status: 'idle', getToken: async () => null });
  table = null;
  refusal = null;
  sent = [];
  vi.stubGlobal('fetch', async (path: string, init: RequestInit) => {
    if (init.method === 'GET') {
      return table ? Response.json(table) : new Response('There is no room with that code', { status: 404 });
    }
    const token = (init.headers as Record<string, string>).Authorization;
    sent.push({ path, token, body: JSON.parse(init.body as string) });
    if (refusal && !path.endsWith('/spectate')) return new Response(refusal[1], { status: refusal[0] });
    return Response.json({ room_code: 'ABCDEF', session_token: 'secret', player_index: 0, created: !table });
  });
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

test('a name in the link goes straight to the table, and is remembered', async () => {
  saveName('Old');
  open('#name=%20Mom%20%26%20Dad%20of%20the%20whole%20family');
  await waitFor(() => expect(where()).toBe('/rooms/ABCDEF'));
  expect(sent).toHaveLength(1);
  expect(sent[0].path).toBe(`/rage/api/party/${ID}`);
  expect(sent[0].body.player_name).toBe('Mom & Dad of the who');
  expect(heldSeat('ABCDEF')).toMatchObject({ session: 'secret', account: null });
  expect(savedName()).toBe('Mom & Dad of the who');
});

test('without a name in the link, the last one used here will do', async () => {
  saveName('Ann');
  open('#name=%20');
  await waitFor(() => expect(where()).toBe('/rooms/ABCDEF'));
  expect(sent[0].body.player_name).toBe('Ann');
});

test('someone new is asked for a name once', async () => {
  open();
  await userEvent.type(await screen.findByLabelText('Your name'), 'Ben');
  expect(sent).toEqual([]);
  await userEvent.click(screen.getByRole('button', { name: 'Join' }));
  await waitFor(() => expect(where()).toBe('/rooms/ABCDEF'));
  expect(sent[0].body.player_name).toBe('Ben');
  expect(savedName()).toBe('Ben');
});

test('a browser with a seat shows it instead of asking for a name', async () => {
  table = { room_code: 'ABCDEF', joinable: false };
  holdRoom('ABCDEF', 'mine');
  open();
  await waitFor(() => expect(where()).toBe('/rooms/ABCDEF'));
  expect(sent[0].body.session_token).toBe('mine');
});

test('the account’s name comes first', async () => {
  Object.assign(online, { account: { id: 'robin', name: 'Robin' }, status: 'ready', getToken: async () => 'game-token' });
  open('#name=Mom');
  await waitFor(() => expect(where()).toBe('/rooms/ABCDEF'));
  expect(sent[0]).toMatchObject({ token: 'Bearer game-token', body: { player_name: 'Robin' } });
  expect(savedName()).toBe('');
  expect(heldSeat('ABCDEF')).toMatchObject({ session: 'secret', account: 'robin' });
});

test('an account that never answers holds nobody up', async () => {
  vi.useFakeTimers();
  Object.assign(online, { meta: { accounts: {} }, status: 'connecting', getToken: () => new Promise(() => {}) });
  open('#name=Mom');
  await act(() => vi.advanceTimersByTimeAsync(1900));
  expect(sent).toEqual([]);
  await act(() => vi.advanceTimersByTimeAsync(200));
  expect(where()).toBe('/rooms/ABCDEF');
  expect(sent[0]).toMatchObject({ token: undefined, body: { player_name: 'Mom' } });
});

test('someone too late for a seat can watch', async () => {
  table = { room_code: 'ABCDEF', joinable: false };
  refusal = [400, 'That game has already started'];
  open('#name=Mom');
  expect(await screen.findByRole('alert')).toHaveTextContent('That game has already started. You can still watch.');
  await userEvent.click(screen.getByRole('button', { name: 'Just watch' }));
  await waitFor(() => expect(where()).toBe('/rooms/ABCDEF'));
  expect(sent.at(-1)).toMatchObject({ path: '/rage/api/rooms/ABCDEF/spectate', body: { player_name: 'Mom' } });
});

test('any other problem offers another try and the other games', async () => {
  refusal = [503, 'updating'];
  open('#name=Mom');
  expect(await screen.findByRole('alert')).toHaveTextContent('The server is updating.');
  expect(screen.queryByRole('button', { name: 'Just watch' })).toBeNull();
  expect(screen.getByRole('link', { name: 'All games' })).toHaveAttribute('href', '/');
  refusal = null;
  await userEvent.click(screen.getByRole('button', { name: 'Try again' }));
  await waitFor(() => expect(where()).toBe('/rooms/ABCDEF'));
});

test('the header leads to the other games in the same tab', () => {
  render(<SiteHeader />, { wrapper: MemoryRouter });
  const link = screen.getByRole('link', { name: 'All games' });
  expect(link).toHaveAttribute('href', '/');
  expect(link).not.toHaveAttribute('target');
});
