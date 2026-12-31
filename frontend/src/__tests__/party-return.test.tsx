import { readFileSync } from 'node:fs';
import { act, render, screen } from '@testing-library/react';
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom';
import { afterEach, beforeAll, beforeEach, expect, test, vi } from 'vitest';
import { gameInfo, loadEngine } from '@/lib/engine';
import { holdRoom, saveName } from '@/lib/server';
import PartyRoute from '@/routes/party';
import RoomRoute from '@/routes/room';

vi.mock('@/lib/accounts', () => {
  const online = { meta: {}, unreachable: false, retry: () => {}, client: null };
  const account = { account: null, status: 'idle', client: null, ask: async (request: (token: null, account: null) => unknown) => request(null, null) };
  return { useOnline: () => online, useAccount: () => account, useWaited: () => true };
});

const ID = '3f0c8a52-9d3e-4c1b-8a77-2f5f4c0e9b11';
const GONE = 4404;

class FakeSocket {
  static OPEN = 1;
  static all: FakeSocket[] = [];
  readyState = 1;
  onopen?: () => void;
  onmessage?: (e: { data: string }) => void;
  onclose?: (e: { code: number }) => void;
  constructor(readonly url: string) {
    FakeSocket.all.push(this);
  }
  send() {}
  close() {}
  say(message: object) {
    this.onmessage?.({ data: JSON.stringify(message) });
  }
}

let joins: Record<string, unknown>[];
let refusal: string | null;
let visible: DocumentVisibilityState;

const Where = () => <p data-testid="where">{useLocation().pathname}</p>;
const where = () => screen.getByTestId('where').textContent;
const last = () => FakeSocket.all.at(-1)!;
const settle = (ms = 0) => act(() => vi.advanceTimersByTimeAsync(ms));
const close = async (code: number) => {
  act(() => last().onclose?.({ code }));
  await settle();
};
const see = async (state: DocumentVisibilityState) => {
  visible = state;
  act(() => void document.dispatchEvent(new Event('visibilitychange')));
  await settle();
};
const player = (slot: number, name: string) => ({
  slot,
  name,
  player_type: { kind: 'Human' },
  connected: true,
  away: false,
  forfeited: false,
});
/** The server lets them in, at a party's table or an ordinary one. */
const welcome = async (party: string | undefined = ID) => {
  const state = {
    room_code: 'FIRST',
    phase: 'lobby',
    players: [player(0, 'Host'), player(1, 'Mom')],
    spectators: [],
    num_players: 2,
    rules: gameInfo().defaults,
    creator: 0,
    turn_timer_secs: 60,
    ...(party && { party }),
  };
  act(() => last().say({ type: 'RoomState', you: 1, state }));
  await settle();
};
const open = async () => {
  const page = render(
    <MemoryRouter initialEntries={['/rooms/FIRST']}>
      <Where />
      <Routes>
        <Route path="rooms/:code" element={<RoomRoute />} />
        <Route path="party/:id" element={<PartyRoute />} />
      </Routes>
    </MemoryRouter>,
  );
  await settle();
  return page;
};

beforeAll(() => loadEngine(readFileSync('pkg/rage_wasm_bg.wasm')));
beforeEach(() => {
  vi.useFakeTimers();
  localStorage.clear();
  FakeSocket.all = [];
  joins = [];
  refusal = null;
  visible = 'visible';
  vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => visible);
  vi.stubGlobal('WebSocket', FakeSocket);
  vi.stubGlobal('fetch', async (path: string, init: RequestInit) => {
    if (init.method === 'GET') return new Response('There is no room with that code', { status: 404 });
    joins.push({ path, ...JSON.parse(init.body as string) });
    if (refusal) return new Response(refusal, { status: 400 });
    return Response.json({ room_code: 'SECOND', session_token: `new-${joins.length}`, player_index: 1, created: false });
  });
  holdRoom('FIRST', 'old');
});
afterEach(async () => {
  // Being let in somewhere ends the way back, for the next test too.
  if (screen.queryByTestId('where') && where() === '/rooms/SECOND') await welcome();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test('hidden past the release of the seat, then back: seated again under the same name', async () => {
  await open();
  await welcome();
  // Another table they played at since then does not change who they are here.
  saveName('Someone else');
  await see('hidden');
  await close(1006);
  await settle(11 * 60_000);
  await close(GONE);
  expect(joins).toEqual([]);
  await see('visible');
  expect(joins).toMatchObject([{ path: `/rage/api/party/${ID}`, player_name: 'Mom' }]);
  expect(where()).toBe('/rooms/SECOND');
  await welcome();
  expect(screen.getByText('(you)')).toBeInTheDocument();
});

test('offline past the release of the seat, then back', async () => {
  await open();
  await welcome();
  await close(1006);
  await settle(11 * 60_000);
  act(() => void window.dispatchEvent(new Event('online')));
  await settle();
  await close(GONE);
  expect(where()).toBe('/rooms/SECOND');
  expect(joins).toHaveLength(1);
});

test('a page the phone threw away finds its way back too', async () => {
  const page = await open();
  await welcome();
  page.unmount();
  await open();
  await close(GONE);
  expect(joins).toMatchObject([{ player_name: 'Mom' }]);
  expect(where()).toBe('/rooms/SECOND');
});

test('it goes back once, and again only after a table let them in', async () => {
  await open();
  await welcome();
  await close(GONE);
  await welcome();
  await close(GONE);
  expect(joins).toHaveLength(2);
  await close(GONE);
  expect(joins).toHaveLength(2);
  expect(screen.getByRole('heading', { name: 'You are not at this table' })).toBeInTheDocument();
});

test('if there is no seat any more, the party page says so', async () => {
  await open();
  await welcome();
  refusal = 'That table is full';
  await close(GONE);
  await settle(60_000);
  expect(joins).toHaveLength(1);
  expect(screen.getByRole('alert')).toHaveTextContent('That table is full.');
  expect(screen.getByRole('button', { name: 'Try again' })).toBeEnabled();
});

test('someone the host removed stays away until they ask', async () => {
  await open();
  await welcome();
  act(() => last().say({ type: 'Kicked', reason: 'The host removed you from the table' }));
  await close(GONE);
  await see('visible');
  expect(joins).toEqual([]);
  expect(screen.getByRole('alert')).toHaveTextContent('The host removed you from the table');
});

test('an ordinary table works as before', async () => {
  await open();
  await welcome('');
  await close(GONE);
  await see('visible');
  expect(joins).toEqual([]);
  expect(screen.getByRole('button', { name: 'Try to join again' })).toBeInTheDocument();
});
