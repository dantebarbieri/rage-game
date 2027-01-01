import { readFileSync } from 'node:fs';
import path from 'node:path';
import { afterEach, beforeAll, beforeEach, expect, test, vi } from 'vitest';
import { gameInfo, loadEngine, LocalGame } from '@/lib/engine';
import { enqueue, flush, historyReceipt, isWaiting, remember, settle, submissionFor, unclaimed, waiting } from '@/lib/local-history';
import { newGameId } from '@/lib/saves';

beforeAll(() => loadEngine(readFileSync(path.resolve(import.meta.dirname, '../../pkg/rage_wasm_bg.wasm'))));
beforeEach(() => localStorage.clear());
afterEach(() => void vi.unstubAllGlobals());

const ROBIN = { id: 'robin', kind: 'full' };
const ANNA = { id: 'anna', kind: 'full' };
const GUEST = { id: 'guest', kind: 'guest' };

/** Bots play a whole game, then seat 0 is relabeled as a person. */
function finished(): string {
  const seats = ['Ann', 'Mia'].map((name) => ({ name, strategy: 'Steady' }));
  const game = LocalGame.create(gameInfo().defaults, seats, 7);
  while (game.view(null).phase !== 'game_over') {
    if (!game.botAct()) game.act({ type: 'continue_to_next_round' });
  }
  const save = JSON.parse(game.save());
  save.seats[0].strategy = null;
  return JSON.stringify(save);
}

test('only a finished game with one person is worth sending', () => {
  const id = newGameId();
  const text = finished();
  const sent = submissionFor(id, text, 0, 60_000)!;
  expect(sent.client_game_id).toBe(id);
  expect(sent.human_seat).toBe(0);
  expect(sent.record.actions).toEqual(JSON.parse(text).actions);
  const running = LocalGame.create(gameInfo().defaults, [
    { name: 'Ann', strategy: null },
    { name: 'Mia', strategy: 'Steady' },
  ]);
  expect(submissionFor(id, running.save(), 0, 1)).toBeNull();
});

test('a game waits until the server takes it', async () => {
  const submission = submissionFor(newGameId(), finished(), 0, 60_000)!;
  enqueue(submission, ROBIN);
  enqueue(submission, ROBIN);
  expect(waiting()).toHaveLength(1);
  const fetch = vi.fn().mockResolvedValue(new Response('', { status: 503 }));
  vi.stubGlobal('fetch', fetch);
  await flush(ROBIN.id, async () => 'token');
  expect(waiting()[0].tries).toBe(1);
  await flush(ROBIN.id, async () => 'token');
  expect(fetch).toHaveBeenCalledTimes(1);

  vi.spyOn(Date, 'now').mockReturnValue(Date.now() + 60_000);
  fetch.mockResolvedValue(new Response('{"local_ref":"saved"}'));
  await flush(ROBIN.id, async () => 'token');
  expect(waiting()).toHaveLength(0);
  expect(historyReceipt(submission.client_game_id, ROBIN.id)?.ref).toBe('saved');
  expect(historyReceipt(submission.client_game_id, ANNA.id)).toBeUndefined();
});

test('a game finished before any account was known is only sent once someone claims it', async () => {
  const fetch = vi.fn().mockImplementation(async () => new Response('{}'));
  vi.stubGlobal('fetch', fetch);
  const text = finished();
  const game = () => submissionFor(newGameId(), text, 0, 60_000)!;

  enqueue(game(), null);
  await flush(ROBIN.id, async () => 'token');
  remember(ROBIN);
  await flush(ROBIN.id, async () => 'token', true);
  expect(fetch).not.toHaveBeenCalled();
  expect(unclaimed()).toBe(1);
  settle(ROBIN.id);
  await flush(ROBIN.id, async () => 'token');
  expect(fetch).toHaveBeenCalledTimes(1);
  expect(waiting()).toHaveLength(0);

  // Robin plays offline later, then someone else signs in here: it stays Robin's.
  enqueue(game(), null);
  expect(unclaimed()).toBe(0);
  remember(ANNA);
  settle(ANNA.id);
  await flush(ANNA.id, async () => 'token');
  expect(waiting().map((w) => w.owner)).toEqual([ROBIN.id]);
});

test('guests have no history, but leave the games that wait for an account', async () => {
  const submission = submissionFor(newGameId(), finished(), 0, 60_000)!;
  enqueue(submission, GUEST);
  expect(waiting()).toHaveLength(0);
  enqueue(submission, null);
  remember(GUEST);
  expect(unclaimed()).toBe(1);
  expect(isWaiting(submission.client_game_id)).toBe(false);
  settle(null);
  expect(waiting()).toHaveLength(0);
});

test('someone who signed out is not who plays here anymore', () => {
  remember(ROBIN);
  remember(null);
  enqueue(submissionFor(newGameId(), finished(), 0, 60_000)!, null);
  expect(unclaimed()).toBe(1);
});

test('a token is asked for the account the game belongs to', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response('{}')));
  enqueue(submissionFor(newGameId(), finished(), 0, 60_000)!, ROBIN);
  const getToken = vi.fn().mockResolvedValue('token');
  await flush(ROBIN.id, getToken);
  expect(getToken).toHaveBeenCalledWith(false, ROBIN.id);
});

test('connecting again sends at once what was put off', async () => {
  const fetch = vi.fn().mockImplementation(async () => new Response('{}'));
  vi.stubGlobal('fetch', fetch);
  enqueue(submissionFor(newGameId(), finished(), 0, 60_000)!, ROBIN);

  // The connection comes back while a try without one is still under way.
  let fail = (_: null) => {};
  const failing = flush(ROBIN.id, () => new Promise<null>((resolve) => (fail = resolve)));
  await flush(ROBIN.id, async () => 'token', true);
  expect(fetch).not.toHaveBeenCalled();
  fail(null);
  await failing;
  expect(fetch).toHaveBeenCalledTimes(1);
  expect(waiting()).toHaveLength(0);
});
