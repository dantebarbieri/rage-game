import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { AccountBusy, SignedOut, type RoomState } from '@/lib/server';
import { useRoom } from '@/lib/use-room';
import type { GameView } from '@/types';

class FakeSocket {
  static OPEN = 1;
  static all: FakeSocket[] = [];
  readyState = 0;
  sent: Record<string, unknown>[] = [];
  onopen?: () => void;
  onmessage?: (e: { data: string }) => void;
  onclose?: (e: { code: number }) => void;
  constructor(readonly url: string) {
    FakeSocket.all.push(this);
  }
  send(text: string) {
    this.sent.push(JSON.parse(text));
  }
  close() {
    this.readyState = 3;
  }
  open() {
    this.readyState = 1;
    this.onopen?.();
  }
  say(message: object) {
    this.onmessage?.({ data: JSON.stringify(message) });
  }
  drop(code: number) {
    this.readyState = 3;
    this.onclose?.({ code });
  }
}

const room = { phase: 'in_game' } as RoomState;
const view = (round: number) => ({ round, viewer: 0, tricks: [{}, {}] }) as GameView;
const BID = { type: 'bid', player: 0, tricks: 2 } as const;
const token = vi.fn<(force?: boolean) => Promise<string | null>>();
const last = () => FakeSocket.all.at(-1)!;

async function connected() {
  const hook = renderHook(() => useRoom('ABCD', 'secret-session', token, true));
  await act(async () => {});
  act(() => {
    last().open();
    last().say({ type: 'RoomState', you: 0, state: room });
    last().say({ type: 'GameState', state: view(0), seq: 4, ready: [] });
  });
  return hook;
}

beforeEach(() => {
  vi.useFakeTimers();
  FakeSocket.all = [];
  token.mockReset().mockResolvedValue(null);
  vi.stubGlobal('WebSocket', FakeSocket);
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

test('the session goes in the first message, never in the address', async () => {
  await connected();
  expect(last().url).not.toContain('secret-session');
  expect(last().sent[0]).toEqual({ type: 'Hello', session: 'secret-session' });
});

test('a double tap sends one move', async () => {
  const { result } = await connected();
  act(() => {
    result.current.act(BID);
    result.current.act(BID);
  });
  const moves = last().sent.filter((m) => m.type === 'Action');
  expect(moves).toEqual([{ type: 'Action', seq: 4, action: BID }]);
});

test('a move is sent again when the server was paused', async () => {
  const { result } = await connected();
  act(() => result.current.act(BID));
  act(() => last().say({ type: 'Paused', retry_after_ms: 1000 }));
  expect(result.current.updating).toBe(true);
  act(() => vi.advanceTimersByTime(1000));
  expect(last().sent.filter((m) => m.type === 'Action')).toHaveLength(2);
});

test('it reconnects after a drop', async () => {
  const { result } = await connected();
  act(() => last().drop(1006));
  expect(result.current.link.state).toBe('reconnecting');
  await act(() => vi.advanceTimersByTimeAsync(600));
  expect(FakeSocket.all).toHaveLength(2);
  act(() => {
    last().open();
    last().say({ type: 'RoomState', you: 0, state: room });
    last().say({ type: 'GameState', state: view(0), seq: 5, ready: [] });
  });
  expect(result.current.link.state).toBe('open');
});

test('a move cut off by a dropped connection is sent again, unless it was played', async () => {
  const { result } = await connected();
  act(() => result.current.act(BID));
  for (const [seq, moves] of [
    [4, 1],
    [5, 0],
  ]) {
    act(() => last().drop(1006));
    await act(() => vi.advanceTimersByTimeAsync(600));
    act(() => {
      last().open();
      last().say({ type: 'RoomState', you: 0, state: room });
      last().say({ type: 'GameState', state: view(0), seq, ready: [] });
    });
    expect(last().sent.filter((m) => m.type === 'Action')).toHaveLength(moves);
  }
});

test('a challenge says which card it means, and may be sent beside a move', async () => {
  const { result } = await connected();
  act(() => {
    result.current.act(BID);
    result.current.act({ type: 'challenge', player: 0, target: 3 });
    result.current.act({ type: 'pass', player: 0 });
  });
  expect(last().sent.slice(2)).toEqual([
    { type: 'Challenge', round: 0, trick: 2, target: 3 },
    { type: 'Pass', round: 0, trick: 2 },
  ]);
});

test.each([
  [4404, 'gone'],
  [4409, 'replaced'],
])('close code %i ends in "%s" and stays there', async (code, state) => {
  const { result } = await connected();
  act(() => last().drop(code));
  expect(result.current.link.state).toBe(state);
  act(() => {
    window.dispatchEvent(new Event('online'));
  });
  await act(() => vi.advanceTimersByTimeAsync(120_000));
  expect(FakeSocket.all).toHaveLength(1);
});

test.each([1008, 4401])('close code %i asks for a new token before the seat counts as refused', async (code) => {
  const { result } = await connected();
  act(() => last().drop(code));
  expect(result.current.link.state).toBe('reconnecting');
  await act(() => vi.advanceTimersByTimeAsync(1100));
  expect(token).toHaveBeenLastCalledWith(true);
  act(() => last().drop(code));
  await act(() => vi.advanceTimersByTimeAsync(2100));
  act(() => last().drop(code));
  expect(result.current.link.state).toBe('refused');
  await act(() => vi.advanceTimersByTimeAsync(120_000));
  expect(FakeSocket.all).toHaveLength(3);
});

test('a session that has ended asks for a sign-in, and the seat can be taken up again', async () => {
  const { result } = await connected();
  token.mockRejectedValue(new SignedOut());
  act(() => last().drop(4401));
  await act(() => vi.advanceTimersByTimeAsync(1100));
  expect(result.current.link.state).toBe('signed_out');
  token.mockResolvedValue('new');
  await act(async () => result.current.reconnect());
  act(() => last().open());
  expect(last().sent[0]).toMatchObject({ session: 'secret-session', token: 'new' });
});

test('while accounts cannot be reached it keeps trying, however long that takes', async () => {
  const { result } = await connected();
  act(() => last().drop(1013));
  expect(result.current.link).toEqual({ state: 'reconnecting', account: true });
  for (let i = 0; i < 5; i += 1) {
    await act(() => vi.advanceTimersByTimeAsync(15_100));
    act(() => last().drop(1013));
  }
  token.mockRejectedValue(new AccountBusy());
  await act(() => vi.advanceTimersByTimeAsync(60_000));
  expect(result.current.link).toEqual({ state: 'reconnecting', account: true });
  token.mockResolvedValue('new');
  await act(() => vi.advanceTimersByTimeAsync(15_100));
  act(() => {
    last().open();
    last().say({ type: 'RoomState', you: 0, state: room });
  });
  expect(result.current.link.state).toBe('open');
});

test('a silent connection is replaced', async () => {
  await connected();
  await act(() => vi.advanceTimersByTimeAsync(20_000));
  expect(last().sent.at(-1)).toEqual({ type: 'Ping' });
  await act(() => vi.advanceTimersByTimeAsync(8000 + 600));
  expect(FakeSocket.all).toHaveLength(2);
});
